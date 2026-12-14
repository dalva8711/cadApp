//! Task 1.18 throwaway prototype of the `.cad` project file format (ADR 0005).

pub mod container;
pub mod migrate;
pub mod model;

use container::Mesh;
use model::*;

/// A valid 1x1 RGBA PNG, used as a placeholder thumbnail.
pub const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x88, 0xea, 0x7a, 0xf6,
    0x1f, 0x00, 0x05, 0xd6, 0x02, 0xca, 0x67, 0xca, 0x5e, 0x5e, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// Hands out document-unique IDs from the persistent `next_id` counter.
pub struct IdGen<'a>(pub &'a mut u64);
impl IdGen<'_> {
    pub fn next(&mut self, prefix: &str) -> Id {
        let id = Id(format!("{prefix}{}", *self.0));
        *self.0 += 1;
        id
    }
}

fn face(feature: &Id, role: &str, source: Option<&Id>) -> FaceRef {
    FaceRef {
        feature: feature.clone(),
        role: role.into(),
        source: source.cloned(),
        extra: Extra::new(),
    }
}

/// Appends one rectangle sketch (+ optional hole) and returns (sketch, line ids).
fn rect_sketch(
    ids: &mut IdGen,
    name: &str,
    plane: SketchPlane,
    w: &str,
    h: &str,
    hole: bool,
) -> (Sketch, Vec<Id>) {
    let sid = ids.next("s");
    let corners = [(0.0, 0.0), (60.0, 0.0), (60.0, 40.0), (0.0, 40.0)];
    let mut entities = Vec::new();
    let mut pts = Vec::new();
    for (x, y) in corners {
        let id = ids.next("e");
        entities.push(Entity::Point(Point {
            id: id.clone(),
            x,
            y,
            construction: false,
            extra: Extra::new(),
        }));
        pts.push(id);
    }
    let mut lines = Vec::new();
    for i in 0..4 {
        let id = ids.next("e");
        entities.push(Entity::Line(Line {
            id: id.clone(),
            start: pts[i].clone(),
            end: pts[(i + 1) % 4].clone(),
            construction: false,
            extra: Extra::new(),
        }));
        lines.push(id);
    }
    let mut constraints = Vec::new();
    let mut c = |kind, entities: Vec<Id>, value: Option<&str>| {
        constraints.push(Constraint {
            id: ids.next("c"),
            kind,
            entities,
            value: value.map(|v| Expr(v.into())),
            extra: Extra::new(),
        })
    };
    c(ConstraintKind::Fixed, vec![pts[0].clone()], None);
    c(ConstraintKind::Horizontal, vec![lines[0].clone()], None);
    c(ConstraintKind::Vertical, vec![lines[1].clone()], None);
    c(ConstraintKind::Horizontal, vec![lines[2].clone()], None);
    c(ConstraintKind::Vertical, vec![lines[3].clone()], None);
    c(
        ConstraintKind::Distance,
        vec![pts[0].clone(), pts[1].clone()],
        Some(w),
    );
    c(
        ConstraintKind::Distance,
        vec![pts[1].clone(), pts[2].clone()],
        Some(h),
    );
    let mut profile = lines.clone();
    if hole {
        let center = ids.next("e");
        let circle = ids.next("e");
        entities.push(Entity::Point(Point {
            id: center.clone(),
            x: 30.0,
            y: 20.0,
            construction: false,
            extra: Extra::new(),
        }));
        entities.push(Entity::Circle(Circle {
            id: circle.clone(),
            center,
            radius: 4.5,
            construction: false,
            extra: Extra::new(),
        }));
        constraints.push(Constraint {
            id: ids.next("c"),
            kind: ConstraintKind::Radius,
            entities: vec![circle.clone()],
            value: Some(Expr("hole_d / 2".into())),
            extra: Extra::new(),
        });
        profile.push(circle);
    }
    let sketch = Sketch {
        id: sid,
        name: name.into(),
        plane,
        entities,
        constraints,
        extra: Extra::new(),
    };
    (sketch, profile)
}

fn param(ids: &mut IdGen, name: &str, expr: &str) -> Parameter {
    Parameter {
        id: ids.next("p"),
        name: name.into(),
        expr: Expr(expr.into()),
        extra: Extra::new(),
    }
}

