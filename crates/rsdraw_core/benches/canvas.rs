// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Steady-state timings for interactive editor operations.

use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

use rsdraw_core::Editor;
use rsdraw_core::document::History;
use rsdraw_core::editor::{Key, Modifiers, PointerButton, StyleChange, Tool};
use rsdraw_core::freehand::InkPoint;
use rsdraw_core::geo::GeoKind;
use rsdraw_core::imaging::Painter;
use rsdraw_core::imaging::record::Scene;
use rsdraw_core::kurbo::{Point, Vec2};
use rsdraw_core::shape::{Shape, ShapeKind};
use rsdraw_core::style::{ColorName, FillStyle, Style};

fn report(label: &str, mut samples: [f64; 7]) {
    samples.sort_by(f64::total_cmp);
    println!("{label}: {:.2} µs/op (median)", samples[samples.len() / 2]);
}

fn measure(label: &str, iterations: u32, mut operation: impl FnMut()) {
    operation();
    let mut samples = [0.0; 7];
    for sample in &mut samples {
        let start = Instant::now();
        for _ in 0..iterations {
            operation();
        }
        *sample = start.elapsed().as_secs_f64() * 1e6 / f64::from(iterations);
    }
    report(label, samples);
}

fn add(editor: &mut Editor, x: f64, y: f64, kind: ShapeKind) {
    let id = editor.document.allocate_id();
    editor.document.pages[0].shapes.push(Arc::new(Shape {
        id,
        x,
        y,
        rotation: 0.0,
        style: Style {
            fill: FillStyle::Fill,
            ..Style::default()
        },
        seed: id.0 as u32,
        kind,
    }));
}

fn wave(count: u32) -> Vec<InkPoint> {
    (0..count)
        .map(|j| {
            let x = f64::from(j);
            InkPoint::new(x, (x / 10.0).sin() * 5.0)
        })
        .collect()
}

fn edit_commands(count: u32, select_all: bool) {
    let mut board = Editor::new();
    for i in 0..count {
        add(
            &mut board,
            f64::from(i % 128) * 100.0,
            f64::from(i / 128) * 70.0,
            ShapeKind::Geo {
                geo: GeoKind::Rectangle,
                w: 90.0,
                h: 60.0,
                text: format!("Box {i}"),
            },
        );
    }
    let last = board.current_page().shapes.last().unwrap().clone();
    if select_all {
        board.select_all();
    } else {
        board.selection.push(last.id);
    }
    let selected = board.selection.len();
    let original = board.document.clone();
    let mut samples = [[0.0; 7]; 4];
    // Warm up once. Restore the same document and empty history outside each timed cycle.
    for run in 0..=7 {
        board.document = original.clone();
        board.history = History::default();
        let start = Instant::now();
        board.nudge(Vec2::new(1.0, 0.0));
        let nudged = Instant::now();
        board.apply_style(StyleChange::Color(ColorName::Blue));
        let recolored = Instant::now();
        board.undo();
        let undone = Instant::now();
        assert_eq!(
            board.current_page().shapes.last().unwrap().style.color,
            last.style.color
        );
        let start_redo = Instant::now();
        board.redo();
        let redone = Instant::now();
        let edited = board.current_page().shapes.last().unwrap();
        assert_eq!(edited.x, last.x + 1.0);
        assert_eq!(edited.style.color, ColorName::Blue);
        assert_eq!(board.selection.len(), selected);
        if run > 0 {
            let times = [
                nudged - start,
                recolored - nudged,
                undone - recolored,
                redone - start_redo,
            ];
            for (row, time) in samples.iter_mut().zip(times) {
                row[run - 1] = time.as_secs_f64() * 1e6;
            }
        }
    }
    for (action, times) in ["Nudge", "Recolor", "Undo recolor", "Redo recolor"]
        .into_iter()
        .zip(samples)
    {
        report(
            &format!("{action} ({selected} selected of {count} rectangles)"),
            times,
        );
    }
}

fn recolor_above_ink() {
    let mut board = Editor::new();
    let points = wave(1024);
    for i in 0..1024 {
        add(
            &mut board,
            0.0,
            f64::from(i) * 15.0,
            ShapeKind::Draw {
                points: points.clone(),
                closed: false,
                complete: true,
            },
        );
    }
    add(
        &mut board,
        0.0,
        0.0,
        ShapeKind::Geo {
            geo: GeoKind::Rectangle,
            w: 90.0,
            h: 60.0,
            text: String::new(),
        },
    );
    let id = board.current_page().shapes.last().unwrap().id;
    board.selection.push(id);
    let mut color = ColorName::Blue;
    measure(
        "Recolor a rectangle above 1,024 unchanged 1,024-point strokes",
        32,
        || {
            board.apply_style(StyleChange::Color(color));
            color = if color == ColorName::Blue {
                ColorName::Red
            } else {
                ColorName::Blue
            };
        },
    );
    assert_eq!(
        board.current_page().shapes.last().unwrap().style.color,
        ColorName::Blue
    );
}

