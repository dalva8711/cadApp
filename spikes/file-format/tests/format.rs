use serde_json::{Value, json};
use spike_file_format::container::{self, Assets, CacheStatus, FormatError, Mesh};
use spike_file_format::migrate::{self, MIGRATIONS, OLDEST_SUPPORTED, rename_ident};
use spike_file_format::model::*;
use spike_file_format::{TINY_PNG, sample_bracket, synthetic, synthetic_mesh};
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;

const KERNEL: &str = "toy-kernel 0";

fn assets() -> Assets {
    Assets {
        app_version: "0.1.0".into(),
        kernel_id: KERNEL.into(),
        thumbnail: Some(TINY_PNG.to_vec()),
        ..Default::default()
    }
}

fn unzip_all(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).unwrap();
            let mut v = Vec::new();
            f.read_to_end(&mut v).unwrap();
            (f.name().unwrap().into_owned(), v)
        })
        .collect()
}

fn rezip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        for (name, data) in entries {
            z.start_file(*name, SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
    }
    buf.into_inner()
}

fn entry(bytes: &[u8], name: &str) -> Vec<u8> {
    unzip_all(bytes)
        .into_iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v)
        .unwrap()
}

fn meta_json(major: u32, minor: u32) -> Vec<u8> {
    serde_json::to_vec(&json!({"format": "cadapp", "schema_version": major, "schema_minor": minor, "app_version": "9.9.9"}))
        .unwrap()
}

// ------------------------------------------------------------ container basics

#[test]
fn container_layout_and_round_trip() {
    let doc = sample_bracket();
    let bytes = container::save(&doc, &assets()).unwrap();
    let names: Vec<_> = unzip_all(&bytes).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, ["meta.json", "document.json", "thumbnail.png"]);

    let loaded = container::load(&bytes, KERNEL).unwrap();
    assert_eq!(loaded.doc, doc);
    assert_eq!(loaded.thumbnail.as_deref(), Some(TINY_PNG));
    assert_eq!(loaded.cache, CacheStatus::Absent);
    assert_eq!(loaded.migrated_from, None);
    assert_eq!(loaded.meta.schema_version, SCHEMA_VERSION);
    assert_eq!(loaded.meta.app_version, "0.1.0");
}

#[test]
fn synthetic_1000_round_trip_lossless() {
    let doc = synthetic(1000);
    assert_eq!(doc.features.len(), 1000);
    let bytes = container::save(&doc, &assets()).unwrap();
    assert_eq!(container::load(&bytes, KERNEL).unwrap().doc, doc);
}

#[test]
fn output_is_byte_deterministic() {
    let doc = synthetic(200);
    let a = container::save(&doc, &assets()).unwrap();
    let b = container::save(&doc, &assets()).unwrap();
    assert_eq!(a, b, "same document must give identical .cad bytes");
    // load -> save is a fixed point too
    let c = container::save(&container::load(&a, KERNEL).unwrap().doc, &assets()).unwrap();
    assert_eq!(a, c);
}

#[test]
fn document_json_is_pretty_with_stable_key_order() {
    let mut doc = sample_bracket();
    doc.extra.insert("zeta".into(), json!(1));
    doc.extra.insert("alpha".into(), json!({"b": 2, "a": 1}));
    let text = String::from_utf8(container::document_bytes(&doc).unwrap()).unwrap();
    assert!(
        text.starts_with("{\n  \"schema_version\": 2,\n  \"units\": \"mm\",\n  \"next_id\": "),
        "{}",
        &text[..80]
    );
    assert!(text.ends_with("}\n"));
    // Declared fields in declaration order, then unknown fields sorted.
    let pos = |k: &str| {
        text.find(&format!("\n  \"{k}\""))
            .unwrap_or_else(|| panic!("{k}"))
    };
    let order = [
        "schema_version",
        "units",
        "next_id",
        "parameters",
        "sketches",
        "features",
        "alpha",
        "zeta",
    ];
    assert!(order.windows(2).all(|w| pos(w[0]) < pos(w[1])));
    // Nested unknown maps are sorted too (serde_json::Map is a BTreeMap without preserve_order).
    assert!(text.contains("\"alpha\": {\n    \"a\": 1,\n    \"b\": 2\n  }"));
}

