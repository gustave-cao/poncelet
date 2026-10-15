//! In-process cache of built shapes.
//!
//! Document outputs are plain [`gustave_document::Value`]s, so the solids produced by
//! design features live here, keyed by `(object id, input hash)`. The input hash (the
//! `shape_key` output) covers everything that determines the shape: solved sketch
//! geometry, evaluated parameters, placement, operation and the target's own key. The
//! cache is an optimisation only: a missing entry is rebuilt deterministically.

use gustave_document::ObjectId;
use kernel_api::{FaceDescriptor, Kernel, MassProperties, TopoHistory, ValidityReport};
use kernel_mesh::{MeshKernel, MeshSolid};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

/// A solid built by a design feature, with its derived data.
#[derive(Debug, Clone)]
pub struct BuiltShape {
    /// The solid.
    pub solid: MeshSolid,
    /// Topological history of the operation that produced it.
    pub history: TopoHistory,
    /// Named faces with their geometric signature.
    pub faces: Vec<FaceDescriptor>,
    /// Mass properties for a unit density (scale `mass` and `inertia` by the density).
    pub unit_mass: MassProperties,
    /// Validity report of the solid.
    pub validity: ValidityReport,
}

impl BuiltShape {
    /// Computes the derived data of a solid.
    pub fn new(
        kernel: &MeshKernel,
        solid: MeshSolid,
        history: TopoHistory,
    ) -> Result<Self, String> {
        let faces = kernel.faces(&solid).map_err(|e| e.to_string())?;
        let unit_mass = kernel
            .mass_properties(&solid, 1.0)
            .map_err(|e| e.to_string())?;
        let validity = kernel.check(&solid);
        Ok(Self {
            solid,
            history,
            faces,
            unit_mass,
            validity,
        })
    }
}

struct Entry {
    shape: Arc<BuiltShape>,
    last_use: u64,
}

#[derive(Default)]
struct Inner {
    map: HashMap<(ObjectId, u64), Entry>,
    tick: u64,
    hits: u64,
    misses: u64,
}

/// Cache statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CacheStats {
    /// Entries currently stored.
    pub entries: usize,
    /// Successful lookups.
    pub hits: u64,
    /// Failed lookups.
    pub misses: u64,
}

/// Thread-safe, bounded (least recently used) cache of built shapes; cheap to clone
/// (clones share the same storage).
#[derive(Clone)]
pub struct ShapeCache {
    inner: Arc<Mutex<Inner>>,
    capacity: usize,
}

impl std::fmt::Debug for ShapeCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShapeCache")
            .field("capacity", &self.capacity)
            .field("stats", &self.stats())
            .finish()
    }
}

impl ShapeCache {
    /// Default capacity of the global cache (number of shapes).
    pub const DEFAULT_CAPACITY: usize = 512;

    /// Creates an empty cache holding at most `capacity` shapes (at least 1).
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner::default())),
            capacity: capacity.max(1),
        }
    }

    /// The process-wide cache used by [`crate::features`] and the `design.*` operations.
    pub fn global() -> &'static ShapeCache {
        static GLOBAL: OnceLock<ShapeCache> = OnceLock::new();
        GLOBAL.get_or_init(|| ShapeCache::new(Self::DEFAULT_CAPACITY))
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic while holding the lock cannot leave the map inconsistent (single
        // insert/remove calls), so a poisoned lock is still usable.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Looks up a shape.
    pub fn get(&self, object: ObjectId, key: u64) -> Option<Arc<BuiltShape>> {
        let mut g = self.lock();
        g.tick += 1;
        let tick = g.tick;
        match g.map.get_mut(&(object, key)) {
            Some(e) => {
                e.last_use = tick;
                let s = e.shape.clone();
                g.hits += 1;
                Some(s)
            }
            None => {
                g.misses += 1;
                None
            }
        }
    }

    /// Stores a shape (evicting the least recently used entries beyond the capacity).
    pub fn insert(&self, object: ObjectId, key: u64, shape: Arc<BuiltShape>) {
        let mut g = self.lock();
        g.tick += 1;
        let tick = g.tick;
        g.map.insert(
            (object, key),
            Entry {
                shape,
                last_use: tick,
            },
        );
        while g.map.len() > self.capacity {
            let oldest = g
                .map
                .iter()
                .min_by_key(|(_, e)| e.last_use)
                .map(|(k, _)| *k);
            match oldest {
                Some(k) => {
                    g.map.remove(&k);
                }
                None => break,
            }
        }
    }

    /// Removes every entry.
    pub fn clear(&self) {
        self.lock().map.clear();
    }

    /// Current statistics.
    pub fn stats(&self) -> CacheStats {
        let g = self.lock();
        CacheStats {
            entries: g.map.len(),
            hits: g.hits,
            misses: g.misses,
        }
    }
}

