//! The `.cad` zip container: save and load.
//!
//! Layout (entry order is fixed; timestamps are fixed to 1980-01-01 so the same
//! document always produces byte-identical files):
//!   meta.json        small, read first: format tag, schema version, app version
//!   document.json    source of truth, pretty-printed, deterministic
//!   thumbnail.png    optional (writers should include it), stored uncompressed
//!   cache/mesh.bin   optional, never trusted, always regenerable

use crate::migrate::{self, OLDEST_SUPPORTED};
use crate::model::{self, Document, Extra, SCHEMA_MINOR, SCHEMA_VERSION};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{Cursor, Read, Seek, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter};

pub const FORMAT_TAG: &str = "cadapp";
pub const META: &str = "meta.json";
pub const DOCUMENT: &str = "document.json";
pub const THUMBNAIL: &str = "thumbnail.png";
pub const MESH_CACHE: &str = "cache/mesh.bin";

/// Decompressed-size caps (zip-bomb guard).
const MAX_META: u64 = 1 << 20; // 1 MiB
const MAX_DOCUMENT: u64 = 512 << 20; // 512 MiB
const MAX_THUMBNAIL: u64 = 8 << 20; // 8 MiB
const MAX_MESH: u64 = 1 << 30; // 1 GiB

#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    #[error("not a cadApp file: {0}")]
    NotACadFile(String),
    #[error("the file is damaged: required entry `{0}` is missing")]
    MissingEntry(&'static str),
    #[error("the file is damaged: `{entry}` is larger than the {limit}-byte limit")]
    EntryTooLarge { entry: &'static str, limit: u64 },
    #[error("the file is damaged: `{entry}` is not valid JSON for this schema: {source}")]
    Json {
        entry: &'static str,
        source: serde_json::Error,
    },
    #[error(
        "this file uses project format version {found} (written by {written_by}); this copy of cadApp \
         reads up to version {supported}. Update cadApp to open it."
    )]
    NewerMajor {
        found: u32,
        supported: u32,
        written_by: String,
    },
    #[error("project format version {found} is older than the oldest supported version {oldest}")]
    TooOld { found: u32, oldest: u32 },
    #[error(
        "the file is damaged: meta.json says format version {meta} but document.json says {doc}"
    )]
    VersionMismatch { meta: u32, doc: u32 },
    #[error(transparent)]
    Migration(#[from] migrate::MigrateError),
    #[error("the document is invalid: {0}")]
    Invalid(String),
    #[error("refusing to save a document at schema v{0}; only v{SCHEMA_VERSION} can be written")]
    WrongSaveVersion(u32),
    #[error("zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Meta {
    pub format: String,
    pub schema_version: u32,
    #[serde(default)]
    pub schema_minor: u32,
    /// The cadApp version that wrote this file (informational; never used to gate loading).
    pub app_version: String,
    #[serde(flatten)]
    pub extra: Extra,
}

/// Toy tessellation cache.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