#[test]
fn floats_round_trip_bit_exact() {
    let mut doc = sample_bracket();
    let tricky = [
        0.1 + 0.2,
        1e-300,
        123_456.789_012_345_68,
        -0.0,
        5e-324,
        f64::MAX,
        2.0 / 3.0,
    ];
    if let Entity::Point(p) = &mut doc.sketches[0].entities[0] {
        p.x = tricky[0];
    }
    let mut i = 0;
    for s in &mut doc.sketches {
        for e in &mut s.entities {
            if let Entity::Point(p) = e {
                p.x = tricky[i % tricky.len()];
                p.y = -tricky[(i + 3) % tricky.len()];
                i += 1;
            }
        }
    }
    let back = container::load(&container::save(&doc, &assets()).unwrap(), KERNEL)
        .unwrap()
        .doc;
    for (s, t) in doc.sketches.iter().zip(&back.sketches) {
        for (a, b) in s.entities.iter().zip(&t.entities) {
            if let (Entity::Point(a), Entity::Point(b)) = (a, b) {
                assert_eq!(a.x.to_bits(), b.x.to_bits());
                assert_eq!(a.y.to_bits(), b.y.to_bits());
            }
        }
    }
}

#[test]
fn references_are_persistent_ids_not_indices() {
    let text = String::from_utf8(container::document_bytes(&sample_bracket()).unwrap()).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    let f1 = v["features"][0]["id"].clone();
    let edge = &v["features"][1]["op"]["edges"][0];
    assert_eq!(edge["faces"][0]["feature"], f1);
    assert_eq!(edge["faces"][0]["role"], "side");
    assert!(
        edge["faces"][0]["source"]
            .as_str()
            .unwrap()
            .starts_with('e')
    );
    assert_eq!(
        v["sketches"][1]["plane"],
        json!({"type": "face", "face": {"feature": f1, "role": "end_cap"}})
    );
    // No kernel-index style keys anywhere.
    for bad in ["face_index", "edge_index", "\"index\"", "topo_id"] {
        assert!(!text.contains(bad), "found {bad}");
    }
}

// ------------------------------------------------------------ migration

#[test]
fn migration_chain_is_complete() {
    assert_eq!(MIGRATIONS.len() as u32, SCHEMA_VERSION - OLDEST_SUPPORTED);
}

#[test]
fn migrates_v1_fixture_to_v2() {
    let v1 = include_bytes!("fixtures/v1_document.json");
    let expected: Value =
        serde_json::from_slice(include_bytes!("fixtures/v1_expected_v2.json")).unwrap();
    let file = rezip(&[("meta.json", &meta_json(1, 0)), ("document.json", v1)]);

    let loaded = container::load(&file, KERNEL).unwrap();
    assert_eq!(loaded.migrated_from, Some(1));
    assert_eq!(loaded.doc.schema_version, 2);
    assert_eq!(loaded.thumbnail, None, "missing thumbnail is tolerated");
    let got = serde_json::to_value(&loaded.doc).unwrap();
    assert_eq!(
        got,
        expected,
        "\n got: {}",
        serde_json::to_string_pretty(&got).unwrap()
    );

    // Saving writes v2; reloading needs no migration and is unchanged.
    let saved = container::save(&loaded.doc, &assets()).unwrap();
    let meta: Value = serde_json::from_slice(&entry(&saved, "meta.json")).unwrap();
    assert_eq!(meta["schema_version"], 2);
    let again = container::load(&saved, KERNEL).unwrap();
    assert_eq!(again.migrated_from, None);
    assert_eq!(again.doc, loaded.doc);
}

