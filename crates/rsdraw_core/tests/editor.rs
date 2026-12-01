// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The editor driven through its input interface, as a host drives it.

use kurbo::{Point, Vec2};
use rsdraw_core::Editor;
use rsdraw_core::editor::{Key, Modifiers, PointerButton, StyleChange, Tool};
use rsdraw_core::freehand::InkPoint;
use rsdraw_core::geo::GeoKind;
use rsdraw_core::shape::{Shape, ShapeId, ShapeKind};
use rsdraw_core::style::{ColorName, DashStyle, FillStyle, SizeStyle, Style};

const NONE: Modifiers = Modifiers {
    shift: false,
    alt: false,
    command: false,
};

fn drag(editor: &mut Editor, from: (f64, f64), to: (f64, f64)) {
    let (from, to) = (Point::from(from), Point::from(to));
    editor.pointer_move(from, NONE);
    editor.pointer_down(from, PointerButton::Primary, NONE, 1);
    for step in 1..=8 {
        editor.pointer_move(from.lerp(to, f64::from(step) / 8.0), NONE);
    }
    editor.pointer_up(to, PointerButton::Primary, NONE);
}

fn click(editor: &mut Editor, at: (f64, f64)) {
    let at = Point::from(at);
    editor.pointer_move(at, NONE);
    editor.pointer_down(at, PointerButton::Primary, NONE, 1);
    editor.pointer_up(at, PointerButton::Primary, NONE);
}

fn type_text(editor: &mut Editor, text: &str) {
    for c in text.chars() {
        let key = if c == ' ' { Key::Space } else { Key::Char(c) };
        editor.key_down(key, NONE);
    }
}

#[test]
fn a_drag_with_the_rectangle_tool_makes_a_rectangle_and_selects_it() {
    let mut editor = Editor::new();
    editor.set_tool(Tool::Geo(GeoKind::Rectangle));
    drag(&mut editor, (100.0, 100.0), (300.0, 220.0));
    let page = editor.current_page();
    assert_eq!(page.shapes.len(), 1);
    let shape = &page.shapes[0];
    assert!(matches!(shape.kind, ShapeKind::Geo { w, h, .. } if w == 200.0 && h == 120.0));
    assert_eq!((shape.x, shape.y), (100.0, 100.0));
    assert_eq!(editor.tool, Tool::Select);
    assert_eq!(editor.selection, vec![shape.id]);
}

#[test]
fn undo_and_redo_restore_the_document() {
    let mut editor = Editor::new();
    editor.set_tool(Tool::Geo(GeoKind::Ellipse));
    drag(&mut editor, (100.0, 100.0), (300.0, 220.0));
    drag(&mut editor, (200.0, 160.0), (400.0, 160.0));
    assert_eq!(editor.current_page().shapes[0].x, 300.0);
    editor.undo();
    assert_eq!(editor.current_page().shapes[0].x, 100.0);
    editor.undo();
    assert!(editor.current_page().shapes.is_empty());
    editor.redo();
    editor.redo();
    assert_eq!(editor.current_page().shapes[0].x, 300.0);
}

fn board_with_sparse_targets() -> (Editor, Vec<ShapeId>) {
    let mut editor = Editor::new();
    editor.set_tool(Tool::Geo(GeoKind::Rectangle));
    drag(&mut editor, (100.0, 100.0), (200.0, 200.0));
    for _ in 0..40 {
        editor.paste("Label");
    }
    let targets = editor
        .current_page()
        .shapes
        .iter()
        .step_by(2)
        .rev()
        .map(|shape| shape.id)
        .collect();
    (editor, targets)
}

