//! webxdc (fork): collaborators' selections are drawn live on the grid (`SheetApp::peers`).

use egui::epaint::Shape;
use gridcraft_engine::{Selection, Session};
use gridcraft_ui_egui::{Peer, SheetApp};

fn app() -> egui_kittest::Harness<'static, SheetApp> {
    let mut session = Session::new();
    session.new_workbook();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(4);
    h
}

fn peer(h: &egui_kittest::Harness<'static, SheetApp>, name: &str, sheet: usize, cell: &str, color: usize) -> Peer {
    let doc = h.state().session.active().unwrap().uid;
    let at = gridcraft_engine::core::CellRef::parse(cell).unwrap();
    Peer { name: name.into(), doc, sheet, selection: Selection::at(at), color }
}

fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    fn walk(shape: &Shape, out: &mut Vec<String>) {
        match shape {
            Shape::Text(t) => out.push(t.galley.job.text.clone()),
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    shapes.iter().for_each(|c| walk(&c.shape, &mut out));
    out
}

#[test]
fn a_collaborators_active_cell_is_tagged_with_their_name() {
    let mut h = app();
    let alice = peer(&h, "Alice", 0, "C3", 0);
    h.state_mut().peers.push(alice);
    h.run_steps(3);
    assert!(texts(&h.output().shapes).iter().any(|t| t == "Alice"), "Alice's name tag is drawn");
}

#[test]
fn a_collaborator_on_another_sheet_or_document_is_not_drawn() {
    let mut h = app();
    let mut bob = peer(&h, "Bob", 1, "C3", 1);
    h.state_mut().peers.push(bob.clone());
    bob.sheet = 0;
    bob.doc = bob.doc.wrapping_add(1);
    bob.name = "Bobby".into();
    h.state_mut().peers.push(bob);
    h.run_steps(3);
    let drawn = texts(&h.output().shapes);
    assert!(!drawn.iter().any(|t| t == "Bob" || t == "Bobby"), "{drawn:?}");
}

#[test]
fn hostile_peers_never_panic() {
    let mut h = app();
    let far = peer(&h, "Far", 0, "XFD1048576", usize::MAX);
    let empty = Peer { selection: Selection { ranges: vec![], ..far.selection.clone() }, name: String::new(), ..far.clone() };
    let long = Peer { name: "x".repeat(10_000), ..peer(&h, "", 0, "A1", 7) };
    let gone = Peer { sheet: usize::MAX, ..far.clone() };
    h.state_mut().peers.extend([far, empty, long, gone]);
    h.run_steps(3);
}