#[test]
fn migration_failure_is_a_typed_error() {
    let mut v1: Value =
        serde_json::from_slice(include_bytes!("fixtures/v1_document.json")).unwrap();
    v1["parameters"][1]["value"] = json!({"oops": true});
    let file = rezip(&[
        ("meta.json", &meta_json(1, 0)),
        ("document.json", &serde_json::to_vec(&v1).unwrap()),
    ]);
    match container::load(&file, KERNEL) {
        Err(FormatError::Migration(e)) => assert_eq!(e.from, 1),
        other => panic!("expected migration error, got {other:?}"),
    }
    // Direct call: 3-vector cannot be split.
    let mut v =
        serde_json::from_slice::<Value>(include_bytes!("fixtures/v1_document.json")).unwrap();
    v["parameters"][0]["value"] = json!([1, 2, 3]);
    assert!(migrate::migrate(&mut v, 1).is_err());
}

#[test]
fn rename_ident_respects_boundaries() {
    assert_eq!(
        rename_ident("plate.x / 2 + baseplate.x + plate.xx", "plate.x", "plate_x"),
        "plate_x / 2 + baseplate.x + plate.xx"
    );
    assert_eq!(
        rename_ident("(plate.x)*plate.x", "plate.x", "plate_x"),
        "(plate_x)*plate_x"
    );
    assert_eq!(rename_ident("µ+plate.x", "plate.x", "p"), "µ+p");
}

// ------------------------------------------------------------ forward compatibility

#[test]
fn newer_minor_unknown_fields_survive_round_trip() {
    let mut v = serde_json::to_value(sample_bracket()).unwrap();
    v["schema_minor"] = json!(3);
    v["assemblies"] = json!([{"id": "a99", "parts": ["f20"]}]);
    v["parameters"][0]["tolerance"] = json!({"plus": 0.1, "minus": 0.05});
    v["sketches"][0]["entities"][0]["locked"] = json!(true);
    v["sketches"][0]["constraints"][0]["driven"] = json!(false);
    v["features"][0]["color"] = json!("#ff8800");
    v["features"][0]["op"]["draft_angle"] = json!("2");
    v["features"][1]["op"]["edges"][0]["faces"][1]["hint"] = json!({"centroid": [60.0, 0.0, 2.5]});
    v["features"][1]["op"]["edges"][0]["chain"] = json!("tangent");
    let mut meta: Value = serde_json::from_slice(&meta_json(2, 3)).unwrap();
    meta["units_display"] = json!("inch");

    let file = rezip(&[
        ("meta.json", &serde_json::to_vec(&meta).unwrap()),
        ("document.json", &serde_json::to_vec(&v).unwrap()),
    ]);
    let loaded = container::load(&file, KERNEL).unwrap();
    assert_eq!(loaded.doc.schema_minor, 3);
    assert_eq!(loaded.doc.features[0].extra["color"], "#ff8800");

    // Simulate an edit by this (older-minor) app, then save.
    let mut doc = loaded.doc.clone();
    doc.parameters[2].expr = Expr("6".into());
    let a = Assets {
        meta_extra: loaded.meta.extra.clone(),
        ..assets()
    };
    let saved = container::save(&doc, &a).unwrap();

    let out: Value = serde_json::from_slice(&entry(&saved, "document.json")).unwrap();
    let mut expected = v.clone();
    expected["parameters"][2]["expr"] = json!("6");
    assert_eq!(
        out, expected,
        "every unknown field must survive, and only the edit may change"
    );
    let out_meta: Value = serde_json::from_slice(&entry(&saved, "meta.json")).unwrap();
    assert_eq!(out_meta["units_display"], "inch");
    assert_eq!(out_meta["schema_minor"], 3, "keep the higher minor");
    assert_eq!(out_meta["app_version"], "0.1.0");
}