#[test]
fn nudging_a_sparse_selection_preserves_target_order_and_undo_history() {
    let (mut editor, mut live) = board_with_sparse_targets();
    let shapes = editor.current_page().shapes.clone();
    // A loaded page can contain a later occurrence of the same shape ID.
    editor.document.pages[0].shapes.push(shapes[0].clone());
    let before = editor.document.clone();
    // Public callers can supply repeated IDs and IDs that no longer exist.
    live.push(live[2]);
    editor.selection = live.clone();
    editor.selection.insert(3, ShapeId(u64::MAX));
    let targets = editor.selection.clone();
    let delta = Vec2::new(7.0, -4.0);
    editor.nudge(delta);
    assert_eq!(editor.selection, targets);
    for (old, new) in shapes.iter().zip(&editor.current_page().shapes) {
        let count = live.iter().filter(|&&id| id == old.id).count() as f64;
        assert_eq!(new.id, old.id);
        assert_eq!(
            Point::new(new.x, new.y),
            Point::new(old.x, old.y) + delta * count
        );
    }
    assert_eq!(editor.current_page().shapes.last(), Some(&shapes[0]));
    let moved = editor.document.clone();
    editor.undo();
    assert_eq!(editor.document, before);
    assert_eq!(editor.selection, live);
    editor.selection.insert(1, ShapeId(u64::MAX));
    editor.redo();
    assert_eq!(editor.document, moved);
    assert_eq!(editor.selection, live);
}

#[test]
fn cancelling_an_alt_drag_drops_the_copies_from_the_page_and_selection() {
    let (mut editor, targets) = board_with_sparse_targets();
    let count = targets.len();
    editor.selection = targets;
    let before = editor.document.clone();
    let start = before.pages[0].shapes[0].page_center();
    editor.pointer_down(start, PointerButton::Primary, NONE, 1);
    editor.pointer_move(
        start + Vec2::new(20.0, 10.0),
        Modifiers { alt: true, ..NONE },
    );
    assert_eq!(
        editor.current_page().shapes.len(),
        before.pages[0].shapes.len() + count
    );
    assert_eq!(editor.selection.len(), count);
    editor.key_down(Key::Escape, NONE);
    assert_eq!(editor.document, before);
    assert!(editor.selection.is_empty());
    assert!(!editor.history.can_redo());
}

#[test]
fn bulk_styling_includes_the_edited_label_and_resizes_the_selected_text() {
    let (mut editor, mut targets) = board_with_sparse_targets();
    let before = editor.document.clone();
    let shapes = &before.pages[0].shapes;
    let edited = targets.remove(0);
    editor.begin_editing(edited, false);
    editor.selection = targets.clone();
    editor.apply_style(StyleChange::Size(SizeStyle::Xl));
    assert_eq!(editor.selection, targets);
    for (old, new) in shapes.iter().zip(&editor.current_page().shapes) {
        if targets.contains(&old.id) || old.id == edited {
            assert_eq!(new.style.size, SizeStyle::Xl);
            if matches!(new.kind, ShapeKind::Text { .. }) {
                assert!(new.local_bounds().width() > old.local_bounds().width());
                assert!(new.local_bounds().height() > old.local_bounds().height());
            }
        } else {
            assert_eq!(new, old);
        }
    }
    editor.selection.push(edited);
    editor.apply_style(StyleChange::Color(ColorName::Red));
    editor.key_down(Key::Char('!'), NONE);
    assert_eq!(editor.shape(edited).unwrap().text(), Some("Label!"));
    assert_eq!(editor.shape(edited).unwrap().style.color, ColorName::Red);
    editor.end_editing();
    let styled = editor.document.clone();
    editor.undo();
    assert_eq!(editor.document, before);
    editor.redo();
    assert_eq!(editor.document, styled);
}

#[test]
fn a_click_that_changes_nothing_leaves_no_undo_step() {
    let mut editor = Editor::new();
    editor.set_tool(Tool::Geo(GeoKind::Rectangle));
    drag(&mut editor, (100.0, 100.0), (300.0, 220.0));
    click(&mut editor, (100.0, 160.0));
    click(&mut editor, (600.0, 600.0));
    editor.undo();
    assert!(editor.current_page().shapes.is_empty());
}

