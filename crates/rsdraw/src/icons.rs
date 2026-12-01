// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The interface icons, drawn as paths on a 20 by 20 grid.

use rsdraw_core::geo::{self, GeoKind};
use rsdraw_core::imaging::{PaintSink, Painter};
use rsdraw_core::kurbo::{
    Affine, BezPath, Cap, Circle, Join, Line, Point, Rect, Shape as _, Stroke, Vec2,
};
use rsdraw_core::peniko::Color;
use rsdraw_core::style::{Align, ArrowHead, DashStyle, FillStyle};

/// One icon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Icon {
    Select,
    Hand,
    Draw,
    Eraser,
    Arrow,
    Text,
    Note,
    Menu,
    Undo,
    Redo,
    Trash,
    Duplicate,
    Plus,
    Minus,
    ChevronUp,
    Line,
    Highlight,
    Laser,
    Frame,
    Geo(GeoKind),
    Fill(FillStyle),
    Dash(DashStyle),
    Align(Align),
    /// An arrowhead; true for the head at the tail of the arrow.
    Head(ArrowHead, bool),
}

fn svg(icon: Icon) -> &'static str {
    match icon {
        Icon::Select => "M5 3 L5 16 L8.5 12.8 L11 18 L13 17 L10.6 12 L15 12 Z",
        Icon::Hand => {
            "M7 10 V4.5 a1.2 1.2 0 0 1 2.4 0 V9 M9.4 9 V3.5 a1.2 1.2 0 0 1 2.4 0 V9 \
             M11.8 9 V4.5 a1.2 1.2 0 0 1 2.4 0 V10 M14.2 10 V6.5 a1.2 1.2 0 0 1 2.4 0 V12 \
             c0 4 -2 6 -5.5 6 c-3 0 -4.2 -1.4 -5.6 -4 L3.6 10.8 a1.2 1.2 0 0 1 2.1 -1.1 L7 11.5"
        }
        Icon::Draw => {
            "M4 16 L4.8 12.6 L13.2 4.2 a1.7 1.7 0 0 1 2.4 0 l0.2 0.2 a1.7 1.7 0 0 1 0 2.4 \
             L7.4 15.2 Z M11.8 5.6 L14.4 8.2"
        }
        Icon::Eraser => {
            "M8 16 L4 12 a1.4 1.4 0 0 1 0 -2 L10.5 3.5 a1.4 1.4 0 0 1 2 0 L16.5 7.5 \
             a1.4 1.4 0 0 1 0 2 L10 16 Z M7 7 L13 13 M8 16 H17"
        }
        Icon::Arrow => "M5 15 L15 5 M8 5 H15 V12",
        Icon::Text => "M5 6 V4.5 H15 V6 M10 4.5 V15.5 M8 15.5 H12",
        Icon::Note => "M4 4 H16 V11 L11 16 H4 Z M16 11 H11 V16",
        Icon::Menu => "M4 6 H16 M4 10 H16 M4 14 H16",
        Icon::Undo => "M7 5 L3.5 8.5 L7 12 M3.5 8.5 H12 a4 4 0 0 1 0 8 H9",
        Icon::Redo => "M13 5 L16.5 8.5 L13 12 M16.5 8.5 H8 a4 4 0 0 0 0 8 H11",
        Icon::Trash => {
            "M4 6 H16 M8 6 V4 H12 V6 M5.5 6 L6.3 16 H13.7 L14.5 6 M8.5 9 V13 M11.5 9 V13"
        }
        Icon::Duplicate => "M7 7 H16 V16 H7 Z M4 13 V4 H13",
        Icon::Plus => "M10 5 V15 M5 10 H15",
        Icon::Minus => "M5 10 H15",
        Icon::ChevronUp => "M6 12 L10 8 L14 12",
        Icon::Line => "M4 15 L16 5",
        Icon::Highlight => "M5 14 L12.5 4.5 L16 7.2 L8.5 16.5 Z M5 14 L4 17 L8.5 16.5",
        Icon::Laser => {
            "M4 16 L10.5 9.5 M13 2.5 V5 M17.5 7 H15 M16.5 3.5 L14.8 5.2 M17 11 L15 9.5 M9 3 L10.5 5"
        }
        Icon::Frame => "M6 3 V17 M14 3 V17 M3 6 H17 M3 14 H17",
        Icon::Align(Align::Start) => "M4 5 H16 M4 10 H11 M4 15 H14",
        Icon::Align(Align::Middle) => "M4 5 H16 M6.5 10 H13.5 M5 15 H15",
        Icon::Align(Align::End) => "M4 5 H16 M9 10 H16 M6 15 H16",
        _ => "",
    }
}

