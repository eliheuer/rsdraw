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
        Icon::Select => "M3.5 2 L17 10.5 L10.8 11.7 L8 17.7 Z",
        Icon::Hand => {
            "M6.5 10 V5.8 Q6.5 4.4 7.8 4.4 Q9 4.4 9 5.8 V9 V3.8 Q9 2.4 10.3 2.4 \
             Q11.6 2.4 11.6 3.8 V9 V5 Q11.6 3.6 12.9 3.6 Q14.2 3.6 14.2 5 V10 \
             V7.3 Q14.2 6 15.4 6 Q16.7 6 16.7 7.3 V11.9 Q16.7 17.6 11.5 17.6 \
             Q8.8 17.6 7 15.6 L3.5 11.4 Q2.5 9.8 4 9.2 Q4.7 9 5.4 9.7 L6.5 10.8 Z"
        }
        Icon::Draw => {
            "M3 17 L4.4 11.9 L13.4 2.9 Q14.2 2.1 15 2.9 L17.1 5 Q17.9 5.8 17.1 6.6 L8.1 15.6 Z M11.8 4.5 L15.5 8.2"
        }
        Icon::Eraser => {
            "M8 16.5 L3.4 11.9 Q2.8 11.3 3.4 10.6 L11 3 Q11.7 2.3 12.4 3 L17 7.6 Q17.7 8.3 17 9 L9.5 16.5 Z M6.7 7.3 L12.6 13.2 M8 16.5 H17"
        }
        Icon::Arrow => "M3.5 16 L16 3.5 M8 3.5 H16 V11.5",
        Icon::Text => "M3.5 6.5 V3.5 H16.5 V6.5 M10 4 V16.5 M7 16.5 H13",
        Icon::Note => {
            "M4.5 3 H16 Q17 3 17 4 V11 L11 17 H4.5 Q3 17 3 15.5 V4.5 Q3 3 4.5 3 Z M11 17 V12 Q11 11 12 11 H17"
        }
        Icon::Menu => "M3.5 5 H16.5 M3.5 10 H16.5 M3.5 15 H16.5",
        Icon::Undo => "M7.5 3.5 L3 8 L7.5 12.5 M3.5 8 H11 Q17 8 17 14 V16",
        Icon::Redo => "M12.5 3.5 L17 8 L12.5 12.5 M16.5 8 H9 Q3 8 3 14 V16",
        Icon::Trash => {
            "M4 6 H16 M8 6 V4 H12 V6 M5.5 6 L6.3 16 H13.7 L14.5 6 M8.5 9 V13 M11.5 9 V13"
        }
        Icon::Duplicate => "M7 7 H16 V16 H7 Z M4 13 V4 H13",
        Icon::Plus => "M10 5 V15 M5 10 H15",
        Icon::Minus => "M5 10 H15",
        Icon::ChevronUp => "M6 12 L10 8 L14 12",
        Icon::Line => "M4 15 L16 5",
        Icon::Highlight => {
            "M6 10.5 L12.5 3 L17 7 L10.5 14.5 Z M6 10.5 L5.4 13.4 L8 15.8 L10.5 14.5 M5.4 13.4 L3 16.4 H7.5 L8 15.8"
        }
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
    scale: f64,
) {
    let place = Affine::translate(rect.center().to_vec2())
        * Affine::scale(scale)
        * Affine::translate(Vec2::new(-10.0, -10.0));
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
            // A ring in the stroke style. The hand-drawn style is a heavier ring.
            let ring = Circle::new((10.0, 10.0), 6.0).to_path(0.05);
            let styled = match dash {
                DashStyle::Draw => Stroke::new(3.2),
                DashStyle::Dashed => stroke.clone().with_dashes(0.0, [2.9, 3.38]),
                DashStyle::Dotted => stroke.clone().with_dashes(0.0, [0.01, 3.15]),
                DashStyle::Solid => stroke.clone(),
            };
            painter
                .stroke(&ring, &styled, color)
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
            if icon == Icon::Select {
                painter.fill(&path, color).transform(place).draw();
            } else {
                painter
                    .stroke(&path, &stroke, color)
                    .transform(place)
                    .draw();
            }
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
