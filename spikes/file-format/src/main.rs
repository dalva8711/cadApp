//! Benchmark: `cargo run --release` (optionally `-- <n_features> <iterations>`).
//! Also writes `target/sample-bracket.cad` and `target/synthetic-1000.cad` for inspection.

use spike_file_format::container::{self, Assets};
use spike_file_format::{TINY_PNG, model, sample_bracket, synthetic, synthetic_mesh};
use std::hint::black_box;
use std::time::{Duration, Instant};

fn median(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

fn time<T>(iters: usize, mut f: impl FnMut() -> T) -> Duration {
    black_box(f()); // warm-up
    median(
        (0..iters)
            .map(|_| {
                let t = Instant::now();
                black_box(f());
                t.elapsed()
            })
            .collect(),
    )
}

fn ms(d: Duration) -> String {
    format!("{:.2} ms", d.as_secs_f64() * 1e3)
}

fn kib(n: usize) -> String {
    format!("{:.1} KiB", n as f64 / 1024.0)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let n: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1000);
    let iters: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(31);
    if cfg!(debug_assertions) {
        eprintln!("WARNING: debug build; numbers are meaningless. Use --release.");
    }

    let doc = synthetic(n);
    let n_entities: usize = doc.sketches.iter().map(|s| s.entities.len()).sum();
    let n_constraints: usize = doc.sketches.iter().map(|s| s.constraints.len()).sum();
    println!(
        "synthetic document: {} features, {} sketches, {} entities, {} constraints, {} parameters",
        doc.features.len(),
        doc.sketches.len(),
        n_entities,
        n_constraints,
        doc.parameters.len()
    );

    let assets = Assets {
        app_version: "0.1.0".into(),
        kernel_id: "toy-kernel 0".into(),
        thumbnail: Some(TINY_PNG.to_vec()),
        ..Default::default()
    };
    let doc_json = container::document_bytes(&doc)?;
    let file = container::save(&doc, &assets)?;
    let loaded = container::load(&file, &assets.kernel_id)?;
    assert_eq!(loaded.doc, doc, "round trip must be lossless");

    println!("\n== sizes (median of {iters} runs, release) ==");
    println!(
        "document.json (pretty)        {:>12}  ({} bytes)",
        kib(doc_json.len()),
        doc_json.len()
    );
    let compact = serde_json::to_vec(&doc)?;
    println!("document.json (compact, ref)  {:>12}", kib(compact.len()));
    println!(
        "{n}-feature .cad (no cache)    {:>12}  ({} bytes)",
        kib(file.len()),
        file.len()
    );

    println!("\n== timings, no mesh cache ==");
    println!(
        "validate                      {:>12}",
        ms(time(iters, || model::validate(&doc)))
    );
    println!(
        "serialize document.json       {:>12}",
        ms(time(iters, || container::document_bytes(&doc)))
    );
    println!(
        "save (validate+json+zip)      {:>12}",
        ms(time(iters, || container::save(&doc, &assets)))
    );
    println!(
        "parse document.json -> Value  {:>12}",
        ms(time(iters, || serde_json::from_slice::<serde_json::Value>(
            &doc_json
        )))
    );
    println!(
        "parse document.json -> typed  {:>12}  (direct, no Value step; reference)",
        ms(time(iters, || serde_json::from_slice::<model::Document>(
            &doc_json
        )))
    );
    println!(
        "load (unzip+Value+typed+val.) {:>12}",
        ms(time(iters, || container::load(&file, &assets.kernel_id)))
    );
    println!(
        "read_meta only                {:>12}",
        format!(
            "{:.1} us",
            time(iters, || container::read_meta(&file)).as_secs_f64() * 1e6
        )
    );

    // Realistic numbers: a solver writes full-precision f64 coordinates, which compress far worse
    // than the synthetic round values above.
    let mut jittered = doc.clone();
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for s in &mut jittered.sketches {
        for e in &mut s.entities {
            match e {
                model::Entity::Point(p) => {
                    p.x += rnd() * 10.0 - 5.0;
                    p.y += rnd() * 10.0 - 5.0;
                }
                model::Entity::Circle(c) => c.radius += rnd(),
                model::Entity::Line(_) => {}
            }
        }
    }
    let jf = container::save(&jittered, &assets)?;
    println!("\n== full-precision coordinates (realistic) ==");
    println!(
        "document.json (pretty)        {:>12}",
        kib(container::document_bytes(&jittered)?.len())
    );
    println!(".cad size                     {:>12}", kib(jf.len()));
    println!(
        "save                          {:>12}",
        ms(time(iters, || container::save(&jittered, &assets)))
    );
    println!(
        "load                          {:>12}",
        ms(time(iters, || container::load(&jf, &assets.kernel_id)))
    );

    // With a mesh cache of ~200k triangles.
    let mesh = synthetic_mesh(200_000);
    let with_mesh = Assets {
        mesh: Some(mesh.clone()),
        ..assets.clone()
    };
    let file_mesh = container::save(&doc, &with_mesh)?;
    let l = container::load(&file_mesh, &assets.kernel_id)?;
    assert_eq!(l.cache, container::CacheStatus::Valid);
    println!(
        "\n== with cache/mesh.bin ({} tris, {} verts) ==",
        mesh.indices.len() / 3,
        mesh.positions.len()
    );
    println!(".cad size                     {:>12}", kib(file_mesh.len()));
    println!(
        "save                          {:>12}",
        ms(time(iters, || container::save(&doc, &with_mesh)))
    );
    println!(
        "load (incl. cache decode)     {:>12}",
        ms(time(iters, || container::load(
            &file_mesh,
            &assets.kernel_id
        )))
    );

    // RON comparison (same serde model).
    println!("\n== RON comparison (same model) ==");
    let pretty = ron::ser::PrettyConfig::default();
    let ron_text = ron::ser::to_string_pretty(&doc, pretty.clone())?;
    println!("RON pretty size               {:>12}", kib(ron_text.len()));
    println!(
        "RON serialize                 {:>12}",
        ms(time(iters, || ron::ser::to_string_pretty(
            &doc,
            pretty.clone()
        )))
    );
    match ron::from_str::<model::Document>(&ron_text) {
        Ok(back) => {
            println!("RON round trip equal          {:>12}", back == doc);
            println!(
                "RON parse -> typed            {:>12}",
                ms(time(iters, || ron::from_str::<model::Document>(&ron_text)))
            );
        }
        Err(e) => println!("RON parse -> typed            FAILED: {e}"),
    }

    // Artifacts for manual inspection / the spec example.
    let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    std::fs::create_dir_all(&target)?;
    container::save_to_path(
        &target.join("sample-bracket.cad"),
        &sample_bracket(),
        &assets,
    )?;
    container::save_to_path(&target.join(format!("synthetic-{n}.cad")), &doc, &assets)?;
    println!(
        "\nwrote {}/sample-bracket.cad and synthetic-{n}.cad",
        target.display()
    );
    Ok(())
}