#[test]
fn a_corner_drag_resizes_and_a_brush_selects() {
    let mut editor = Editor::new();
    editor.set_tool(Tool::Geo(GeoKind::Rectangle));
    drag(&mut editor, (100.0, 100.0), (300.0, 200.0));
    drag(&mut editor, (300.0, 200.0), (400.0, 300.0));
    let shape = &editor.current_page().shapes[0];
    assert!(matches!(shape.kind, ShapeKind::Geo { w, h, .. } if w == 300.0 && h == 200.0));
    click(&mut editor, (700.0, 700.0));
    assert!(editor.selection.is_empty());
    drag(&mut editor, (50.0, 50.0), (150.0, 150.0));
    assert_eq!(editor.selection.len(), 1);
    click(&mut editor, (700.0, 700.0));
    // A brush that lies wholly inside a hollow shape touches nothing.
    drag(&mut editor, (200.0, 150.0), (260.0, 200.0));
    assert!(editor.selection.is_empty());
}

#[test]
fn dragging_follows_the_shape_if_the_page_is_reordered() {
    let mut editor = Editor::new();
    editor.set_tool(Tool::Geo(GeoKind::Rectangle));
    drag(&mut editor, (50.0, 100.0), (150.0, 200.0));
    editor.set_tool(Tool::Geo(GeoKind::Rectangle));
    drag(&mut editor, (350.0, 100.0), (450.0, 200.0));
    let selected = editor.selection[0];
    editor.pointer_down(Point::new(400.0, 150.0), PointerButton::Primary, NONE, 1);
    editor.pointer_move(Point::new(410.0, 160.0), NONE);
    editor.document.pages[0].shapes.swap(0, 1);
    let end = Point::new(420.0, 165.0);
    editor.pointer_move(end, NONE);
    editor.pointer_up(end, PointerButton::Primary, NONE);
    let shapes = &editor.current_page().shapes;
    assert_eq!(shapes[0].id, selected);
    assert_eq!((shapes[0].x, shapes[0].y), (370.0, 115.0));
    assert_eq!((shapes[1].x, shapes[1].y), (50.0, 100.0));
}

#[test]
fn shrinking_a_shift_brush_keeps_only_its_original_selection_and_current_hits() {
    let mut editor = Editor::new();
    for x in [50.0, 250.0, 450.0] {
        editor.set_tool(Tool::Geo(GeoKind::Rectangle));
        drag(&mut editor, (x, 100.0), (x + 100.0, 200.0));
    }
    let shapes = &editor.current_page().shapes;
    let (left, middle, right) = (shapes[0].id, shapes[1].id, shapes[2].id);
    let shift = Modifiers {
        shift: true,
        ..NONE
    };
    editor.pointer_down(Point::ZERO, PointerButton::Primary, shift, 1);
    editor.pointer_move(Point::new(560.0, 220.0), shift);
    assert_eq!(editor.selection, [right, left, middle]);
    let end = Point::new(180.0, 220.0);
    editor.pointer_move(end, shift);
    editor.pointer_up(end, PointerButton::Primary, shift);
    assert_eq!(editor.selection, [right, left]);
}

#[test]
fn text_is_typed_into_a_new_text_shape_as_one_undo_step() {
    let mut editor = Editor::new();
    editor.set_tool(Tool::Text);
    click(&mut editor, (200.0, 200.0));
    type_text(&mut editor, "hello world");
    editor.key_down(Key::Escape, NONE);
    let shape = &editor.current_page().shapes[0];
    assert_eq!(shape.text(), Some("hello world"));
    assert!(shape.local_bounds().width() > 60.0);
    editor.undo();
    assert!(editor.current_page().shapes.is_empty());
}

#[test]
fn moving_the_caret_only_changes_the_selection_until_text_is_typed() {
    let mut editor = Editor::new();
    editor.paste("plans");
    let original = editor.current_page().shapes[0].clone();
    editor.unsaved = false;
    editor.begin_editing(original.id, false);
    editor.key_down(
        Key::Left,
        Modifiers {
            shift: true,
            ..NONE
        },
    );
    assert_eq!(editor.copy().as_deref(), Some("s"));
    assert!(!editor.unsaved);
    assert!(std::sync::Arc::ptr_eq(
        &original,
        &editor.current_page().shapes[0]
    ));

    editor.key_down(Key::Char('t'), NONE);
    assert_eq!(editor.shape(original.id).unwrap().text(), Some("plant"));
    assert!(editor.unsaved);
    editor.end_editing();
    editor.undo();
    assert_eq!(editor.shape(original.id).unwrap().text(), Some("plans"));
}

