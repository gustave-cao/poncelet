//! Parametric L-bracket built only through `design.*` / `sketch.*` operations: a base
//! plate and a wall joined together, two holes cut in each. Prints the mass properties
//! and the rebuild profile, then writes `bracket.stl` and `bracket.glb`.
//!
//! ```text
//! cargo run --release -p poncelet-core --example bracket -- <output-dir>
//! ```

use gustave_api::{ExecOptions, Session};
use gustave_document::Document;
use serde_json::{Value, json};
use std::error::Error;
use std::path::PathBuf;

fn run(s: &mut Session, op: &str, p: Value) -> Result<Value, Box<dyn Error>> {
    let res = poncelet_core::registry().execute(s, op, p, ExecOptions::default())?;
    if !res.errors.is_empty() {
        return Err(format!("{op}: {:?}", res.errors).into());
    }
    Ok(res.result)
}

fn main() -> Result<(), Box<dyn Error>> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| {
        std::env::temp_dir()
            .join("poncelet-bracket")
            .display()
            .to_string()
    }));
    std::fs::create_dir_all(&out)?;
    let mut s = poncelet_core::session(Document::new("bracket"), "example");

    for (name, value) in [
        ("length", "80 mm"),
        ("depth", "40 mm"),
        ("height", "60 mm"),
        ("t", "8 mm"),
        ("hole_r", "4 mm"),
    ] {
        run(
            &mut s,
            "core.parameter.set",
            json!({"name": name, "value": value, "unit": "mm"}),
        )?;
    }

    // Base plate on XY.
    run(&mut s, "sketch.create", json!({"name": "BaseSketch"}))?;
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "BaseSketch", "width": "length", "height": "depth"}),
    )?;
    run(
        &mut s,
        "design.extrude",
        json!({"name": "Base", "profile": "BaseSketch", "distance": "t",
               "material": "aluminium-6061"}),
    )?;

    // Wall on XZ (normal −Y), extruded towards +Y and joined to the base.
    run(&mut s, "sketch.create", json!({"name": "WallSketch"}))?;
    run(
        &mut s,
        "sketch.rectangle",
        json!({"sketch": "WallSketch", "width": "length", "height": "height"}),
    )?;
    run(
        &mut s,
        "design.extrude",
        json!({"name": "Wall", "profile": "WallSketch", "distance": "t", "plane": "XZ",
               "direction": "reverse", "operation": "join", "target": "Base"}),
    )?;

    // Two holes through the base, two through the wall.
    run(&mut s, "sketch.create", json!({"name": "BaseHoles"}))?;
    run(&mut s, "sketch.create", json!({"name": "WallHoles"}))?;
    for x in [20.0, 60.0] {
        run(
            &mut s,
            "sketch.add_circle",
            json!({"sketch": "BaseHoles", "center": [x, 26.0], "radius": 4.0}),
        )?;
        run(
            &mut s,
            "sketch.add_circle",
            json!({"sketch": "WallHoles", "center": [x, 40.0], "radius": 4.0}),
        )?;
    }
    run(
        &mut s,
        "design.extrude",
        json!({"name": "BaseHolesCut", "profile": "BaseHoles", "distance": "t + 2 mm",
               "plane_offset": "-1 mm", "operation": "cut", "target": "Base"}),
    )?;
    run(
        &mut s,
        "design.extrude",
        json!({"name": "WallHolesCut", "profile": "WallHoles", "distance": "t + 2 mm",
               "plane": "XZ", "plane_offset": "1 mm", "direction": "reverse",
               "operation": "cut", "target": "Base"}),
    )?;

    let check = run(&mut s, "design.check", json!({}))?;
    println!("check: ok = {}", check["ok"]);
    let mp = run(&mut s, "design.mass_properties", json!({}))?;
    for b in mp["bodies"].as_array().into_iter().flatten() {
        println!(
            "body {} ({}): volume {:.1} mm³, area {:.1} mm², mass {:.1} g, centroid {}",
            b["body"],
            b["material"],
            b["volume_mm3"].as_f64().unwrap_or(0.0),
            b["area_mm2"].as_f64().unwrap_or(0.0),
            b["mass_g"].as_f64().unwrap_or(0.0),
            b["centroid"]
        );
    }

    // Parametric change: a taller wall.
    run(
        &mut s,
        "core.parameter.set",
        json!({"name": "height", "value": "75 mm", "unit": "mm"}),
    )?;
    let mp = run(&mut s, "design.mass_properties", json!({}))?;
    println!(
        "with height = 75 mm: mass {:.1} g",
        mp["total_mass_kg"].as_f64().unwrap_or(0.0) * 1e3
    );

    let prof = run(&mut s, "design.profile_rebuild", json!({}))?;
    println!(
        "cold rebuild: {:.1} ms",
        prof["total_ms"].as_f64().unwrap_or(0.0)
    );
    for f in prof["features"].as_array().into_iter().flatten().take(5) {
        println!(
            "  {:<14} {:<16} {:>8.2} ms",
            f["name"].as_str().unwrap_or("?"),
            f["kind"].as_str().unwrap_or("?"),
            f["ms"].as_f64().unwrap_or(0.0)
        );
    }

    for file in ["bracket.stl", "bracket.glb"] {
        let path = out.join(file);
        let r = run(&mut s, "design.export", json!({"path": path}))?;
        println!(
            "wrote {} ({} bytes, {} triangles)",
            path.display(),
            r["bytes"],
            r["triangles"]
        );
    }
    Ok(())
}
