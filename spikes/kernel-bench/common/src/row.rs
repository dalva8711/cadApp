//! The JSON result row every adapter emits (one line per case in
//! `spikes/kernel-bench/results/<kernel>.jsonl`), plus the mesh-check glue.

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::mesh::{
    bbox, signed_volume, surface_area, watertight, weld, Aabb, Mesh, WatertightReport,
};
use crate::tol::{rel_err, VOLUME_REL_TOL, WELD_TOL_MM};

/// Raw outcome of one case. Which outcomes count as success is per case
/// (see the spec): e.g. `none`/`error` is a failure for K1 but the desired
/// outcome for K11a. `panic` (including a process abort) is always a hard fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// The kernel produced a result and it met every check for the case.
    Pass,
    /// The kernel produced a result but a check failed (volume, watertight, faces, …).
    Fail,
    /// The kernel returned `None` / an empty result.
    None,
    /// The kernel returned a typed error (or the case is not implemented).
    Error,
    /// A Rust panic, a foreign exception, or a process abort.
    Panic,
}

/// One benchmark result. `null` means "not measured / not applicable".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Row {
    /// Adapter name, e.g. `"truck"`, `"monstertruck"`, `"occt-cadrum"`.
    pub kernel: String,
    /// Case id, e.g. `"K1"`, `"K6b"`, `"K10:K3"`.
    pub case: String,
    pub status: Status,
    /// Why the status is not `pass` (error text, failed check), or detail.
    pub reason: Option<String>,
    /// Mesh signed volume (mm³) of the welded tessellation at 0.01 mm chordal.
    pub volume: Option<f64>,
    /// Kernel's own B-rep volume (mm³), if it has a mass-properties API.
    #[serde(default)]
    pub brep_volume: Option<f64>,
    /// Analytic volume (mm³) from [`crate::analytic`].
    pub expected_volume: Option<f64>,
    /// `|volume − expected| / |expected|`.
    pub rel_err: Option<f64>,
    /// Welded mesh is closed, manifold and consistently oriented.
    pub watertight: Option<bool>,
    /// Full edge census behind `watertight`.
    #[serde(default)]
    pub watertight_report: Option<WatertightReport>,
    /// B-rep face count reported by the kernel.
    pub faces: Option<u32>,
    /// Nominal face count from the spec, for comparison.
    #[serde(default)]
    pub expected_faces: Option<u32>,
    /// B-rep edge count reported by the kernel.
    pub edges: Option<u32>,
    /// Median wall time of the modeling operation(s), 5 runs, ms.
    pub op_ms_median: Option<f64>,
    /// Tessellation wall time, ms.
    pub tess_ms: Option<f64>,
    /// Triangle count of the tessellation (before welding).
    pub triangles: Option<u64>,
    /// Mesh bounding box (mm).
    #[serde(default)]
    pub bbox: Option<Aabb>,
    /// Free-form notes (seam splits, provenance availability, workarounds).
    #[serde(default)]
    pub notes: Vec<String>,
}

impl Row {
    /// A row with only the outcome filled in.
    pub fn outcome(kernel: &str, case: &str, status: Status, reason: Option<String>) -> Row {
        Row {
            kernel: kernel.to_owned(),
            case: case.to_owned(),
            status,
            reason,
            volume: None,
            brep_volume: None,
            expected_volume: crate::analytic::expected_volume(case_base(case)),
            rel_err: None,
            watertight: None,
            watertight_report: None,
            faces: None,
            expected_faces: crate::analytic::expected_faces(case_base(case)),
            edges: None,
            op_ms_median: None,
            tess_ms: None,
            triangles: None,
            bbox: None,
            notes: Vec::new(),
        }
    }

    /// Row for a kernel `None` result.
    pub fn none(kernel: &str, case: &str, reason: impl Into<String>) -> Row {
        Row::outcome(kernel, case, Status::None, Some(reason.into()))
    }

    /// Row for a typed kernel error.
    pub fn error(kernel: &str, case: &str, reason: impl Into<String>) -> Row {
        Row::outcome(kernel, case, Status::Error, Some(reason.into()))
    }

