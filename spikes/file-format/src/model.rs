//! Toy document model at the CURRENT schema (major 2).
//!
//! Every object struct carries `extra: Extra` (`#[serde(flatten)]`) so fields
//! written by a newer *minor* version survive a load/save round trip.
//! `Extra` is a `BTreeMap`, so unknown keys come back out in sorted order:
//! output is deterministic, the original key position is not preserved.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub type Extra = BTreeMap<String, Value>;

/// Current major schema version. A file with a higher major is refused.
pub const SCHEMA_VERSION: u32 = 2;
/// Current minor schema version (additive, ignorable changes only).
pub const SCHEMA_MINOR: u32 = 0;

fn is_false(b: &bool) -> bool {
    !*b
}
fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// Opaque, document-unique, never-reused ID. Readers must not parse meaning out of it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(transparent)]
pub struct Id(pub String);

impl Id {
    pub fn new(s: impl Into<String>) -> Self {
        Id(s.into())
    }
}

/// A parameter expression in millimetres / degrees, e.g. `"plate_w / 2"`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(transparent)]
pub struct Expr(pub String);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Document {
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub schema_minor: u32,
    /// Always "mm" in v2; recorded so a future unit change is a visible migration.
    pub units: String,
    /// Next value of the document-wide ID counter. IDs are never reused.
    pub next_id: u64,
    pub parameters: Vec<Parameter>,
    pub sketches: Vec<Sketch>,
    /// Ordered feature history: rebuild order is array order.
    pub features: Vec<Feature>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Parameter {
    pub id: Id,
    pub name: String,
    pub expr: Expr,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Sketch {
    pub id: Id,
    pub name: String,
    pub plane: SketchPlane,
    pub entities: Vec<Entity>,
    pub constraints: Vec<Constraint>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SketchPlane {
    /// One of the origin planes: "xy", "yz", "zx".
    Origin { plane: String },
    /// A planar face of an earlier feature, by persistent reference.
    Face { face: FaceRef },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Entity {
    Point(Point),
    Line(Line),
    Circle(Circle),
}

impl Entity {
    pub fn id(&self) -> &Id {
        match self {
            Entity::Point(p) => &p.id,
            Entity::Line(l) => &l.id,
            Entity::Circle(c) => &c.id,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Point {
    pub id: Id,
    pub x: f64,
    pub y: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub construction: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Line {
    pub id: Id,
    pub start: Id,
    pub end: Id,
    #[serde(default, skip_serializing_if = "is_false")]
    pub construction: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Circle {
    pub id: Id,
    pub center: Id,
    pub radius: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub construction: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConstraintKind {
    Coincident,
    Horizontal,
    Vertical,
    Distance,
    Radius,
    Fixed,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Constraint {
    pub id: Id,
    #[serde(rename = "type")]
    pub kind: ConstraintKind,
    /// Sketch entities this constraint acts on (same sketch).
    pub entities: Vec<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Expr>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Feature {
    pub id: Id,
    pub name: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub suppressed: bool,
    pub op: FeatureOp,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FeatureOp {
    Extrude(Extrude),
    Fillet(Fillet),
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BooleanOp {
    New,
    Join,
    Cut,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Extrude {
    pub sketch: Id,
    /// Sketch entities forming the closed profile loop(s).
    pub profile: Vec<Id>,
    pub distance: Expr,
    pub operation: BooleanOp,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Fillet {
    pub edges: Vec<EdgeRef>,
    pub radius: Expr,
    #[serde(flatten)]
    pub extra: Extra,
}

/// Persistent face reference: *which feature made it, in what role, from what
/// input* — never a kernel face index. Resolved at rebuild time by the Phase 5
/// topological-naming layer (each kernel op reports provenance for its faces).
///
/// Role tags, per feature type:
/// - extrude: `start_cap`, `end_cap`, `side` (+ `source` = the sketch curve that swept it)
/// - fillet:  `fillet` (which rolled edge it came from is Phase 5 work)
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FaceRef {
    pub feature: Id,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Id>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// Persistent edge reference: the edge shared by two persistently named faces.
/// `occurrence` disambiguates when two faces meet along more than one edge.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct EdgeRef {
    pub faces: [FaceRef; 2],
    #[serde(default, skip_serializing_if = "is_zero")]
    pub occurrence: u32,
    #[serde(flatten)]
    pub extra: Extra,
}

/// Structural validation run on every save and load. Returns the first problem.
pub fn validate(doc: &Document) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    let mut add = |id: &Id| -> Result<(), String> {
        if id.0.is_empty() || !id.0.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!("malformed id {:?}", id.0));
        }
        if !ids.insert(id.clone()) {
            return Err(format!("duplicate id {:?}", id.0));
        }
        Ok(())
    };
    for p in &doc.parameters {
        add(&p.id)?;
    }
    for s in &doc.sketches {
        add(&s.id)?;
        for e in &s.entities {
            add(e.id())?;
        }
        for c in &s.constraints {
            add(&c.id)?;
        }
    }
    for f in &doc.features {
        add(&f.id)?;
    }

    // Numbers must be finite (JSON has no NaN/inf; serde_json would write `null`).
    for s in &doc.sketches {
        for e in &s.entities {
            let ok = match e {
                Entity::Point(p) => p.x.is_finite() && p.y.is_finite(),
                Entity::Circle(c) => c.radius.is_finite(),
                Entity::Line(_) => true,
            };
            if !ok {
                return Err(format!("non-finite number in entity {:?}", e.id().0));
            }
        }
    }

    // References must resolve, and features may only reference *earlier* features.
    let sketch_ids: BTreeSet<&Id> = doc.sketches.iter().map(|s| &s.id).collect();
    let mut earlier: BTreeSet<&Id> = BTreeSet::new();
    let check_face = |r: &FaceRef, earlier: &BTreeSet<&Id>, who: &Id| -> Result<(), String> {
        if !earlier.contains(&r.feature) {
            return Err(format!(
                "{:?} references feature {:?} which is not earlier in history",
                who.0, r.feature.0
            ));
        }
        Ok(())
    };
    for f in &doc.features {
        match &f.op {
            FeatureOp::Extrude(x) => {
                if !sketch_ids.contains(&x.sketch) {
                    return Err(format!(
                        "{:?} references missing sketch {:?}",
                        f.id.0, x.sketch.0
                    ));
                }
            }
            FeatureOp::Fillet(fl) => {
                for e in &fl.edges {
                    for face in &e.faces {
                        check_face(face, &earlier, &f.id)?;
                    }
                }
            }
        }
        earlier.insert(&f.id);
    }
    let all_features: BTreeSet<&Id> = doc.features.iter().map(|f| &f.id).collect();
    for s in &doc.sketches {
        if let SketchPlane::Face { face } = &s.plane {
            check_face(face, &all_features, &s.id)?;
        }
    }
    Ok(())
}
