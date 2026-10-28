//! Standard fasteners (screws, nuts, washers) generated from the Cuvier tables (lot L2
//! of doc 19, ADR-0033).
//!
//! Conception (français) : une vis, un écrou ou une rondelle insérés dans un assemblage
//! sont des `design.component` sans fichier de pièce. La propriété `standard`
//! (`{"family", "size", "length"}`) dit ce qu'ils sont ; la copie figée (`snapshot`)
//! est construite en mémoire par les générateurs de Cuvier (`cuvier-gen`, tables de
//! dimensions sourcées, géométrie simplifiée sans filet modélisé) : même forme qu'une
//! pièce insérée par référence, plus un bloc `standard` (désignation de la nomenclature,
//! diamètre, pas, hauteur). Le recalcul ne régénère rien : il lit la copie figée, comme
//! pour une pièce ; l'assemblage se rouvre donc à l'identique même si les tables changent
//! (une future version des tables ne modifiera que les nouvelles insertions).
//!
//! Repères publiés (coordonnées de la pièce, convention de Cuvier : axe Z, face d'appui
//! en `z = 0`) : `Fastener.axis` (axe orienté de la face d'appui vers la tige, −Z),
//! `Fastener.seat` (plan d'appui : dessous de tête, face d'appui de l'écrou ou de la
//! rondelle, normale −Z), `Fastener.top` (face opposée, normale +Z) et, pour une vis,
//! `Fastener.tip` (bout de la tige). Le filetage (externe pour une vis, interne pour un
//! écrou) est enregistré sur la fonction `Fastener` : les liaisons hélicoïdales y lisent
//! leur pas et l'appariement des filetages est contrôlé comme pour une pièce.

use super::solver::Primitive;
use crate::threads::{Hand, Thread, ThreadKind};
use cuvier_gen::{Family, FamilyId, GenError, Request};
use gustave_document::Fault;
use kernel_api::gustave_math::{Point3, Vec3};

/// Feature name of the datums and thread of a generated fastener.
pub const FASTENER_FEATURE: &str = "Fastener";
/// Axis datum (from the seat towards the shank, part −Z).
pub const AXIS_DATUM: &str = "Fastener.axis";
/// Seat plane datum (bearing face, normal −Z).
pub const SEAT_DATUM: &str = "Fastener.seat";
/// Opposite face (normal +Z).
pub const TOP_DATUM: &str = "Fastener.top";
/// Tip of a screw (normal −Z).
pub const TIP_DATUM: &str = "Fastener.tip";

/// What a standard fastener is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FastenerKind {
    /// Screw (head, shank of length `l`).
    Screw,
    /// Hexagon nut.
    Nut,
    /// Plain washer.
    Washer,
}

/// Fastener families of the Cuvier tables, with their kind.
pub const FAMILIES: [(&str, FastenerKind); 4] = [
    ("iso4762", FastenerKind::Screw),
    ("iso4017", FastenerKind::Screw),
    ("iso4032", FastenerKind::Nut),
    ("iso7089", FastenerKind::Washer),
];

/// Default screw family (socket head cap screw).
pub const DEFAULT_SCREW: &str = "iso4762";
/// Nut family used by the stacking of `design.fasten`.
pub const NUT_FAMILY: &str = "iso4032";
/// Washer family used by the stacking of `design.fasten`.
pub const WASHER_FAMILY: &str = "iso7089";

/// Kind of a family id (`None`: not a fastener family).
pub fn family_kind(family: &str) -> Option<FastenerKind> {
    let f = normalize_family(family);
    FAMILIES.iter().find(|(id, _)| *id == f).map(|(_, k)| *k)
}

/// Canonical family id (`ISO 4762`, `din912` → `iso4762`).
pub fn normalize_family(family: &str) -> String {
    let f: String = family
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_')
        .collect::<String>()
        .to_ascii_lowercase();
    if f == "din912" { "iso4762".into() } else { f }
}

/// Canonical size spelling (`m6` → `M6`).
pub fn normalize_size(size: &str) -> String {
    let t = size.trim();
    match t.strip_prefix(['m', 'M']) {
        Some(rest) => format!("M{rest}"),
        None => t.to_string(),
    }
}

fn unknown(family: &str, size: &str, length: Option<f64>, issue: &str) -> Fault {
    Fault::new(
        crate::codes::FASTENER_UNKNOWN,
        format!(
            "cannot make the standard part {family} {size}{}: {issue}",
            length.map_or(String::new(), |l| format!(" x {l} mm"))
        ),
    )
    .with("family", family)
    .with("size", size)
    .with("length_mm", length.unwrap_or(0.0))
}

fn load(family: &str) -> Result<Family, Fault> {
    let f = normalize_family(family);
    let id = FamilyId::parse(&f)
        .filter(|_| family_kind(&f).is_some())
        .ok_or_else(|| unknown(family, "", None, "unknown family").with("issue", "family"))?;
    Family::load(id).map_err(|e| {
        unknown(family, "", None, &e.to_string())
            .with("issue", "geometry")
            .with("detail", e.to_string())
    })
}