/// A small, realistic part: plate with a hole, filleted, plus a boss sketched on its top face.
pub fn sample_bracket() -> Document {
    let mut next = 1u64;
    let mut ids = IdGen(&mut next);
    let parameters = vec![
        param(&mut ids, "plate_w", "60"),
        param(&mut ids, "plate_h", "40"),
        param(&mut ids, "thickness", "5"),
        param(&mut ids, "hole_d", "9"),
        param(&mut ids, "edge_r", "thickness / 2"),
    ];
    let origin = SketchPlane::Origin { plane: "xy".into() };
    let (s1, prof1) = rect_sketch(&mut ids, "Base plate", origin, "plate_w", "plate_h", true);
    let f1 = ids.next("f");
    let f2 = ids.next("f");
    let top = face(&f1, "end_cap", None);
    let (s2, prof2) = rect_sketch(
        &mut ids,
        "Boss",
        SketchPlane::Face { face: top.clone() },
        "20",
        "10",
        false,
    );
    let f3 = ids.next("f");
    let features = vec![
        Feature {
            id: f1.clone(),
            name: "Extrude plate".into(),
            suppressed: false,
            op: FeatureOp::Extrude(Extrude {
                sketch: s1.id.clone(),
                profile: prof1.clone(),
                distance: Expr("thickness".into()),
                operation: BooleanOp::New,
                extra: Extra::new(),
            }),
            extra: Extra::new(),
        },
        Feature {
            id: f2,
            name: "Round corners".into(),
            suppressed: false,
            op: FeatureOp::Fillet(Fillet {
                // The vertical edge where side faces of lines 0 and 1 meet, and the top edge of line 2.
                edges: vec![
                    EdgeRef {
                        faces: [
                            face(&f1, "side", Some(&prof1[0])),
                            face(&f1, "side", Some(&prof1[1])),
                        ],
                        occurrence: 0,
                        extra: Extra::new(),
                    },
                    EdgeRef {
                        faces: [face(&f1, "side", Some(&prof1[2])), top],
                        occurrence: 0,
                        extra: Extra::new(),
                    },
                ],
                radius: Expr("edge_r".into()),
                extra: Extra::new(),
            }),
            extra: Extra::new(),
        },
        Feature {
            id: f3,
            name: "Boss".into(),
            suppressed: false,
            op: FeatureOp::Extrude(Extrude {
                sketch: s2.id.clone(),
                profile: prof2,
                distance: Expr("8".into()),
                operation: BooleanOp::Join,
                extra: Extra::new(),
            }),
            extra: Extra::new(),
        },
    ];
    Document {
        schema_version: SCHEMA_VERSION,
        schema_minor: SCHEMA_MINOR,
        units: "mm".into(),
        next_id: next,
        parameters,
        sketches: vec![s1, s2],
        features,
        extra: Extra::new(),
    }
}

/// Synthetic stress document: `n_features` features = 1 extrude + 9 fillets per sketch.
pub fn synthetic(n_features: usize) -> Document {
    let mut next = 1u64;
    let mut ids = IdGen(&mut next);
    let parameters: Vec<_> = (0..50)
        .map(|i| {
            param(
                &mut ids,
                &format!("p_{i}"),
                &format!("{} + p_0 * 0.5", i + 1),
            )
        })
        .collect();
    let mut sketches = Vec::new();
    let mut features: Vec<Feature> = Vec::new();
    let mut prev_extrude: Option<Id> = None;
    let n_sketches = n_features.div_ceil(10);
    for s in 0..n_sketches {
        let plane = match &prev_extrude {
            None => SketchPlane::Origin { plane: "xy".into() },
            Some(f) => SketchPlane::Face {
                face: face(f, "end_cap", None),
            },
        };
        let (sk, prof) = rect_sketch(&mut ids, &format!("Sketch {s}"), plane, "p_1", "p_2", true);
        let fx = ids.next("f");
        features.push(Feature {
            id: fx.clone(),
            name: format!("Extrude {s}"),
            suppressed: false,
            op: FeatureOp::Extrude(Extrude {
                sketch: sk.id.clone(),
                profile: prof.clone(),
                distance: Expr(format!("p_{}", s % 50)),
                operation: if s == 0 {
                    BooleanOp::New
                } else {
                    BooleanOp::Join
                },
                extra: Extra::new(),
            }),
            extra: Extra::new(),
        });
        for k in 0..9 {
            if features.len() >= n_features {
                break;
            }
            let a = &prof[k % 4];
            let b = &prof[(k + 1) % 4];
            features.push(Feature {
                id: ids.next("f"),
                name: format!("Fillet {s}.{k}"),
                suppressed: k == 8,
                op: FeatureOp::Fillet(Fillet {
                    edges: vec![
                        EdgeRef {
                            faces: [face(&fx, "side", Some(a)), face(&fx, "side", Some(b))],
                            occurrence: 0,
                            extra: Extra::new(),
                        },
                        EdgeRef {
                            faces: [face(&fx, "side", Some(a)), face(&fx, "end_cap", None)],
                            occurrence: 0,
                            extra: Extra::new(),
                        },
                    ],
                    radius: Expr(format!("0.5 + {k} * 0.1")),
                    extra: Extra::new(),
                }),
                extra: Extra::new(),
            });
        }
        sketches.push(sk);
        prev_extrude = Some(fx);
        if features.len() >= n_features {
            break;
        }
    }
    features.truncate(n_features);
    Document {
        schema_version: SCHEMA_VERSION,
        schema_minor: SCHEMA_MINOR,
        units: "mm".into(),
        next_id: next,
        parameters,
        sketches,
        features,
        extra: Extra::new(),
    }
}

/// A toy mesh of roughly `tris` triangles for the cache-size measurement.
pub fn synthetic_mesh(tris: usize) -> Mesh {
    let side = ((tris / 2) as f64).sqrt().ceil() as u32 + 1;
    let mut positions = Vec::new();
    for j in 0..side {
        for i in 0..side {
            let (x, y) = (i as f32, j as f32);
            positions.push([x, y, (x * 0.1).sin() * (y * 0.1).cos()]);
        }
    }
    let mut indices = Vec::new();
    for j in 0..side - 1 {
        for i in 0..side - 1 {
            let a = j * side + i;
            indices.extend_from_slice(&[a, a + 1, a + side, a + 1, a + side + 1, a + side]);
        }
    }
    Mesh { positions, indices }
}