#[test]
fn an_empty_text_shape_is_removed_and_leaves_no_undo_step() {
    let mut editor = Editor::new();
    editor.set_tool(Tool::Text);
    click(&mut editor, (200.0, 200.0));
    editor.key_down(Key::Escape, NONE);
    assert!(editor.current_page().shapes.is_empty());
    assert!(!editor.history.can_undo());
}

#[test]
fn the_eraser_deletes_what_it_crosses() {
    let mut editor = Editor::new();
    editor.set_tool(Tool::Draw);
    drag(&mut editor, (100.0, 100.0), (300.0, 100.0));
    drag(&mut editor, (100.0, 200.0), (300.0, 200.0));
    assert_eq!(editor.current_page().shapes.len(), 2);
    editor.set_tool(Tool::Eraser);
    drag(&mut editor, (200.0, 50.0), (200.0, 150.0));
    assert_eq!(editor.current_page().shapes.len(), 1);
}

#[test]
fn eraser_samples_keep_first_contact_order_and_include_labels() {
    let mut editor = Editor::new();
    let [right, pen, marker, between] = [
        (Tool::Draw, 80.0),
        (Tool::Draw, 40.0),
        (Tool::Highlight, 40.0),
        (Tool::Draw, 60.0),
    ]
    .map(|(tool, x)| {
        editor.set_tool(tool);
        drag(&mut editor, (x, 100.0), (x + 100.0, 100.0));
        let stroke = std::sync::Arc::make_mut(editor.document.pages[0].shapes.last_mut().unwrap());
        stroke.rotation = std::f64::consts::FRAC_PI_2;
        stroke.id
    });
    editor.set_tool(Tool::Frame);
    drag(&mut editor, (160.0, 170.0), (260.0, 270.0));
    let frame = editor.selection[0];
    editor.set_tool(Tool::Arrow);
    drag(&mut editor, (240.0, 160.0), (320.0, 160.0));
    let arrow = editor.selection[0];
    editor.begin_editing(arrow, false);
    editor.paste("Arrow label");
    editor.end_editing();
    let before = editor.document.clone();

    // The capped sweep samples every 40 units. It touches two coincident strokes
    // at x=40 and both labels above their shapes, but skips the stroke at x=60.
    let start = Point::new(0.0, 150.0);
    let end = Point::new(2560.0, 150.0);
    let hits = [pen, marker, right, frame, arrow];
    editor.set_tool(Tool::Eraser);
    editor.pointer_down(start, PointerButton::Primary, NONE, 1);
    editor.pointer_move(end, NONE);
    assert_eq!(editor.erasing, hits);
    editor.pointer_move(start, NONE);
    assert_eq!(editor.erasing, hits);
    editor.pointer_up(start, PointerButton::Primary, NONE);
    assert_eq!(editor.current_page().shapes.len(), 1);
    assert_eq!(editor.current_page().shapes[0].id, between);
    editor.undo();
    assert_eq!(editor.document, before);
}

#[test]
fn an_active_eraser_sees_stroke_edits_at_the_same_pointer_position() {
    let mut editor = Editor::new();
    editor.set_tool(Tool::Draw);
    let end = Point::new(160.0, 160.0);
    editor.pointer_down(Point::ZERO, PointerButton::Primary, NONE, 1);
    editor.pointer_move(Point::new(160.0, 0.0), NONE);
    editor.pointer_move(end, NONE);
    editor.pointer_up(end, PointerButton::Primary, NONE);
    let id = editor.current_page().shapes[0].id;
    editor.set_tool(Tool::Eraser);
    let at = Point::new(0.0, 20.0);
    editor.pointer_down(at, PointerButton::Primary, NONE, 1);
    assert!(editor.erasing.is_empty());

    // Move the middle control point across the diagonal while keeping both bounds
    // and point count intact.
    let stroke = editor.document.pages[0].get_mut(id).unwrap();
    let ShapeKind::Draw { points, .. } = &mut stroke.kind else {
        unreachable!()
    };
    (points[1].x, points[1].y) = (0.0, 160.0);
    editor.pointer_move(at, NONE);
    assert_eq!(editor.erasing, [id]);
    editor.key_down(Key::Escape, NONE);
    assert!(editor.erasing.is_empty());
    assert!(editor.shape(id).is_some());
}