fn erase_ink() {
    let mut samples = [[0.0; 7]; 7];
    let points = wave(1024);
    let mods = Modifiers::default();
    let start = Point::new(63.0, 22.0);
    let near_miss = Point::new(95.0, 22.0);
    let one_hit = Point::new(95.0, 54.0);
    let dense_start = Point::new(63.0, 62.0);
    let dense_miss = Point::new(95.0, 62.0);
    let many_hits = Point::new(95.0, 94.0);
    for run in &mut samples {
        let mut board = Editor::new();
        for i in 0..400 {
            let y = match i {
                0 => 32.0,
                1..=32 => 72.0 + f64::from(i % 7) * 0.25,
                _ => 120.0 + f64::from(i - 33) * 18.0,
            };
            add(
                &mut board,
                0.0,
                y,
                ShapeKind::Draw {
                    points: points.clone(),
                    closed: false,
                    complete: true,
                },
            );
        }
        let expected: Vec<_> = board.current_page().shapes[..33]
            .iter()
            .map(|s| s.id)
            .collect();
        board.set_tool(Tool::Eraser);
        let now = Instant::now();
        board.pointer_down(start, PointerButton::Primary, mods, 1);
        run[0] = now.elapsed().as_secs_f64() * 1e6;
        assert!(board.erasing.is_empty());
        // The approach to the dense group first reaches its bounds. The following
        // horizontal sweep stays inside all 32 bounds but misses the centerlines.
        for (row, (end, hits)) in [
            (near_miss, 0),
            (one_hit, 1),
            (dense_start, 1),
            (dense_miss, 1),
            (many_hits, 33),
        ]
        .into_iter()
        .enumerate()
        {
            let now = Instant::now();
            board.pointer_move(end, mods);
            run[row + 1] = now.elapsed().as_secs_f64() * 1e6;
            let mut marked = board.erasing.clone();
            marked.sort_unstable();
            assert_eq!(marked, expected[..hits]);
        }
        // The viewport has already painted the marked strokes and their neighbors
        // when the button comes up. Time release through the next scene recording.
        let mut scene = Scene::new();
        board.paint(&mut Painter::new(&mut scene));
        scene.clear();
        let now = Instant::now();
        board.pointer_up(many_hits, PointerButton::Primary, mods);
        board.paint(&mut Painter::new(&mut scene));
        run[6] = now.elapsed().as_secs_f64() * 1e6;
        black_box(&scene);
        assert_eq!(board.current_page().shapes.len(), 400 - expected.len());
        assert!(expected.iter().all(|&id| board.shape(id).is_none()));
    }
    for (index, label) in [
        "First eraser press near ink on a fresh 400-stroke page",
        "Move eraser 32 px past nearby ink (warm miss)",
        "Move eraser 32 px across one new stroke",
        "Approach 32 previously untouched overlapping stroke bounds",
        "Move eraser 32 px inside 32 overlapping ink bounds (warm miss)",
        "Move eraser 32 px across 32 new strokes",
        "Release eraser after 33 hits and record the remaining visible ink",
    ]
    .into_iter()
    .enumerate()
    {
        report(label, samples.map(|run| run[index]));
    }
}

fn main() {
    let mut board = Editor::new();
    for i in 0..4096 {
        add(
            &mut board,
            f64::from(i % 64) * 32.0,
            f64::from(i / 64) * 32.0,
            ShapeKind::Geo {
                geo: GeoKind::Rectangle,
                w: 24.0,
                h: 24.0,
                text: String::new(),
            },
        );
    }
    let front = board.current_page().shapes.last().unwrap().page_center();
    assert_eq!(
        board.shape_at(front).unwrap().0,
        board.current_page().shapes.last().unwrap().id
    );
    measure("Hit the front rectangle on a 4,096-shape page", 500, || {
        black_box(board.shape_at(black_box(front)));
    });
    measure("Miss all 4,096 rectangles", 32, || {
        black_box(board.shape_at(black_box(Point::new(-10.0, -10.0))));
    });
    board.selection = board
        .current_page()
        .shapes
        .iter()
        .step_by(2)
        .map(|s| s.id)
        .collect();
    measure("Summarize styles for 2,048 selected rectangles", 32, || {
        black_box(board.style_summary());
    });
    board.select_none();
    let mods = Modifiers::default();
    board.pointer_down(Point::new(-10.0, -10.0), PointerButton::Primary, mods, 1);
    let corner = Point::new(2050.0, 2050.0);
    measure("Brush-select all 4,096 rectangles", 16, || {
        board.pointer_move(black_box(corner), mods);
        black_box(&board.selection);
    });
    assert_eq!(board.selection.len(), 4096);

    let mut ink = Editor::new();
    for i in 0..200 {
        add(
            &mut ink,
            f64::from(i % 4) * 275.0,
            8.0 + f64::from(i / 4) * 15.0,
            ShapeKind::Draw {
                points: wave(256),
                closed: false,
                complete: true,
            },
        );
    }
    let mut scene = Scene::new();
    measure(
        "Record 200 visible, unchanged 256-point strokes",
        16,
        || {
            scene.clear();
            ink.paint(&mut Painter::new(&mut scene));
            black_box(&scene);
        },
    );

    let mut text = Editor::new();
    text.paste(&"A line of editable text.\n".repeat(160));
    text.begin_editing(text.selection[0], false);
    assert!(text.editing.is_some());
    measure(
        "Move caret left and right in a 160-line label",
        1000,
        || {
            black_box(text.key_down(Key::Left, mods));
            black_box(text.key_down(Key::Right, mods));
        },
    );
    edit_commands(4096, true);
    edit_commands(16384, true);
    edit_commands(16384, false);
    recolor_above_ink();
    erase_ink();
}
