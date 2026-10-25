// Tests de l'éditeur d'esquisse, revue doc 19, lot H3 (avant la 0.1 alpha : modélisation
// de pièce, rapport PIE3). Fichier propre au lot.

use super::*;

/// Box 80 × 50 × 20, Plane1 at z = 30 above it, an empty sketch `Top` on Plane1 being
/// edited with the line tool, the box given as the part behind the sketch; 4 px/mm,
/// origin at the centre of the view.
fn sketch_above_a_box() -> Harness {
    let mut h = Harness::new(Some("line"));
    h.exec("sketch.create", json!({"name": "Base"}));
    h.exec(
        "sketch.rectangle",
        json!({"sketch": "Base", "corner": [0.0, 0.0], "width": "80 mm", "height": "50 mm"}),
    );
    h.exec(
        "design.extrude",
        json!({"profile": "Base", "distance": "20 mm"}),
    );
    h.exec(
        "design.plane",
        json!({"base": "XY", "distance": "30 mm"}),
    );
    h.exec(
        "design.sketch.create",
        json!({"name": "Top", "plane": "Plane1", "references": true}),
    );
    let doc = h.host.doc();
    let id = doc.by_name("Top").expect("sketch").id.to_string();
    let meshes = crate::model::body_views(doc, &mut crate::model::MeshCache::default())
        .into_iter()
        .map(|b| b.mesh)
        .collect();
    h.wb.set_part(h.host.revision(), meshes);
    h.selection = Selection {
        object: Some(id),
        entity: None,
    };
    h.frame(Vec::new());
    h.frame(Vec::new());
    h.wb.view.transform = gustave_canvas2d::transform::ViewTransform {
        scale: 4.0,
        origin_x: 400.0,
        origin_y: 300.0,
    };
    h.wb.view.fit_pending = false;
    h.frame(Vec::new());
    h
}

/// R-1605 (PIE3-4) : esquisser sur un plan au-dessus de la pièce montre la pièce en
/// arrière-plan (scène inactive, ajoutée après les esquisses) et ses coins accrochent le
/// curseur, sans contrainte.
#[test]
fn r1605_the_part_is_drawn_behind_a_sketch_on_a_plane_and_its_corners_snap() {
    let mut h = sketch_above_a_box();
    let (_, scene, points) = h.wb.underlay.built.as_ref().expect("background scene");
    assert!(scene.inactive);
    assert!(scene.prims.len() >= 4, "{} segments", scene.prims.len());
    for corner in [(0.0, 0.0), (80.0, 0.0), (80.0, 50.0), (0.0, 50.0)] {
        assert!(
            points
                .iter()
                .any(|p| p.distance(Point2::new(corner.0, corner.1)) < 1e-6),
            "corner {corner:?} in {points:?}"
        );
    }
    // Curseur à 4 px du coin (80, 50) : accroché au coin, sans contrainte.
    let corner = h.screen(80.0, 50.0);
    let near = pos2(corner.x + 3.0, corner.y - 2.0);
    h.frame(vec![Event::PointerMoved(near)]);
    h.frame(Vec::new());
    let hover = h.wb.sketcher.hover().copied().expect("hover");
    assert_eq!(hover.kind, SnapKind::Guide, "{hover:?}");
    assert!(hover.at.distance(Point2::new(80.0, 50.0)) < 1e-9);
    h.click(near, PointerButton::Primary);
    let end = h.screen(20.0, 10.0);
    h.click(end, PointerButton::Primary);
    h.key(Key::Escape);
    let s = gustave_sketch_tools::sketch_of(h.host.doc(), "Top").expect("sketch");
    let drawn: Vec<Point2> = s
        .entities()
        .filter(|(_, e)| {
            e.external.is_none() && matches!(e.kind, gustave_sketch::EntityKind::Point { .. })
        })
        .filter_map(|(id, _)| s.point(gustave_sketch::PointId(id)).ok())
        .collect();
    assert!(
        drawn
            .iter()
            .any(|p| p.distance(Point2::new(80.0, 50.0)) < 1e-6),
        "{drawn:?}"
    );
}

/// R-1605 : la pièce n'est pas dans la liste des scènes pointables (les indices des
/// esquisses ne bougent pas) : la scène d'arrière-plan est la dernière.
#[test]
fn r1605_the_background_scene_comes_last() {
    let h = sketch_above_a_box();
    let (_, scene, _) = h.wb.underlay.built.as_ref().expect("background scene");
    assert_eq!(scene.name, underlay::UNDERLAY_NAME);
    assert!(scene.object_id.is_empty());
}