#[test]
fn eraser_hits_long_closed_strokes_at_segment_boundaries_and_inside_the_fill() {
    let mut editor = Editor::new();
    let points: Vec<_> = (0..=80)
        .map(|i| InkPoint::new(f64::from(i) * 32.0, 0.0))
        .chain((1..=60).map(|i| InkPoint::new(2560.0, f64::from(i) * 32.0)))
        .collect();
    let both = [FillStyle::None, FillStyle::Fill].map(|fill| {
        let id = editor.document.allocate_id();
        editor.document.pages[0]
            .shapes
            .push(std::sync::Arc::new(Shape {
                id,
                x: 0.0,
                y: 0.0,
                rotation: 0.0,
                seed: 0,
                style: Style {
                    fill,
                    ..Style::default()
                },
                kind: ShapeKind::Draw {
                    points: points.clone(),
                    closed: true,
                    complete: true,
                },
            }));
        id
    });
    editor.set_tool(Tool::Eraser);
    // Probe the midpoints of adjacent segments at the first 32-segment boundary,
    // then the diagonal closing edge and its two sides, all within the stroke bounds.
    for (at, expected) in [
        ((1024.0, 0.0), &both[..]),
        ((1056.0, 0.0), &both[..]),
        ((1280.0, 960.0), &both[..]),
        ((1280.0, 950.0), &both[1..]),
        ((1280.0, 970.0), &[]),
    ] {
        editor.pointer_down(at.into(), PointerButton::Primary, NONE, 1);
        assert_eq!(editor.erasing, expected, "probe at {at:?}");
        editor.cancel_interaction();
    }
}

#[test]
fn copy_and_paste_round_trip_through_text() {
    let mut editor = Editor::new();
    editor.set_tool(Tool::Geo(GeoKind::Star));
    drag(&mut editor, (100.0, 100.0), (300.0, 300.0));
    let copied = editor.copy().expect("a selection copies");
    editor.paste(&copied);
    assert_eq!(editor.current_page().shapes.len(), 2);
    editor.paste("plain words");
    assert_eq!(editor.current_page().shapes.len(), 3);
    let json = editor.document.to_json();
    let read = rsdraw_core::document::Document::from_json(&json).expect("the file reads back");
    assert_eq!(read, editor.document);
}

