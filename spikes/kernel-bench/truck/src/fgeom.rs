//! Geometry types able to carry truck's fillet output.
//!
//! `truck_modeling::{Curve, Surface}` cannot represent the p-curves,
//! intersection curves and `ApproxFilletSurface` that
//! `truck_shapeops::fillet` produces, so (exactly like truck's own
//! `fillet_cube` test in `truck-shapeops/src/fillet/tests.rs`) the caller has
//! to supply its own geometry enums. We wrap the modeling types in a
//! `Modeling` variant so any solid built with `truck_modeling::builder` can
//! be mapped into these types without loss.

use truck_geometry::prelude::*;
use truck_modeling::{Curve, Surface};

/// Curve type for filleted shapes.
#[derive(
    Clone,
    Debug,
    ParametricCurve,
    BoundedCurve,
    Cut,
    SearchNearestParameterD1,
    SearchParameterD1,
    ParameterDivision1D,
    Invertible,
)]
pub enum FCurve {
    Modeling(Curve),
    Parametric(PCurve<BSplineCurve<Point2>, Box<FSurface>>),
    Intersection(IntersectionCurve<Box<FCurve>, Box<FSurface>, Box<FSurface>>),
}

impl ToSameGeometry<FCurve> for IntersectionCurve<FCurve, FSurface, FSurface> {
    fn to_same_geometry(&self) -> FCurve {
        let (surface0, surface1, leader) = self.clone().destruct();
        FCurve::Intersection(IntersectionCurve::new(
            Box::new(surface0),
            Box::new(surface1),
            Box::new(leader),
        ))
    }
}

impl ToSameGeometry<FCurve> for PCurve<BSplineCurve<Point2>, FSurface> {
    fn to_same_geometry(&self) -> FCurve {
        let (curve, surface) = self.clone().decompose();
        FCurve::Parametric(PCurve::new(curve, Box::new(surface)))
    }
}

/// Surface type for filleted shapes.
#[derive(
    Clone,
    Debug,
    ParametricSurface3D,
    SearchParameterD2,
    SearchNearestParameterD2,
    ParameterDivision2D,
)]
pub enum FSurface {
    Modeling(Surface),
    Fillet(ApproxFilletSurface<Box<FSurface>, Box<FSurface>>),
    Processor(Processor<Box<FSurface>, Matrix4>),
}

impl ToSameGeometry<FSurface> for ApproxFilletSurface<FSurface, FSurface> {
    fn to_same_geometry(&self) -> FSurface { FSurface::Fillet(self.clone().into()) }
}

// `ApproxFilletSurface` is not `Invertible`; truck's test wraps it in a
// `Processor` to invert, and so do we.
impl Invertible for FSurface {
    fn invert(&mut self) {
        match self {
            Self::Modeling(s) => s.invert(),
            Self::Fillet(_) => {
                let mut processor = Processor::new(Box::new(self.clone()));
                processor.invert();
                *self = Self::Processor(processor);
            }
            Self::Processor(p) => p.invert(),
        }
    }
    fn inverse(&self) -> Self {
        let mut s = self.clone();
        s.invert();
        s
    }
}

pub type FShell = truck_topology::Shell<Point3, FCurve, FSurface>;
pub type FSolid = truck_topology::Solid<Point3, FCurve, FSurface>;
pub type FEdge = truck_topology::Edge<Point3, FCurve>;

/// Map a solid built with `truck_modeling` into the fillet-capable types.
pub fn to_fsolid(solid: &truck_modeling::Solid) -> FSolid {
    solid.mapped(
        |p| *p,
        |c| FCurve::Modeling(c.clone()),
        |s| FSurface::Modeling(s.clone()),
    )
}