/// Paint `icon` centered in `rect`.
pub(crate) fn paint<S: PaintSink + ?Sized>(
    painter: &mut Painter<'_, S>,
    icon: Icon,
    rect: Rect,
    color: Color,
    background: Color,
) {
    let place = Affine::translate(rect.center().to_vec2() - Vec2::new(10.0, 10.0));
    let stroke = Stroke::new(1.6)
        .with_caps(Cap::Round)
        .with_join(Join::Round);
    match icon {
        Icon::Geo(kind) => {
            let (w, h) = match kind {
                GeoKind::Oval | GeoKind::Cloud => (16.0, 11.0),
                _ => (15.0, 15.0),
            };
            let inset = Affine::translate(((20.0 - w) / 2.0, (20.0 - h) / 2.0));
            let path = geo::outline(kind, w, h).path();
            painter
                .stroke(&path, &stroke, color)
                .transform(place * inset)
                .draw();
            for [a, b] in geo::inner_lines(kind, w, h) {
                painter
                    .stroke(Line::new(a, b).to_path(0.1), &stroke, color)
                    .transform(place * inset)
                    .draw();
            }
        }
        Icon::Fill(fill) => {
            let square = Rect::new(4.0, 4.0, 16.0, 16.0).to_rounded_rect(2.5);
            match fill {
                FillStyle::None | FillStyle::Solid => {}
                FillStyle::Semi => {
                    painter
                        .fill(square, color.multiply_alpha(0.25))
                        .transform(place)
                        .draw();
                }
                FillStyle::Fill => painter.fill(square, color).transform(place).draw(),
                FillStyle::Pattern => {
                    let mut hatch = BezPath::new();
                    for offset in [-6.0, -2.0, 2.0, 6.0] {
                        hatch.move_to((4.0 + offset, 16.0));
                        hatch.line_to((16.0 + offset, 4.0));
                    }
                    painter.with_fill_clip_transformed(square, place, |p| {
                        p.stroke(&hatch, &Stroke::new(1.2), color)
                            .transform(place)
                            .draw();
                    });
                }
            }
            if fill == FillStyle::Solid {
                painter.fill(square, background).transform(place).draw();
            }
            let outline = if fill == FillStyle::None {
                stroke.clone().with_dashes(0.0, [2.0, 2.6])
            } else {
                stroke.clone()
            };
            painter
                .stroke(square, &outline, color)
                .transform(place)
                .draw();
        }
        Icon::Dash(dash) => {
            let mut path = BezPath::new();
            if dash == DashStyle::Draw {
                path.move_to((3.5, 12.0));
                path.curve_to((6.0, 4.0), (9.0, 5.0), (10.0, 10.0));
                path.curve_to((11.0, 15.0), (14.0, 15.5), (16.5, 8.0));
            } else {
                path.move_to((3.5, 10.0));
                path.line_to((16.5, 10.0));
            }
            let styled = match dash {
                DashStyle::Dashed => stroke.clone().with_dashes(0.0, [3.2, 3.3]),
                DashStyle::Dotted => stroke.clone().with_dashes(0.0, [0.01, 3.25]),
                _ => stroke.clone(),
            };
            painter
                .stroke(&path, &styled, color)
                .transform(place)
                .draw();
        }
        Icon::Head(head, at_start) => {
            // The arrow points right; the head at the tail is the mirror image.
            let place = if at_start {
                place * Affine::translate((20.0, 0.0)) * Affine::scale_non_uniform(-1.0, 1.0)
            } else {
                place
            };
            let tip = Point::new(16.0, 10.0);
            let mut path = BezPath::new();
            path.move_to((3.5, 10.0));
            path.line_to(tip);
            painter
                .stroke(&path, &stroke, color)
                .transform(place)
                .draw();
            let mut mark = BezPath::new();
            match head {
                ArrowHead::None => {}
                ArrowHead::Arrow => {
                    mark.move_to((11.5, 5.5));
                    mark.line_to(tip);
                    mark.line_to((11.5, 14.5));
                    painter
                        .stroke(&mark, &stroke, color)
                        .transform(place)
                        .draw();
                }
                ArrowHead::Triangle => {
                    mark.move_to((11.0, 5.5));
                    mark.line_to((17.0, 10.0));
                    mark.line_to((11.0, 14.5));
                    mark.close_path();
                    painter.fill(&mark, color).transform(place).draw();
                }
                ArrowHead::Diamond => {
                    mark.move_to((8.5, 10.0));
                    mark.line_to((12.75, 6.0));
                    mark.line_to((17.0, 10.0));
                    mark.line_to((12.75, 14.0));
                    mark.close_path();
                    painter.fill(&mark, background).transform(place).draw();
                    painter
                        .stroke(&mark, &stroke, color)
                        .transform(place)
                        .draw();
                }
                ArrowHead::Dot => {
                    let dot = Circle::new((13.5, 10.0), 3.4).to_path(0.05);
                    painter.fill(&dot, color).transform(place).draw();
                }
                ArrowHead::Bar => {
                    mark.move_to((16.0, 5.0));
                    mark.line_to((16.0, 15.0));
                    painter
                        .stroke(&mark, &stroke, color)
                        .transform(place)
                        .draw();
                }
            }
        }
        _ => {
            let path = BezPath::from_svg(svg(icon)).expect("every built-in icon path parses");
            painter
                .stroke(&path, &stroke, color)
                .transform(place)
                .draw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_path_icon_parses() {
        for icon in [
            Icon::Select,
            Icon::Hand,
            Icon::Draw,
            Icon::Eraser,
            Icon::Arrow,
            Icon::Text,
            Icon::Note,
            Icon::Menu,
            Icon::Undo,
            Icon::Redo,
            Icon::Trash,
            Icon::Duplicate,
            Icon::Plus,
            Icon::Minus,
            Icon::ChevronUp,
            Icon::Line,
            Icon::Highlight,
            Icon::Laser,
            Icon::Frame,
            Icon::Align(Align::Start),
            Icon::Align(Align::Middle),
            Icon::Align(Align::End),
        ] {
            let path = BezPath::from_svg(svg(icon)).expect("the icon path parses");
            assert!(
                Rect::new(0.0, 0.0, 20.0, 20.0).contains_rect(path.bounding_box()),
                "{icon:?}"
            );
        }
    }
}