/// Draws one of everything and writes `RSDRAW_PROOF`, for a visual check.
#[test]
fn a_sample_page_renders() {
    let mut editor = Editor::new();
    editor.viewport = kurbo::Size::new(1280.0, 800.0);
    let colors = ColorName::ALL;
    for (index, kind) in GeoKind::ALL.iter().enumerate() {
        let (col, row) = ((index % 7) as f64, (index / 7) as f64);
        editor.set_tool(Tool::Geo(*kind));
        editor.apply_style(StyleChange::Color(colors[index % 12]));
        editor.apply_style(StyleChange::Fill(FillStyle::ALL[index % 5]));
        editor.apply_style(StyleChange::Dash(DashStyle::ALL[index % 4]));
        let at = (60.0 + col * 150.0, 60.0 + row * 130.0);
        drag(&mut editor, at, (at.0 + 120.0, at.1 + 100.0));
    }
    editor.apply_style(StyleChange::Color(ColorName::Black));
    editor.apply_style(StyleChange::Dash(DashStyle::Draw));
    editor.apply_style(StyleChange::Fill(FillStyle::None));
    click(&mut editor, (1200.0, 760.0));

    editor.set_tool(Tool::Draw);
    let wave = |x: f64| Point::new(80.0 + x, 500.0 + (x / 30.0).sin() * 40.0);
    editor.pointer_down(wave(0.0), PointerButton::Primary, NONE, 1);
    for step in 1..120 {
        editor.pointer_move(wave(f64::from(step) * 3.0), NONE);
    }
    editor.pointer_up(wave(360.0), PointerButton::Primary, NONE);

    editor.set_tool(Tool::Highlight);
    drag(&mut editor, (80.0, 600.0), (420.0, 610.0));

    editor.set_tool(Tool::Arrow);
    drag(&mut editor, (500.0, 480.0), (700.0, 560.0));
    editor.set_tool(Tool::Line);
    editor.apply_style(StyleChange::Size(SizeStyle::Xl));
    drag(&mut editor, (500.0, 600.0), (700.0, 640.0));
    editor.apply_style(StyleChange::Size(SizeStyle::M));
    click(&mut editor, (1200.0, 760.0));

    editor.set_tool(Tool::Note);
    click(&mut editor, (880.0, 580.0));
    type_text(&mut editor, "A note with some words");
    editor.key_down(Key::Escape, NONE);

    editor.set_tool(Tool::Text);
    click(&mut editor, (1020.0, 500.0));
    type_text(&mut editor, "Text shape");
    editor.key_down(Key::Escape, NONE);

    editor.set_tool(Tool::Frame);
    drag(&mut editor, (1010.0, 560.0), (1230.0, 700.0));
    editor.nudge(Vec2::ZERO);

    // Rotate the note by its corner zone, and leave two shapes selected.
    editor.select_all();
    assert!(editor.selection.len() >= 27);
    click(&mut editor, (1250.0, 20.0));
    drag(&mut editor, (40.0, 40.0), (340.0, 180.0));
    assert_eq!(editor.selection.len(), 2);

    if let Ok(path) = std::env::var("RSDRAW_PROOF") {
        editor
            .render_image(2.0)
            .save(&path)
            .expect("the proof image is written");
        editor.toggle_dark();
        editor.show_grid = true;
        editor
            .render_image(1.0)
            .save(path.replace(".png", "-dark.png"))
            .expect("the dark proof image is written");
    }
}

fn connected_board() -> Editor {
    let mut editor = Editor::new();
    for x in [100., 400.] {
        editor.set_tool(Tool::Geo(GeoKind::Rectangle));
        drag(&mut editor, (x, 100.), (x + 100., 200.));
    }
    editor.set_tool(Tool::Arrow);
    drag(&mut editor, (150., 150.), (450., 150.));
    editor
}

fn endpoints(editor: &Editor) -> [Point; 2] {
    let arrow = &editor.current_page().shapes[2];
    let ShapeKind::Arrow { start, end, .. } = arrow.kind else {
        panic!("expected arrow")
    };
    [arrow.transform() * start, arrow.transform() * end]
}

#[test]
fn bound_arrows_follow_target_move_resize_history_and_file_roundtrip() {
    let mut editor = connected_board();
    assert_eq!(editor.current_page().bindings.len(), 2);
    assert_eq!(
        endpoints(&editor),
        [Point::new(200., 150.), Point::new(400., 150.)]
    );
    let first = editor.current_page().shapes[0].id;
    editor.selection = vec![first];
    editor.nudge(Vec2::new(50., 0.));
    assert_eq!(endpoints(&editor)[0], Point::new(250., 150.));
    drag(&mut editor, (250., 200.), (290., 200.));
    assert_eq!(endpoints(&editor)[0], Point::new(290., 150.));
    editor.undo();
    assert_eq!(endpoints(&editor)[0], Point::new(250., 150.));
    editor.redo();
    let saved = editor.document.to_json();
    editor.load(rsdraw_core::document::Document::from_json(&saved).unwrap());
    assert_eq!(endpoints(&editor)[0], Point::new(290., 150.));
    editor.selection = vec![first];
    editor.delete_selection();
    assert_eq!(editor.current_page().bindings.len(), 1);
    editor.undo();
    assert_eq!(editor.current_page().bindings.len(), 2);
}

#[test]
fn copied_connections_only_follow_targets_in_the_same_copy() {
    let mut editor = connected_board();
    editor.select_all();
    let clipboard = editor.copy().unwrap();
    editor.paste(&clipboard);
    let ids = editor.selection.clone();
    assert_eq!(editor.current_page().bindings.len(), 4);
    for b in &editor.current_page().bindings[2..] {
        assert!(ids.contains(&b.arrow) && ids.contains(&b.target));
    }
    editor.selection = vec![ids[2]];
    editor.duplicate_selection();
    assert_eq!(editor.current_page().bindings.len(), 4);
}

