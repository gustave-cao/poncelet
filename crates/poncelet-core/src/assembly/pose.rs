//! Rigid placements of occurrences.
//!
//! Conception (français) : une occurrence est placée par un repère orthonormé direct
//! (origine, axes x, y ; z = x × y), stocké en JSON dans la propriété `placement`
//! (`{"origin": [..], "x": [..], "y": [..]}`, mm). Les nombres sont écrits tels quels
//! (aller-retour exact de `serde_json`), si bien qu'un assemblage rechargé est identique
//! au bit près. Le solveur fait tourner chaque occurrence autour de son propre centre
//! (centre de sa boîte englobante locale) : un petit pas de rotation ne la déplace pas
//! au loin.

use kernel_api::gustave_math::{Point3, Transform3, Vec3};

/// Rigid placement: local → world (`world = origin + x·p.x + y·p.y + z·p.z`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// Origin of the local frame in world coordinates (mm).
    pub origin: Point3,
    /// Local X axis (unit).
    pub x: Vec3,
    /// Local Y axis (unit, orthogonal to `x`).
    pub y: Vec3,
}

impl Default for Pose {
    fn default() -> Self {
        Self::IDENTITY
    }
}

fn arr(v: Vec3) -> [f64; 3] {
    [v.x + 0.0, v.y + 0.0, v.z + 0.0]
}

/// Rotates `v` by the rotation vector `w` (axis × angle, Rodrigues).
pub(crate) fn rotate(v: Vec3, w: Vec3) -> Vec3 {
    let angle = w.length();
    if angle == 0.0 {
        return v;
    }
    let k = w * (1.0 / angle);
    let (s, c) = angle.sin_cos();
    v * c + k.cross(v) * s + k * (k.dot(v) * (1.0 - c))
}

/// Unit vector orthogonal to `n` (deterministic choice, as in the canonical frames).
pub(crate) fn orthogonal(n: Vec3) -> Vec3 {
    let seed = if n.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    (seed - n * seed.dot(n)).normalized().unwrap_or(Vec3::Z)
}

/// Rotation vector turning unit vector `a` onto unit vector `b` (smallest rotation; a
/// half turn about a deterministic orthogonal axis when they are opposed).
pub(crate) fn rotation_between(a: Vec3, b: Vec3) -> Vec3 {
    let c = a.cross(b);
    let s = c.length();
    let d = a.dot(b);
    if s < 1e-12 {
        if d > 0.0 {
            return Vec3::ZERO;
        }
        return orthogonal(a) * std::f64::consts::PI;
    }
    c * (s.atan2(d) / s)
}

impl Pose {
    /// Identity placement.
    pub const IDENTITY: Pose = Pose {
        origin: Point3::ORIGIN,
        x: Vec3::X,
        y: Vec3::Y,
    };

    /// Pure translation.
    pub fn translation(v: Vec3) -> Self {
        Self {
            origin: Point3::ORIGIN + v,
            ..Self::IDENTITY
        }
    }

    /// Local Z axis.
    pub fn z(&self) -> Vec3 {
        self.x.cross(self.y)
    }

    /// Local → world point.
    pub fn apply_point(&self, p: Point3) -> Point3 {
        self.origin + self.apply_vec(p.to_vec())
    }

    /// Local → world vector.
    pub fn apply_vec(&self, v: Vec3) -> Vec3 {
        self.x * v.x + self.y * v.y + self.z() * v.z
    }

    /// World → local vector.
    pub fn inverse_vec(&self, v: Vec3) -> Vec3 {
        Vec3::new(v.dot(self.x), v.dot(self.y), v.dot(self.z()))
    }

    /// World → local point.
    pub fn inverse_point(&self, p: Point3) -> Point3 {
        Point3::ORIGIN + self.inverse_vec(p - self.origin)
    }

    /// Inverse placement.
    pub fn inverse(&self) -> Pose {
        let z = self.z();
        let x = Vec3::new(self.x.x, self.y.x, z.x);
        let y = Vec3::new(self.x.y, self.y.y, z.y);
        let o = self.inverse_vec(Point3::ORIGIN - self.origin);
        Pose {
            origin: Point3::ORIGIN + o,
            x,
            y,
        }
    }