    /// Row for a produced solid, judged on its mesh: `pass` iff the welded mesh
    /// is watertight and (when an expected volume is known for the case) the
    /// relative volume error is ≤ [`VOLUME_REL_TOL`]; with no expected volume
    /// it additionally requires `volume > 0`. Face-count, K9 and K10 checks
    /// are the adapter's job (call [`Row::fail`] to downgrade).
    pub fn from_mesh(kernel: &str, case: &str, check: &MeshCheck) -> Row {
        let mut row = Row::outcome(kernel, case, Status::Pass, None);
        row.volume = Some(check.volume);
        row.rel_err = row.expected_volume.map(|e| rel_err(check.volume, e));
        row.watertight = Some(check.watertight.is_watertight());
        row.watertight_report = Some(check.watertight);
        row.triangles = Some(check.triangles as u64);
        row.bbox = check.bbox;
        let mut why = Vec::new();
        if !check.watertight.is_watertight() {
            why.push(format!("mesh not watertight: {:?}", check.watertight));
        }
        match row.rel_err {
            Some(e) if e.is_nan() || e > VOLUME_REL_TOL => why.push(format!(
                "volume rel_err {e:.3e} > {VOLUME_REL_TOL:e} (got {:.6}, expected {:.6})",
                check.volume,
                row.expected_volume.unwrap_or(f64::NAN)
            )),
            None if check.volume.is_nan() || check.volume <= 0.0 => {
                why.push(format!("non-positive volume {}", check.volume))
            }
            _ => {}
        }
        if !why.is_empty() {
            row.status = Status::Fail;
            row.reason = Some(why.join("; "));
        }
        row
    }

    /// Downgrade to `fail` with an extra reason (keeps earlier reasons).
    pub fn fail(&mut self, reason: impl Into<String>) {
        let reason = reason.into();
        self.status = match self.status {
            Status::Pass => Status::Fail,
            s => s,
        };
        self.reason = Some(match self.reason.take() {
            Some(r) => format!("{r}; {reason}"),
            None => reason,
        });
    }

    /// Append a note.
    pub fn note(&mut self, note: impl Into<String>) -> &mut Row {
        self.notes.push(note.into());
        self
    }

    /// Serialize as one JSON line (no trailing newline).
    pub fn to_json_line(&self) -> String {
        // A Row has no maps with non-string keys, so this cannot fail; still,
        // never panic in the harness.
        serde_json::to_string(self).unwrap_or_else(|e| {
            format!(
                "{{\"kernel\":{:?},\"case\":{:?},\"status\":\"error\",\"reason\":\"serialize: {e}\"}}",
                self.kernel, self.case
            )
        })
    }
}

/// The source case of a derived id: `"K10:K3"` → `"K3"`, otherwise unchanged.
pub fn case_base(case: &str) -> &str {
    case.rsplit(':').next().unwrap_or(case)
}

/// Everything the harness measures on a tessellation.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshCheck {
    /// Signed volume of the welded mesh, mm³.
    pub volume: f64,
    /// Surface area of the welded mesh, mm².
    pub area: f64,
    pub watertight: WatertightReport,
    pub bbox: Option<Aabb>,
    /// Triangles in the input (pre-weld) mesh.
    pub triangles: usize,
    /// Vertices after welding.
    pub welded_vertices: usize,
}

/// Weld at `weld_tol` mm, then measure volume, area, edge census and bbox.
pub fn check_mesh_with(mesh: &Mesh, weld_tol: f64) -> MeshCheck {
    let w = weld(mesh, weld_tol);
    MeshCheck {
        volume: signed_volume(&w),
        area: surface_area(&w),
        watertight: watertight(&w),
        bbox: bbox(&w),
        triangles: mesh.triangle_count(),
        welded_vertices: w.positions.len(),
    }
}

/// [`check_mesh_with`] at the default [`WELD_TOL_MM`].
pub fn check_mesh(mesh: &Mesh) -> MeshCheck {
    check_mesh_with(mesh, WELD_TOL_MM)
}

/// `spikes/kernel-bench/results/` (resolved from this crate's location).
pub fn results_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("results")
}

/// Write `rows` to `results/<kernel>.jsonl`, replacing the file. Returns its path.
pub fn write_results(kernel: &str, rows: &[Row]) -> io::Result<PathBuf> {
    let dir = results_dir();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{kernel}.jsonl"));
    write_jsonl(&path, rows)?;
    Ok(path)
}

/// Write rows as JSON Lines to `path`, replacing it.
pub fn write_jsonl(path: &Path, rows: &[Row]) -> io::Result<()> {
    let mut f = io::BufWriter::new(std::fs::File::create(path)?);
    for r in rows {
        writeln!(f, "{}", r.to_json_line())?;
    }
    f.flush()
}

/// Read a JSON Lines file of rows (blank lines skipped).
pub fn read_jsonl(path: &Path) -> io::Result<Vec<Row>> {
    let f = io::BufReader::new(std::fs::File::open(path)?);
    let mut out = Vec::new();
    for line in f.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        out.push(
            serde_json::from_str(&line)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?,
        );
    }
    Ok(out)
}
