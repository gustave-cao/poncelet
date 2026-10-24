// Sessions complètes de la revue doc 19, lot 1a : avertissement d'une esquisse qui reste
// sur-contrainte en sortant (R-105) et bouton « Contrainte » de la barre (R-106).

use super::*;

/// Enters the sketch mode on the first sketch of the plate; returns its name.
fn enter_sketch(app: &mut App) -> String {
    let sketch = app
        .shell
        .host()
        .doc()
        .objects()
        .find(|o| o.kind == "sketch.sketch")
        .map(|o| o.name.clone())
        .expect("sketch");
    app.shell.select_by_name(&sketch);
    app.frame(Vec::new());
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.select");
    app.shell.run_entry(&app.ctx.clone(), "ui.tool.line");
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(app.wb().mode(), crate::workbench::Mode::Sketch);
    sketch
}

#[test]
fn finishing_an_over_constrained_sketch_warns() {
    let mut app = App::new(plate_host());
    let sketch = enter_sketch(&mut app);
    // Une contrainte en double : l'esquisse devient sur-contrainte.
    let s = gustave_sketch_tools::sketch_of(app.shell.host().doc(), &sketch).expect("sketch");
    let (_, c) = s.constraints().next().expect("constraint");
    let c = serde_json::to_value(c).expect("json");
    app.shell.request(gustave_shell::ShellRequest::Execute {
        op: "sketch.add_constraint".into(),
        params: json!({"sketch": sketch, "constraint": c}),
    });
    app.frame(Vec::new());
    app.frame(Vec::new());
    let scenes = gustave_canvas2d::sketch_scenes(app.shell.host().doc());
    let scene = scenes.iter().find(|s| s.name == sketch).expect("scene");
    assert_eq!(scene.status, gustave_canvas2d::ConstraintStatus::Over);
    assert!(!scene.faulty.is_empty(), "the extra constraint is designated");
    app.shell.request(gustave_shell::ShellRequest::Command(
        crate::workbench::FINISH_SKETCH,
    ));
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(app.wb().mode(), crate::workbench::Mode::Model);
    let start = format!("« {sketch} » reste sur-contrainte");
    assert!(
        toast_texts(&app).iter().any(|t| t.starts_with(&start)),
        "{:?}",
        toast_texts(&app)
    );
}

#[test]
fn constraint_button_is_a_command_not_a_json_form() {
    let mut app = App::new(plate_host());
    enter_sketch(&mut app);
    app.shell.run_entry(&app.ctx.clone(), crate::sketch2d::CONSTRAIN_COMMAND);
    app.frame(Vec::new());
    app.frame(Vec::new());
    assert_eq!(app.shell.open_operation(), None, "no operation form");
    assert!(
        toast_texts(&app)
            .iter()
            .any(|t| t == gustave_widgets::Msg::SkConstrainNeedSelection.text()),
        "{:?}",
        toast_texts(&app)
    );
}