/// Sizes of a family (`M3`, `M4`…).
pub fn sizes(family: &str) -> Vec<String> {
    load(family)
        .map(|f| f.table().sizes().into_iter().map(str::to_string).collect())
        .unwrap_or_default()
}

/// Nominal diameter of a size (`d` column; `None` for an unknown size).
pub fn nominal_diameter(family: &str, size: &str) -> Option<f64> {
    let f = load(family).ok()?;
    let row = f.table().row(&normalize_size(size))?;
    row.get("d").or_else(|_| row.get("d1")).ok()
}

/// A value of the table row (`k`, `m`, `h`, `pitch`…).
pub fn table_value(family: &str, size: &str, column: &str) -> Option<f64> {
    let f = load(family).ok()?;
    f.table().row(&normalize_size(size))?.get(column).ok()
}

/// Usual nominal lengths of a screw size within the lengths the generator accepts
/// (series of the Cuvier length rules), increasing.
pub fn screw_lengths(family: &str, size: &str) -> Vec<f64> {
    let Ok(f) = load(family) else {
        return Vec::new();
    };
    let Some(row) = f.table().row(&normalize_size(size)) else {
        return Vec::new();
    };
    let Ok(Some((lo, hi))) = f.length_range(row) else {
        return Vec::new();
    };
    f.lengths()
        .screws
        .series
        .iter()
        .copied()
        .filter(|l| *l >= lo - 1e-9 && *l <= hi + 1e-9)
        .collect()
}

/// Allowed length range of a screw size (mm).
pub fn screw_length_range(family: &str, size: &str) -> Option<(f64, f64)> {
    let f = load(family).ok()?;
    let row = f.table().row(&normalize_size(size))?;
    f.length_range(row).ok().flatten()
}

/// Largest size of `family` whose nominal diameter is below `diameter` (a screw that
/// passes through a plain hole).
pub fn size_for_diameter(family: &str, diameter: f64) -> Option<String> {
    let f = load(family).ok()?;
    f.table()
        .rows
        .iter()
        .rfind(|r| r.get("d").is_ok_and(|d| d < diameter - 1e-9))
        .map(|r| r.size.clone())
}

fn thread_for(size: &str, kind: ThreadKind, length: Option<f64>) -> Option<Thread> {
    let spec = crate::threads::find_size(size)?;
    let mut t = Thread::from_spec(spec, kind, "", Hand::Right, 1).ok()?;
    t.length_mm = length;
    Some(t)
}

fn datum(name: &str, prim: &Primitive) -> serde_json::Value {
    super::component::datum_json(name, FASTENER_FEATURE, prim)
}

fn plane(z: f64, up: bool) -> Primitive {
    Primitive::Plane {
        point: Point3::new(0.0, 0.0, z),
        normal: if up { Vec3::Z } else { -Vec3::Z },
    }
}

/// A generated standard part: the `standard` property and the frozen copy.
#[derive(Debug, Clone)]
pub struct GeneratedFastener {
    /// Value of the `standard` property of the component (`family`, `size`, `length`).
    pub standard: serde_json::Value,
    /// Frozen copy (`snapshot` property).
    pub snapshot: serde_json::Value,
    /// Component name proposed (`ISO4762_M6x20`).
    pub name: String,
    /// Kind.
    pub kind: FastenerKind,
}