#[test]
fn newer_major_is_refused_before_parsing_document() {
    // document.json is deliberately not even JSON: meta gating must happen first.
    let file = rezip(&[
        ("meta.json", &meta_json(3, 0)),
        ("document.json", b"<<future binary>>"),
    ]);
    let err = container::load(&file, KERNEL).unwrap_err();
    match &err {
        FormatError::NewerMajor {
            found: 3,
            supported: 2,
            written_by,
        } => assert_eq!(written_by, "cadApp 9.9.9"),
        other => panic!("expected NewerMajor, got {other:?}"),
    }
    let msg = err.to_string();
    assert!(
        msg.contains("version 3")
            && msg.contains("up to version 2")
            && msg.contains("Update cadApp"),
        "{msg}"
    );
    assert!(matches!(
        container::read_meta(&file),
        Err(FormatError::NewerMajor { .. })
    ));
}

#[test]
fn bad_files_give_typed_errors() {
    assert!(matches!(
        container::load(b"not a zip", KERNEL),
        Err(FormatError::NotACadFile(_))
    ));
    let no_meta = rezip(&[("document.json", b"{}")]);
    assert!(matches!(
        container::load(&no_meta, KERNEL),
        Err(FormatError::MissingEntry("meta.json"))
    ));
    let no_doc = rezip(&[("meta.json", &meta_json(2, 0))]);
    assert!(matches!(
        container::load(&no_doc, KERNEL),
        Err(FormatError::MissingEntry("document.json"))
    ));
    let wrong_tag = rezip(&[
        ("meta.json", br#"{"format":"other","schema_version":2}"#),
        ("document.json", b"{}"),
    ]);
    assert!(matches!(
        container::load(&wrong_tag, KERNEL),
        Err(FormatError::NotACadFile(_))
    ));
    let too_old = rezip(&[("meta.json", &meta_json(0, 0)), ("document.json", b"{}")]);
    assert!(matches!(
        container::load(&too_old, KERNEL),
        Err(FormatError::TooOld {
            found: 0,
            oldest: 1
        })
    ));

    let good = container::save(&sample_bracket(), &assets()).unwrap();
    let doc = entry(&good, "document.json");
    let mismatch = rezip(&[("meta.json", &meta_json(1, 0)), ("document.json", &doc)]);
    assert!(matches!(
        container::load(&mismatch, KERNEL),
        Err(FormatError::VersionMismatch { meta: 1, doc: 2 })
    ));
    let truncated = rezip(&[
        ("meta.json", &meta_json(2, 0)),
        ("document.json", &doc[..doc.len() / 2]),
    ]);
    assert!(matches!(
        container::load(&truncated, KERNEL),
        Err(FormatError::Json {
            entry: "document.json",
            ..
        })
    ));
    let huge_meta = format!(
        r#"{{"format":"cadapp","schema_version":2,"app_version":"x","pad":"{}"}}"#,
        "a".repeat(2 << 20)
    );
    let bomb = rezip(&[("meta.json", huge_meta.as_bytes()), ("document.json", &doc)]);
    assert!(matches!(
        container::load(&bomb, KERNEL),
        Err(FormatError::EntryTooLarge {
            entry: "meta.json",
            ..
        })
    ));
}

// ------------------------------------------------------------ validation

#[test]
fn invalid_documents_are_refused() {
    let mut d = sample_bracket();
    d.parameters[1].id = d.parameters[0].id.clone();
    assert!(
        matches!(container::save(&d, &assets()), Err(FormatError::Invalid(m)) if m.contains("duplicate"))
    );

    let mut d = sample_bracket();
    if let FeatureOp::Extrude(x) = &mut d.features[0].op {
        x.sketch = Id::new("s404");
    }
    assert!(
        matches!(container::save(&d, &assets()), Err(FormatError::Invalid(m)) if m.contains("missing sketch"))
    );

    // A fillet may not reference a later feature.
    let mut d = sample_bracket();
    d.features.swap(0, 1);
    assert!(
        matches!(container::save(&d, &assets()), Err(FormatError::Invalid(m)) if m.contains("not earlier"))
    );

    let mut d = sample_bracket();
    if let Entity::Point(p) = &mut d.sketches[0].entities[0] {
        p.x = f64::NAN;
    }
    assert!(
        matches!(container::save(&d, &assets()), Err(FormatError::Invalid(m)) if m.contains("non-finite"))
    );

    let mut d = sample_bracket();
    d.schema_version = 1;
    assert!(matches!(
        container::save(&d, &assets()),
        Err(FormatError::WrongSaveVersion(1))
    ));
}

// ------------------------------------------------------------ mesh cache

#[test]
fn mesh_cache_is_used_only_when_provably_fresh() {
    let doc = sample_bracket();
    let mesh = synthetic_mesh(500);
    let a = Assets {
        mesh: Some(mesh.clone()),
        ..assets()
    };
    let good = container::save(&doc, &a).unwrap();

    let l = container::load(&good, KERNEL).unwrap();
    assert_eq!(l.cache, CacheStatus::Valid);
    assert_eq!(l.mesh.as_ref(), Some(&mesh));

    // Different kernel -> discarded.
    let l = container::load(&good, "other-kernel 1").unwrap();
    assert!(
        matches!(l.cache, CacheStatus::Discarded(ref m) if m.contains("kernel")),
        "{:?}",
        l.cache
    );
    assert!(l.mesh.is_none());

    // document.json edited outside the app (e.g. by hand or git merge) -> stale.
    let mut edited = doc.clone();
    edited.parameters[0].expr = Expr("61".into());
    let new_doc = container::document_bytes(&edited).unwrap();
    let stale = rezip(&[
        ("meta.json", &entry(&good, "meta.json")),
        ("document.json", &new_doc),
        ("cache/mesh.bin", &entry(&good, "cache/mesh.bin")),
    ]);
    let l = container::load(&stale, KERNEL).unwrap();
    assert!(
        matches!(l.cache, CacheStatus::Discarded(ref m) if m.contains("stale")),
        "{:?}",
        l.cache
    );
    assert_eq!(l.doc, edited, "a bad cache never blocks the document");

    // Corrupt / truncated / out-of-range cache -> discarded, load still succeeds.
    let mut raw = entry(&good, "cache/mesh.bin");
    for bad in [raw[..raw.len() - 3].to_vec(), b"garbage".to_vec(), {
        let n = raw.len();
        raw[n - 4..].copy_from_slice(&u32::MAX.to_le_bytes()); // index out of range
        raw.clone()
    }] {
        let f = rezip(&[
            ("meta.json", &entry(&good, "meta.json")),
            ("document.json", &entry(&good, "document.json")),
            ("cache/mesh.bin", &bad),
        ]);
        let l = container::load(&f, KERNEL).unwrap();
        assert!(
            matches!(l.cache, CacheStatus::Discarded(_)),
            "{:?}",
            l.cache
        );
    }

    // Migrated document -> cache discarded.
    let v1 = include_bytes!("fixtures/v1_document.json");
    let m = container::encode_mesh(
        &Mesh {
            positions: vec![[0.0; 3]],
            indices: vec![],
        },
        KERNEL,
        container::fnv1a64(v1),
    );
    let f = rezip(&[
        ("meta.json", &meta_json(1, 0)),
        ("document.json", v1),
        ("cache/mesh.bin", &m),
    ]);
    assert!(matches!(
        container::load(&f, KERNEL).unwrap().cache,
        CacheStatus::Discarded(_)
    ));
}

#[test]
fn atomic_save_to_path() {
    let dir = std::env::temp_dir().join(format!("cad-ff-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("part.cad");
    container::save_to_path(&p, &sample_bracket(), &assets()).unwrap();
    assert!(!dir.join("part.cad.tmp").exists());
    let l = container::load(&std::fs::read(&p).unwrap(), KERNEL).unwrap();
    assert_eq!(l.doc, sample_bracket());
    std::fs::remove_dir_all(&dir).unwrap();
}