#[test]
fn dragging_an_endpoint_to_empty_space_detaches_it() {
    let mut editor = connected_board();
    drag(&mut editor, (400., 150.), (350., 230.));
    assert_eq!(editor.current_page().bindings.len(), 1);
    assert_eq!(endpoints(&editor)[1], Point::new(350., 230.));
    let id = editor.current_page().shapes[1].id;
    editor.selection = vec![id];
    editor.nudge(Vec2::new(50., 0.));
    assert_eq!(endpoints(&editor)[1], Point::new(350., 230.));
}

#[test]
fn moving_a_bound_arrow_alone_detaches_it_but_moving_the_diagram_keeps_connections() {
    let mut editor = connected_board();
    let old = endpoints(&editor);
    let delta = Vec2::new(30., 20.);
    editor.select_all();
    editor.nudge(delta);
    assert_eq!(editor.current_page().bindings.len(), 2);
    assert_eq!(endpoints(&editor), [old[0] + delta, old[1] + delta]);
    editor.selection = vec![editor.current_page().shapes[2].id];
    editor.nudge(delta);
    assert!(editor.current_page().bindings.is_empty());
    assert_eq!(
        endpoints(&editor),
        [old[0] + delta + delta, old[1] + delta + delta]
    );
    editor.undo();
    assert_eq!(editor.current_page().bindings.len(), 2);
}

#[test]
fn an_endpoint_can_reattach_to_a_different_target() {
    let mut editor = connected_board();
    editor.set_tool(Tool::Geo(GeoKind::Ellipse));
    drag(&mut editor, (400., 300.), (500., 400.));
    let target = editor.current_page().shapes[3].id;
    editor.selection = vec![editor.current_page().shapes[2].id];
    drag(&mut editor, (400., 150.), (450., 350.));
    let binding = editor
        .current_page()
        .bindings
        .iter()
        .find(|b| b.end)
        .unwrap();
    assert_eq!(binding.target, target);
    assert!((endpoints(&editor)[1].distance(Point::new(450., 350.)) - 50.).abs() < 0.1);
}

#[test]
fn bindings_follow_group_resize_rotation_and_rotated_ellipse_outlines() {
    let mut editor = connected_board();
    editor.select_all();
    let before = editor.document.clone();
    drag(&mut editor, (500., 200.), (700., 300.));
    assert_eq!(
        endpoints(&editor),
        [Point::new(250., 200.), Point::new(550., 200.)]
    );
    editor.undo();
    assert_eq!(editor.document, before);
    drag(&mut editor, (510., 210.), (240., 360.));
    let [a, b] = endpoints(&editor);
    assert!(a.distance(Point::new(300., 50.)) < 1e-8);
    assert!(b.distance(Point::new(300., 250.)) < 1e-8);
    editor.undo();
    assert_eq!(editor.document, before);

    // Rotate just the wide ellipse: the fixed arrow now meets its short axis.
    let mut editor = Editor::new();
    editor.set_tool(Tool::Geo(GeoKind::Ellipse));
    drag(&mut editor, (400., 100.), (600., 200.));
    let target = editor.selection[0];
    editor.set_tool(Tool::Arrow);
    drag(&mut editor, (120., 150.), (500., 150.));
    let tip = |editor: &Editor| {
        let arrow = &editor.current_page().shapes[1];
        let ShapeKind::Arrow { end, .. } = arrow.kind else {
            unreachable!()
        };
        arrow.transform() * end
    };
    assert!(tip(&editor).distance(Point::new(400., 150.)) < 1e-8);
    editor.selection = vec![target];
    let before = editor.document.clone();
    drag(&mut editor, (611., 212.), (438., 261.));
    assert!(tip(&editor).distance(Point::new(450., 150.)) < 1e-8);
    let rotated = editor.document.clone();
    editor.undo();
    assert_eq!(editor.document, before);
    editor.redo();
    assert_eq!(editor.document, rotated);
}