/// Stable 64-bit FNV-1a hasher: identical inputs give identical keys across runs,
/// platforms and Rust versions (unlike `std`'s `DefaultHasher`).
#[derive(Debug, Clone)]
pub(crate) struct StableHasher(u64);

impl StableHasher {
    pub(crate) fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    pub(crate) fn bytes(&mut self, data: &[u8]) -> &mut Self {
        for b in data {
            self.0 ^= u64::from(*b);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
        self
    }

    pub(crate) fn str(&mut self, s: &str) -> &mut Self {
        self.u64(s.len() as u64);
        self.bytes(s.as_bytes())
    }

    pub(crate) fn u64(&mut self, v: u64) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    pub(crate) fn f64(&mut self, v: f64) -> &mut Self {
        // Normalise -0.0 so that equal values hash equally.
        let v = if v == 0.0 { 0.0 } else { v };
        self.u64(v.to_bits())
    }

    /// Hashes profile curves (entity ids and exact coordinates).
    pub(crate) fn curves(&mut self, sc: &crate::profile::SketchCurves) -> &mut Self {
        use gustave_geom::Curve2;
        self.u64(sc.curves.len() as u64);
        for (c, e) in sc.curves.iter().zip(&sc.entities) {
            self.u64(u64::from(*e));
            match c {
                Curve2::Line(l) => {
                    self.str("L")
                        .f64(l.start.x)
                        .f64(l.start.y)
                        .f64(l.end.x)
                        .f64(l.end.y);
                }
                Curve2::Circle(k) => {
                    self.str("C").f64(k.center.x).f64(k.center.y).f64(k.radius);
                }
                Curve2::Arc(a) => {
                    self.str("A")
                        .f64(a.center.x)
                        .f64(a.center.y)
                        .f64(a.radius)
                        .f64(a.start_angle)
                        .f64(a.end_angle);
                }
                other => {
                    self.str(&format!("{other:?}"));
                }
            }
        }
        self
    }

    pub(crate) fn finish(&self) -> u64 {
        self.0
    }
}

/// Text form of a shape key (as stored in the `shape_key` output).
pub fn key_to_text(key: u64) -> String {
    format!("{key:016x}")
}

/// Parses the text form of a shape key.
pub fn key_from_text(text: &str) -> Option<u64> {
    u64::from_str_radix(text, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel_api::gustave_math::Transform3;
    use kernel_api::{ExtrudeParams, Profile};

    fn shape() -> Arc<BuiltShape> {
        let k = MeshKernel::new();
        let p = Profile::rectangle(Transform3::IDENTITY, 0.0, 0.0, 1.0, 1.0).expect("profile");
        let op = k
            .extrude(&p, &ExtrudeParams::new("E", 1.0))
            .expect("extrude");
        Arc::new(BuiltShape::new(&k, op.shape, op.history).expect("built"))
    }

    #[test]
    fn lru_eviction_and_stats() {
        let c = ShapeCache::new(2);
        let (a, b, d) = (ObjectId::new(), ObjectId::new(), ObjectId::new());
        let s = shape();
        c.insert(a, 1, s.clone());
        c.insert(b, 1, s.clone());
        assert!(c.get(a, 1).is_some()); // a is now more recent than b
        c.insert(d, 1, s);
        assert!(c.get(b, 1).is_none());
        assert!(c.get(a, 1).is_some() && c.get(d, 1).is_some());
        let st = c.stats();
        assert_eq!(st.entries, 2);
        assert_eq!((st.hits, st.misses), (3, 1));
        c.clear();
        assert_eq!(c.stats().entries, 0);
    }

    #[test]
    fn stable_hash() {
        let mut h = StableHasher::new();
        h.str("abc").f64(-0.0).u64(3);
        let mut g = StableHasher::new();
        g.str("abc").f64(0.0).u64(3);
        assert_eq!(h.finish(), g.finish());
        assert_eq!(key_from_text(&key_to_text(h.finish())), Some(h.finish()));
    }
}
