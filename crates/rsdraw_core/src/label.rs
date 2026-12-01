// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the text of a shape goes: its font, its wrap width and its position.

use kurbo::{Point, Size};

use crate::shape::{ArrowBody, NOTE_SIZE, Shape, ShapeKind};
use crate::style::Align;
use crate::text::{Face, LINE_HEIGHT, TextEngine, TextSpec};

/// The padding between a shape edge and its label.
pub const LABEL_PADDING: f64 = 16.0;
/// The distance from the top of a frame up to the top of its heading.
pub const FRAME_HEADING_HEIGHT: f64 = 24.0;

/// The placement of the text of one shape, in the local space of the shape.
#[derive(Clone, Copy, Debug)]
pub struct LabelBox {
    /// The font, size, wrap width and alignment.
    pub spec: TextSpec,
    /// The top left corner of the text block.
    pub origin: Point,
    /// The size of the text block.
    pub size: Size,
}

/// The placement of the text of `shape`, or `None` for a kind without text.
pub fn label_box(shape: &Shape, engine: &mut TextEngine) -> Option<LabelBox> {
    let style = &shape.style;
    let face = Face::Shape(style.font);
    match &shape.kind {
        ShapeKind::Text {
            text,
            w,
            scale,
            auto_size,
            ..
        } => {
            let spec = TextSpec {
                face,
                size: style.size.font_size() * scale,
                max_width: (!auto_size).then_some(*w),
                align: style.align,
            };
            let size = engine.measure(text, &spec);
            Some(LabelBox {
                spec,
                origin: Point::ZERO,
                size,
            })
        }
        ShapeKind::Geo { text, w, h, .. } => {
            let max_width = (w - LABEL_PADDING * 2.0).max(8.0);
            let spec = TextSpec {
                face,
                size: style.size.label_font_size(),
                max_width: Some(max_width),
                align: style.align,
            };
            let size = engine.measure(text, &spec);
            Some(LabelBox {
                spec,
                origin: Point::new((w - max_width) / 2.0, (h - size.height) / 2.0),
                size: Size::new(max_width, size.height),
            })
        }
        ShapeKind::Note { text } => {
            let max_width = NOTE_SIZE - LABEL_PADDING * 2.0;
            // Shrink the text until it fits the note.
            let mut font_size = style.size.label_font_size();
            let (spec, size) = loop {
                let spec = TextSpec {
                    face,
                    size: font_size,
                    max_width: Some(max_width),
                    align: style.align,
                };
                let size = engine.measure(text, &spec);
                if size.height <= max_width || font_size <= 8.0 {
                    break (spec, size);
                }
                font_size -= 1.0;
            };
            Some(LabelBox {
                spec,
                origin: Point::new(LABEL_PADDING, (NOTE_SIZE - size.height) / 2.0),
                size: Size::new(max_width, size.height),
            })
        }
        ShapeKind::Arrow {
            start,
            end,
            bend,
            text,
            ..
        } => {
            let spec = TextSpec {
                face,
                size: style.size.arrow_label_font_size(),
                max_width: None,
                align: Align::Middle,
            };
            let size = engine.measure(text, &spec);
            let middle = ArrowBody::new(*start, *end, *bend).point_at(0.5);
            Some(LabelBox {
                spec,
                origin: middle - size.to_vec2() / 2.0,
                size,
            })
        }
        ShapeKind::Frame { name, .. } => {
            let spec = TextSpec {
                face: Face::Ui,
                size: 13.0,
                max_width: None,
                align: Align::Start,
            };
            let size = engine.measure(name, &spec);
            Some(LabelBox {
                spec,
                origin: Point::new(2.0, -FRAME_HEADING_HEIGHT + 3.0),
                size,
            })
        }
        _ => None,
    }
}

/// Set the stored size of a text shape from its content.
pub fn refresh_text_size(shape: &mut Shape, engine: &mut TextEngine) {
    if !matches!(shape.kind, ShapeKind::Text { .. }) {
        return;
    }
    let Some(label) = label_box(shape, engine) else {
        return;
    };
    let line = label.spec.size * LINE_HEIGHT;
    if let ShapeKind::Text {
        w, h, auto_size, ..
    } = &mut shape.kind
    {
        if *auto_size {
            *w = label.size.width.max(label.spec.size * 0.5);
        }
        *h = label.size.height.max(line);
    }
}