/// Everything besides the document that a save writes.
#[derive(Clone, Debug, Default)]
pub struct Assets {
    pub app_version: String,
    /// Kernel name + version that produced `mesh`; part of the cache key.
    pub kernel_id: String,
    pub thumbnail: Option<Vec<u8>>,
    pub mesh: Option<Mesh>,
    /// Unknown meta.json fields carried over from load.
    pub meta_extra: Extra,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CacheStatus {
    Absent,
    /// Header, kernel ID and document hash all matched; mesh can be shown immediately.
    Valid,
    /// Present but unusable (stale, other kernel, corrupt). Ignored; regenerate.
    Discarded(String),
}

#[derive(Debug)]
pub struct Loaded {
    pub doc: Document,
    pub meta: Meta,
    pub thumbnail: Option<Vec<u8>>,
    pub mesh: Option<Mesh>,
    pub cache: CacheStatus,
    /// `Some(v)` if the file was at an older major `v` and was migrated in memory.
    pub migrated_from: Option<u32>,
}

// ---------------------------------------------------------------- save

/// Canonical document.json bytes: pretty (2-space), struct-declaration key order,
/// unknown keys sorted, trailing newline.
pub fn document_bytes(doc: &Document) -> Result<Vec<u8>, FormatError> {
    let mut out = serde_json::to_vec_pretty(doc).map_err(|source| FormatError::Json {
        entry: DOCUMENT,
        source,
    })?;
    out.push(b'\n');
    Ok(out)
}

pub fn save(doc: &Document, assets: &Assets) -> Result<Vec<u8>, FormatError> {
    if doc.schema_version != SCHEMA_VERSION {
        return Err(FormatError::WrongSaveVersion(doc.schema_version));
    }
    model::validate(doc).map_err(FormatError::Invalid)?;

    let doc_bytes = document_bytes(doc)?;
    let meta = Meta {
        format: FORMAT_TAG.into(),
        schema_version: doc.schema_version,
        schema_minor: doc.schema_minor,
        app_version: assets.app_version.clone(),
        extra: assets.meta_extra.clone(),
    };
    let mut meta_bytes = serde_json::to_vec_pretty(&meta).map_err(|source| FormatError::Json {
        entry: META,
        source,
    })?;
    meta_bytes.push(b'\n');

    let base = SimpleFileOptions::default()
        .last_modified_time(DateTime::default()) // 1980-01-01: deterministic bytes
        .unix_permissions(0o644);
    let deflate = base.compression_method(CompressionMethod::Deflated);
    let stored = base.compression_method(CompressionMethod::Stored);

    let mut buf = Cursor::new(Vec::with_capacity(doc_bytes.len() / 4));
    {
        let mut zip = ZipWriter::new(&mut buf);
        zip.start_file(META, deflate)?;
        zip.write_all(&meta_bytes)?;
        zip.start_file(DOCUMENT, deflate)?;
        zip.write_all(&doc_bytes)?;
        if let Some(png) = &assets.thumbnail {
            zip.start_file(THUMBNAIL, stored)?;
            zip.write_all(png)?;
        }
        if let Some(mesh) = &assets.mesh {
            zip.start_file(MESH_CACHE, deflate)?;
            zip.write_all(&encode_mesh(mesh, &assets.kernel_id, fnv1a64(&doc_bytes)))?;
        }
        zip.finish()?;
    }
    Ok(buf.into_inner())
}

/// Atomic save: write a sibling temp file, fsync, then rename over the target.
pub fn save_to_path(path: &Path, doc: &Document, assets: &Assets) -> Result<(), FormatError> {
    let bytes = save(doc, assets)?;
    let tmp = path.with_extension("cad.tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

// ---------------------------------------------------------------- load

fn read_entry<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    name: &'static str,
    limit: u64,
) -> Result<Option<Vec<u8>>, FormatError> {
    let file = match zip.by_name(name) {
        Ok(f) => f,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if file.size() > limit {
        return Err(FormatError::EntryTooLarge { entry: name, limit });
    }
    let mut out = Vec::with_capacity(file.size() as usize);
    // `take` guards against a lying size header.
    file.take(limit + 1).read_to_end(&mut out)?;
    if out.len() as u64 > limit {
        return Err(FormatError::EntryTooLarge { entry: name, limit });
    }
    Ok(Some(out))
}

/// Peek only at meta.json (cheap: for recent-files lists, Quick Look, version gating).
pub fn read_meta(bytes: &[u8]) -> Result<Meta, FormatError> {
    let mut zip =
        ZipArchive::new(Cursor::new(bytes)).map_err(|e| FormatError::NotACadFile(e.to_string()))?;
    let raw = read_entry(&mut zip, META, MAX_META)?.ok_or(FormatError::MissingEntry(META))?;
    parse_meta(&raw)
}

fn parse_meta(raw: &[u8]) -> Result<Meta, FormatError> {
    // Parse loosely first so a future meta layout still yields a good version error.
    let v: Value = serde_json::from_slice(raw).map_err(|source| FormatError::Json {
        entry: META,
        source,
    })?;
    if v.get("format").and_then(Value::as_str) != Some(FORMAT_TAG) {
        return Err(FormatError::NotACadFile(
            "meta.json has no `format: \"cadapp\"` tag".into(),
        ));
    }
    let major = v.get("schema_version").and_then(Value::as_u64).unwrap_or(0) as u32;
    if major > SCHEMA_VERSION {
        let written_by = v
            .get("app_version")
            .and_then(Value::as_str)
            .unwrap_or("unknown version")
            .to_owned();
        return Err(FormatError::NewerMajor {
            found: major,
            supported: SCHEMA_VERSION,
            written_by: format!("cadApp {written_by}"),
        });
    }
    serde_json::from_value(v).map_err(|source| FormatError::Json {
        entry: META,
        source,
    })
}

#[allow(clippy::absurd_extreme_comparisons)]
pub fn load(bytes: &[u8], current_kernel_id: &str) -> Result<Loaded, FormatError> {
    let mut zip =
        ZipArchive::new(Cursor::new(bytes)).map_err(|e| FormatError::NotACadFile(e.to_string()))?;

    // 1. meta.json first: refuse newer majors before touching the document.
    let raw_meta = read_entry(&mut zip, META, MAX_META)?.ok_or(FormatError::MissingEntry(META))?;
    let mut meta = parse_meta(&raw_meta)?;
    if meta.schema_version < OLDEST_SUPPORTED {
        return Err(FormatError::TooOld {
            found: meta.schema_version,
            oldest: OLDEST_SUPPORTED,
        });
    }

    // 2. document.json as untyped JSON (migrations work on Value).
    let raw_doc =
        read_entry(&mut zip, DOCUMENT, MAX_DOCUMENT)?.ok_or(FormatError::MissingEntry(DOCUMENT))?;
    let mut value: Value =
        serde_json::from_slice(&raw_doc).map_err(|source| FormatError::Json {
            entry: DOCUMENT,
            source,
        })?;
    let doc_major = value
        .get("schema_version")
        .and_then(Value::as_u64)
        .unwrap_or(0) as u32;
    if doc_major != meta.schema_version {
        return Err(FormatError::VersionMismatch {
            meta: meta.schema_version,
            doc: doc_major,
        });
    }

    // 3. Migrate older majors in memory. The file on disk is untouched until the user saves.
    let migrated_from = if doc_major < SCHEMA_VERSION {
        migrate::migrate(&mut value, doc_major)?;
        Some(doc_major)
    } else {
        None
    };

    // 4. Typed parse + validation.
    let mut doc: Document = serde_json::from_value(value).map_err(|source| FormatError::Json {
        entry: DOCUMENT,
        source,
    })?;
    model::validate(&doc).map_err(FormatError::Invalid)?;
    // Keep the higher minor: unknown newer-minor fields are still in `extra`.
    // (SCHEMA_MINOR is 0 today, so clippy sees a no-op; it won't stay 0.)
    if doc.schema_minor < SCHEMA_MINOR {
        doc.schema_minor = SCHEMA_MINOR;
    }
    meta.schema_version = doc.schema_version;
    meta.schema_minor = doc.schema_minor;

    // 5. Optional assets. Failures here never fail the load.
    let thumbnail = read_entry(&mut zip, THUMBNAIL, MAX_THUMBNAIL)
        .ok()
        .flatten();
    let (mesh, cache) = match read_entry(&mut zip, MESH_CACHE, MAX_MESH) {
        Ok(None) => (None, CacheStatus::Absent),
        Err(e) => (None, CacheStatus::Discarded(e.to_string())),
        Ok(Some(raw)) => {
            if migrated_from.is_some() {
                (None, CacheStatus::Discarded("document was migrated".into()))
            } else {
                match decode_mesh(&raw, current_kernel_id, fnv1a64(&raw_doc)) {
                    Ok(m) => (Some(m), CacheStatus::Valid),
                    Err(why) => (None, CacheStatus::Discarded(why)),
                }
            }
        }
    };

    Ok(Loaded {
        doc,
        meta,
        thumbnail,
        mesh,
        cache,
        migrated_from,
    })
}

// ---------------------------------------------------------------- mesh cache

const MESH_MAGIC: &[u8; 8] = b"CADMESH\0";
const MESH_CACHE_VERSION: u32 = 1;

/// FNV-1a 64: stable across Rust versions and platforms (unlike `DefaultHasher`).
/// The real implementation should use BLAKE3 or SHA-256.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Little-endian: magic, cache version u32, document hash u64, kernel id (u16 len + utf8),
/// vertex count u32, index count u32, positions f32*3, indices u32.
pub fn encode_mesh(mesh: &Mesh, kernel_id: &str, doc_hash: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(
        32 + kernel_id.len() + mesh.positions.len() * 12 + mesh.indices.len() * 4,
    );
    out.extend_from_slice(MESH_MAGIC);
    out.extend_from_slice(&MESH_CACHE_VERSION.to_le_bytes());
    out.extend_from_slice(&doc_hash.to_le_bytes());
    let kid = &kernel_id.as_bytes()[..kernel_id.len().min(u16::MAX as usize)];
    out.extend_from_slice(&(kid.len() as u16).to_le_bytes());
    out.extend_from_slice(kid);
    out.extend_from_slice(&(mesh.positions.len() as u32).to_le_bytes());
    out.extend_from_slice(&(mesh.indices.len() as u32).to_le_bytes());
    for p in &mesh.positions {
        for c in p {
            out.extend_from_slice(&c.to_le_bytes());
        }
    }
    for i in &mesh.indices {
        out.extend_from_slice(&i.to_le_bytes());
    }
    out
}

pub fn decode_mesh(raw: &[u8], kernel_id: &str, doc_hash: u64) -> Result<Mesh, String> {
    struct R<'a>(&'a [u8]);
    impl<'a> R<'a> {
        fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
            if self.0.len() < n {
                return Err("truncated".into());
            }
            let (a, b) = self.0.split_at(n);
            self.0 = b;
            Ok(a)
        }
        fn u16(&mut self) -> Result<u16, String> {
            Ok(u16::from_le_bytes(
                self.take(2)?.try_into().map_err(|_| "bad u16")?,
            ))
        }
        fn u32(&mut self) -> Result<u32, String> {
            Ok(u32::from_le_bytes(
                self.take(4)?.try_into().map_err(|_| "bad u32")?,
            ))
        }
        fn u64(&mut self) -> Result<u64, String> {
            Ok(u64::from_le_bytes(
                self.take(8)?.try_into().map_err(|_| "bad u64")?,
            ))
        }
        fn f32(&mut self) -> Result<f32, String> {
            Ok(f32::from_le_bytes(
                self.take(4)?.try_into().map_err(|_| "bad f32")?,
            ))
        }
    }
    let mut r = R(raw);
    if r.take(8)? != MESH_MAGIC {
        return Err("bad magic".into());
    }
    let ver = r.u32()?;
    if ver != MESH_CACHE_VERSION {
        return Err(format!("cache version {ver}"));
    }
    if r.u64()? != doc_hash {
        return Err("stale: document hash differs".into());
    }
    let klen = r.u16()? as usize;
    if r.take(klen)? != kernel_id.as_bytes() {
        return Err("made by a different kernel".into());
    }
    let nv = r.u32()? as usize;
    let ni = r.u32()? as usize;
    if r.0.len() != nv.saturating_mul(12).saturating_add(ni.saturating_mul(4)) {
        return Err("length mismatch".into());
    }
    let mut positions = Vec::with_capacity(nv);
    for _ in 0..nv {
        let p = [r.f32()?, r.f32()?, r.f32()?];
        if !p.iter().all(|c| c.is_finite()) {
            return Err("non-finite vertex".into());
        }
        positions.push(p);
    }
    let mut indices = Vec::with_capacity(ni);
    for _ in 0..ni {
        let i = r.u32()?;
        if i as usize >= nv {
            return Err("index out of range".into());
        }
        indices.push(i);
    }
    Ok(Mesh { positions, indices })
}