    /// `self ∘ other`: applies `other` first, then `self`.
    pub fn compose(&self, other: &Pose) -> Pose {
        Pose {
            origin: self.apply_point(other.origin),
            x: self.apply_vec(other.x),
            y: self.apply_vec(other.y),
        }
    }

    /// The same placement rotated by `w` about the world point `center`, then
    /// translated by `delta`.
    pub fn moved(&self, delta: Vec3, w: Vec3, center: Point3) -> Pose {
        let o = center + rotate(self.origin - center, w) + delta;
        Pose {
            origin: o,
            x: rotate(self.x, w),
            y: rotate(self.y, w),
        }
        .orthonormalized()
    }

    /// Re-orthonormalises the axes (Gram–Schmidt on x then y).
    pub fn orthonormalized(&self) -> Pose {
        let x = self.x.normalized().unwrap_or(Vec3::X);
        let y = (self.y - x * self.y.dot(x))
            .normalized()
            .unwrap_or_else(|| orthogonal(x));
        Pose {
            origin: self.origin,
            x,
            y,
        }
    }

    /// Kernel transform (row-major 3×4).
    pub fn transform(&self) -> Transform3 {
        let z = self.z();
        Transform3 {
            m: [
                [self.x.x, self.y.x, z.x, self.origin.x],
                [self.x.y, self.y.y, z.y, self.origin.y],
                [self.x.z, self.y.z, z.z, self.origin.z],
            ],
        }
    }

    /// JSON form (`placement` property, `transform` output).
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "origin": arr(self.origin.to_vec()),
            "x": arr(self.x),
            "y": arr(self.y),
        })
    }

    /// Reads the JSON form; the axes are re-orthonormalised. `None` when malformed or
    /// degenerate.
    pub fn from_json(v: &serde_json::Value) -> Option<Pose> {
        let p = |k: &str| crate::placement::json_point(v.get(k)?);
        let origin = p("origin")?;
        let x = p("x")?.to_vec();
        let y = p("y")?.to_vec();
        if x.length() < 1e-9 || y.length() < 1e-9 || x.cross(y).length() < 1e-9 {
            return None;
        }
        if ![origin.to_vec(), x, y]
            .iter()
            .all(|v| v.x.is_finite() && v.y.is_finite() && v.z.is_finite())
        {
            return None;
        }
        let pose = Pose { origin, x, y };
        // Les axes déjà orthonormés sont gardés au bit près.
        let ortho = (x.length() - 1.0).abs() < 1e-12
            && (y.length() - 1.0).abs() < 1e-12
            && x.dot(y).abs() < 1e-12;
        Some(if ortho { pose } else { pose.orthonormalized() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Point3, b: Point3) -> bool {
        (a - b).length() < 1e-9
    }

    #[test]
    fn compose_inverse_and_json_roundtrip() {
        let p = Pose::IDENTITY.moved(
            Vec3::new(10.0, -3.0, 7.5),
            Vec3::new(0.3, -0.2, 1.1),
            Point3::new(1.0, 2.0, 3.0),
        );
        let q = p.compose(&p.inverse());
        assert!(close(q.origin, Point3::ORIGIN));
        assert!((q.x - Vec3::X).length() < 1e-12 && (q.y - Vec3::Y).length() < 1e-12);
        let a = Point3::new(4.0, 5.0, 6.0);
        assert!(close(p.inverse_point(p.apply_point(a)), a));
        let back = Pose::from_json(&p.to_json()).expect("json");
        assert_eq!(back, p, "bit-exact roundtrip");
        let t = p.transform();
        assert!(close(t.apply_point(a), p.apply_point(a)));
    }

    #[test]
    fn rotation_between_handles_opposed_vectors() {
        let w = rotation_between(Vec3::Z, -Vec3::Z);
        assert!((rotate(Vec3::Z, w) + Vec3::Z).length() < 1e-12);
        let w = rotation_between(Vec3::X, Vec3::Y);
        assert!((rotate(Vec3::X, w) - Vec3::Y).length() < 1e-12);
        assert_eq!(rotation_between(Vec3::X, Vec3::X), Vec3::ZERO);
    }
}