/// Generates a standard fastener from the Cuvier tables: `family` (`iso4762`,
/// `iso4017`, `iso4032`, `iso7089`), `size` (`M6`) and, for a screw, `length` (mm).
pub fn generate(family: &str, size: &str, length: Option<f64>) -> Result<GeneratedFastener, Fault> {
    let fam = load(family)?;
    let family = fam.id().as_str().to_string();
    let kind = family_kind(&family).unwrap_or(FastenerKind::Screw);
    let size = normalize_size(size);
    let length = if kind == FastenerKind::Screw {
        length
    } else {
        None
    };
    let req = Request {
        size: size.clone(),
        length,
    };
    let k = cuvier_gen::geometry::kernel(cuvier_gen::geometry::DEFAULT_CHORDAL_TOLERANCE);
    let part = fam.build(&req, &k).map_err(|e| {
        let f = unknown(&family, &size, length, &e.to_string());
        match e {
            GenError::UnknownSize { available, .. } => {
                f.with("issue", "size").with("available", available)
            }
            GenError::Request(_) => {
                let f = f.with("issue", "length");
                match screw_length_range(&family, &size) {
                    Some((lo, hi)) => f.with("min_mm", lo).with("max_mm", hi),
                    None => f,
                }
            }
            other => f
                .with("issue", "geometry")
                .with("detail", other.to_string()),
        }
    })?;
    let row = &part.row;
    let get = |c: &str| row.get(c).unwrap_or(0.0);
    let (d, height) = match kind {
        FastenerKind::Screw => (get("d"), get("k")),
        FastenerKind::Nut => (get("d"), get("m")),
        FastenerKind::Washer => (get("d"), get("h")),
    };
    let pitch = match kind {
        FastenerKind::Washer => 0.0,
        _ => get("pitch"),
    };
    let l = part.request.length;
    let mut datums = vec![
        datum(
            AXIS_DATUM,
            &Primitive::Axis {
                point: Point3::ORIGIN,
                direction: -Vec3::Z,
            },
        ),
        datum(SEAT_DATUM, &plane(0.0, false)),
        datum(TOP_DATUM, &plane(height, true)),
    ];
    if let (FastenerKind::Screw, Some(l)) = (kind, l) {
        datums.push(datum(TIP_DATUM, &plane(-l, false)));
    }
    let thread = match kind {
        FastenerKind::Screw => thread_for(&size, ThreadKind::External, l),
        FastenerKind::Nut => thread_for(&size, ThreadKind::Internal, Some(height)),
        FastenerKind::Washer => None,
    };
    let threads: Vec<serde_json::Value> = thread
        .iter()
        .map(|t| serde_json::json!({"feature": FASTENER_FEATURE, "thread": t}))
        .collect();
    let density =
        crate::material::material(crate::material::DEFAULT_MATERIAL).map_or(0.0, |m| m.density());
    let standard = serde_json::json!({
        "family": family,
        "size": size,
        "length": l,
        "designation": part.name_fr,
        "designation_en": part.name_en,
        "d": d,
        "pitch": pitch,
        "height": height,
        "table_revision": fam.table().table.revision,
        "generator": format!("{} {}", cuvier_gen::GENERATOR, cuvier_gen::GENERATOR_VERSION),
    });
    let snapshot = serde_json::json!({
        "title": part.name_fr,
        "bodies": [{
            "name": "Body",
            "hidden": false,
            "material": crate::material::DEFAULT_MATERIAL,
            "density": density,
            "mesh": super::component::mesh_json(part.solid.mesh()),
        }],
        "datums": datums,
        "threads": threads,
        "holes": [],
        "standard": standard,
    });
    let name = component_name(&family, &part.designation);
    let mut request = serde_json::json!({"family": family, "size": size});
    if let Some(l) = l {
        request["length"] = l.into();
    }
    Ok(GeneratedFastener {
        standard: request,
        snapshot,
        name,
        kind,
    })
}

/// Object name of a generated component (`ISO4762_M6x20`, `ISO4032_M6`).
pub fn component_name(family: &str, designation: &str) -> String {
    let d: String = designation
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    format!("{}_{d}", family.to_ascii_uppercase())
}

/// `true` when the `standard` property `v` asks for the same part as
/// (`family`, `size`, `length`).
pub fn same_request(v: &serde_json::Value, family: &str, size: &str, length: Option<f64>) -> bool {
    let fam = v.get("family").and_then(serde_json::Value::as_str);
    let sz = v.get("size").and_then(serde_json::Value::as_str);
    let len = v.get("length").and_then(serde_json::Value::as_f64);
    fam == Some(normalize_family(family).as_str())
        && sz == Some(normalize_size(size).as_str())
        && match (len, length) {
            (None, None) => true,
            (Some(a), Some(b)) => (a - (b * 100.0).round() / 100.0).abs() < 1e-9,
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_a_screw_with_its_datums_and_thread() {
        let g = generate("ISO 4762", "m6", Some(20.0)).expect("screw");
        assert_eq!(g.kind, FastenerKind::Screw);
        assert_eq!(g.name, "ISO4762_M6x20");
        let data = super::super::component::parse_snapshot(&g.snapshot, 0).expect("parsed");
        let names: Vec<&str> = data.datums.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, [AXIS_DATUM, SEAT_DATUM, TOP_DATUM, TIP_DATUM]);
        assert_eq!(data.threads.len(), 1);
        assert_eq!(data.threads[0].thread.pitch_mm, Some(1.0));
        let st = data.standard.expect("standard");
        assert_eq!((st.d, st.pitch, st.height), (6.0, 1.0, 6.0));
        assert!(st.designation.contains("M6x20"), "{}", st.designation);
        // Déterminisme : deux générations identiques au bit près.
        let again = generate("iso4762", "M6", Some(20.0)).expect("screw");
        assert_eq!(g.snapshot, again.snapshot);
    }

    #[test]
    fn coded_refusals() {
        let e = generate("iso4762", "M7", Some(20.0)).expect_err("size");
        assert_eq!(e.code, crate::codes::FASTENER_UNKNOWN);
        assert_eq!(e.params["issue"], "size");
        let e = generate("iso4762", "M6", Some(500.0)).expect_err("length");
        assert_eq!(e.params["issue"], "length");
        let e = generate("iso9999", "M6", None).expect_err("family");
        assert_eq!(e.params["issue"], "family");
    }

    #[test]
    fn proposals_from_tables() {
        assert_eq!(size_for_diameter(DEFAULT_SCREW, 6.6).as_deref(), Some("M6"));
        assert_eq!(size_for_diameter(DEFAULT_SCREW, 2.0), None);
        let l = screw_lengths(DEFAULT_SCREW, "M6");
        assert!(
            l.contains(&20.0) && l.iter().all(|x| *x >= 6.0 && *x <= 72.0),
            "{l:?}"
        );
        assert_eq!(table_value(NUT_FAMILY, "M6", "m"), Some(5.2));
    }
}
