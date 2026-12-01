// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Painting shapes.

use imaging::{BlurredRoundedRect, Composite, GroupRef, PaintSink, Painter};
use kurbo::{Affine, BezPath, Cap, Circle, Join, Line, Point, Rect, Shape as _, Stroke, Vec2};
use peniko::Color;

use crate::freehand::{StrokeOptions, stroke_path};
use crate::geo::{self, Outline};
use crate::label::label_box;
use crate::shape::{ArrowBody, HitPolyline, NOTE_SIZE, Shape, ShapeKind};
use crate::style::{ArrowHead, DashStyle, FillStyle, Theme, with_opacity};
use crate::text::TextEngine;

/// What changes between one paint of a shape and another.
#[derive(Clone, Copy, Debug)]
pub struct PaintOptions {
    /// The transform from page space to the target.
    pub view: Affine,
    /// An extra opacity, for a shape that the eraser has marked.
    pub opacity: f64,
    /// Leave out the text, because the text editor paints it.
    pub skip_text: bool,
}

/// Local-space ink geometry, built as painting and hit testing need it.
#[derive(Default)]
pub(crate) struct InkPaths {
    centerline: Option<BezPath>,
    pressure_outline: Option<BezPath>,
    hit_polyline: Option<Box<HitPolyline>>,
}

impl InkPaths {
    fn centerline(&mut self, shape: &Shape) -> &BezPath {
        self.centerline.get_or_insert_with(|| shape.outline_path())
    }

    pub(crate) fn hits_ink(&mut self, shape: &Shape, point: Point, reach: f64) -> bool {
        let path = self.centerline.get_or_insert_with(|| shape.outline_path());
        let polyline = self
            .hit_polyline
            .get_or_insert_with(|| Box::new(HitPolyline::new(path)));
        polyline.touches(point, reach) || (shape.is_filled() && path.contains(point))
    }
}

/// A value from -1 to 1 that depends only on `seed` and `index`.
fn jitter(seed: u32, index: u32) -> f64 {
    let mut x = seed
        .wrapping_mul(0x9E37_79B9)
        .wrapping_add(index.wrapping_mul(0x85EB_CA6B))
        .wrapping_add(0x1234_5678);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    f64::from(x) / f64::from(u32::MAX) * 2.0 - 1.0
}

/// A polygon redrawn the way a hand draws it: corners slightly off and rounded.
fn hand_drawn_polygon(points: &[Point], seed: u32, stroke_width: f64) -> BezPath {
    let count = points.len();
    let mut path = BezPath::new();
    if count < 3 {
        return path;
    }
    let wobble = stroke_width * 0.45;
    let moved: Vec<Point> = points
        .iter()
        .enumerate()
        .map(|(index, p)| {
            let index = index as u32;
            *p + Vec2::new(jitter(seed, index * 2), jitter(seed, index * 2 + 1)) * wobble
        })
        .collect();
    for index in 0..count {
        let prev = moved[(index + count - 1) % count];
        let corner = moved[index];
        let next = moved[(index + 1) % count];
        let radius = (stroke_width * 1.6)
            .min(prev.distance(corner) / 3.0)
            .min(next.distance(corner) / 3.0);
        let enter = corner + (prev - corner).normalize() * radius;
        let leave = corner + (next - corner).normalize() * radius;
        if index == 0 {
            path.move_to(enter);
        } else {
            path.line_to(enter);
        }
        path.quad_to(corner, leave);
    }
    path.close_path();
    path
}

fn stroke_for(dash: DashStyle, width: f64) -> Stroke {
    let stroke = Stroke::new(width)
        .with_caps(Cap::Round)
        .with_join(Join::Round);
    match dash {
        DashStyle::Draw | DashStyle::Solid => stroke,
        DashStyle::Dashed => stroke.with_dashes(0.0, [width * 2.0, width * 2.0]),
        DashStyle::Dotted => stroke.with_dashes(0.0, [width * 0.01, width * 2.0]),
    }
}

fn paint_fill<S: PaintSink + ?Sized>(
    painter: &mut Painter<'_, S>,
    path: &BezPath,
    shape: &Shape,
    theme: &Theme,
    transform: Affine,
) {
    let colors = theme.color(shape.style.color);
    match shape.style.fill {
        FillStyle::None => {}
        FillStyle::Semi => painter.fill(path, colors.semi).transform(transform).draw(),
        FillStyle::Solid => painter.fill(path, theme.solid).transform(transform).draw(),
        FillStyle::Fill => painter.fill(path, colors.solid).transform(transform).draw(),
        FillStyle::Pattern => {
            painter.fill(path, colors.semi).transform(transform).draw();
            let bounds = path.bounding_box();
            let step = 8.0;
            let mut hatch = BezPath::new();
            let mut offset = -bounds.height();
            while offset < bounds.width() {
                hatch.move_to((bounds.x0 + offset, bounds.y1));
                hatch.line_to((bounds.x0 + offset + bounds.height(), bounds.y0));
                offset += step;
            }
            let stroke = Stroke::new(1.5);
            let pattern = colors.pattern;
            painter.with_fill_clip_transformed(path, transform, |p| {
                p.stroke(&hatch, &stroke, pattern)
                    .transform(transform)
                    .draw();
            });
        }
    }
}

fn paint_text<S: PaintSink + ?Sized>(
    painter: &mut Painter<'_, S>,
    shape: &Shape,
    engine: &mut TextEngine,
    transform: Affine,
    color: Color,
) {
    let Some(text) = shape.text().filter(|t| !t.is_empty()) else {
        return;
    };
    let Some(label) = label_box(shape, engine) else {
        return;
    };
    engine.draw(
        painter,
        text,
        &label.spec,
        transform * Affine::translate(label.origin.to_vec2()),
        color,
    );
}

fn paint_arrowhead<S: PaintSink + ?Sized>(
    painter: &mut Painter<'_, S>,
    head: ArrowHead,
    tip: Point,
    // The unit direction in which the head points.
    direction: Vec2,
    width: f64,
    body_length: f64,
    color: Color,
    background: Color,
    transform: Affine,
) {
    let length = (width * 4.5).max(10.0).min(body_length / 2.5).max(width);
    let normal = Vec2::new(-direction.y, direction.x);
    let stroke = Stroke::new(width)
        .with_caps(Cap::Round)
        .with_join(Join::Round);
    let back = tip - direction * length;
    match head {
        ArrowHead::None => {}
        ArrowHead::Arrow => {
            let mut path = BezPath::new();
            path.move_to(back + normal * length * 0.55);
            path.line_to(tip);
            path.line_to(back - normal * length * 0.55);
            painter
                .stroke(&path, &stroke, color)
                .transform(transform)
                .draw();
        }
        ArrowHead::Triangle => {
            let mut path = BezPath::new();
            path.move_to(tip);
            path.line_to(back + normal * length * 0.55);
            path.line_to(back - normal * length * 0.55);
            path.close_path();
            painter.fill(&path, color).transform(transform).draw();
            painter
                .stroke(&path, &stroke, color)
                .transform(transform)
                .draw();
        }
        ArrowHead::Diamond => {
            let middle = tip - direction * length * 0.6;
            let mut path = BezPath::new();
            path.move_to(tip);
            path.line_to(middle + normal * length * 0.45);
            path.line_to(tip - direction * length * 1.2);
            path.line_to(middle - normal * length * 0.45);
            path.close_path();
            painter.fill(&path, background).transform(transform).draw();
            painter
                .stroke(&path, &stroke, color)
                .transform(transform)
                .draw();
        }
        ArrowHead::Dot => {
            let circle = Circle::new(tip - direction * length * 0.45, length * 0.45).to_path(0.05);
            painter.fill(&circle, color).transform(transform).draw();
        }
        ArrowHead::Bar => {
            let line = Line::new(tip + normal * length * 0.6, tip - normal * length * 0.6);
            painter
                .stroke(line.to_path(0.1), &stroke, color)
                .transform(transform)
                .draw();
        }
    }
}

/// The freehand settings of a draw shape with stroke width `width`.
pub fn freehand_options(width: f64, complete: bool) -> StrokeOptions {
    StrokeOptions {
        size: width,
        thinning: 0.5,
        smoothing: 0.62,
        streamline: 0.62,
        simulate_pressure: true,
        complete,
    }
}

fn paint_body<S: PaintSink + ?Sized>(
    painter: &mut Painter<'_, S>,
    shape: &Shape,
    theme: &Theme,
    engine: &mut TextEngine,
    options: &PaintOptions,
    ink: &mut InkPaths,
) {
    let transform = options.view * shape.transform();
    let style = &shape.style;
    let colors = *theme.color(style.color);
    let width = style.size.stroke_width();
    match &shape.kind {
        ShapeKind::Geo { geo, w, h, .. } => {
            let outline = geo::outline(*geo, *w, *h);
            let path = outline.path();
            paint_fill(painter, &path, shape, theme, transform);
            let stroke_path = match (&outline, style.dash) {
                (Outline::Polygon(points), DashStyle::Draw) => {
                    hand_drawn_polygon(points, shape.seed, width)
                }
                _ => path,
            };
            let stroke = stroke_for(style.dash, width);
            painter
                .stroke(&stroke_path, &stroke, colors.solid)
                .transform(transform)
                .draw();
            for [a, b] in geo::inner_lines(*geo, *w, *h) {
                painter
                    .stroke(Line::new(a, b).to_path(0.1), &stroke, colors.solid)
                    .transform(transform)
                    .draw();
            }
            if !options.skip_text {
                paint_text(painter, shape, engine, transform, colors.solid);
            }
        }
        ShapeKind::Draw {
            points,
            closed,
            complete,
        } => {
            if *closed && style.fill != FillStyle::None {
                paint_fill(painter, ink.centerline(shape), shape, theme, transform);
            }
            if style.dash == DashStyle::Draw {
                let path: &BezPath = ink.pressure_outline.get_or_insert_with(|| {
                    stroke_path(points, &freehand_options(width, *complete))
                });
                painter.fill(path, colors.solid).transform(transform).draw();
            } else {
                painter
                    .stroke(
                        ink.centerline(shape),
                        &stroke_for(style.dash, width),
                        colors.solid,
                    )
                    .transform(transform)
                    .draw();
            }
        }
        ShapeKind::Highlight { .. } => {
            let stroke = Stroke::new(style.size.highlight_width())
                .with_caps(Cap::Round)
                .with_join(Join::Round);
            let alpha = if theme.dark { 0.35 } else { 0.5 };
            painter
                .stroke(
                    ink.centerline(shape),
                    &stroke,
                    with_opacity(colors.highlight, alpha),
                )
                .transform(transform)
                .draw();
        }
        ShapeKind::Line { .. } => {
            painter
                .stroke(
                    shape.outline_path(),
                    &stroke_for(style.dash, width),
                    colors.solid,
                )
                .transform(transform)
                .draw();
        }
        ShapeKind::Arrow {
            start,
            end,
            bend,
            head_start,
            head_end,
            text,
        } => {
            let body = ArrowBody::new(*start, *end, *bend);
            let length = body.length();
            painter
                .stroke(
                    body.path(0.0, 1.0),
                    &stroke_for(style.dash, width),
                    colors.solid,
                )
                .transform(transform)
                .draw();
            paint_arrowhead(
                painter,
                *head_end,
                body.point_at(1.0),
                body.direction_at(1.0),
                width,
                length,
                colors.solid,
                theme.background,
                transform,
            );
            paint_arrowhead(
                painter,
                *head_start,
                body.point_at(0.0),
                -body.direction_at(0.0),
                width,
                length,
                colors.solid,
                theme.background,
                transform,
            );
            if (!text.is_empty() || options.skip_text)
                && let Some(label) = label_box(shape, engine)
            {
                // Clear the line behind the label so that the text stays readable.
                let pad = Rect::from_origin_size(label.origin, label.size).inflate(4.0, 2.0);
                painter
                    .fill(pad.to_rounded_rect(4.0), theme.background)
                    .transform(transform)
                    .draw();
                if !options.skip_text {
                    paint_text(painter, shape, engine, transform, colors.solid);
                }
            }
        }
        ShapeKind::Text { .. } => {
            if !options.skip_text {
                paint_text(painter, shape, engine, transform, colors.solid);
            }
        }
        ShapeKind::Note { .. } => {
            let rect = Rect::new(0.0, 0.0, NOTE_SIZE, NOTE_SIZE);
            for (offset, blur, alpha) in [(2.0, 3.0, 0.22), (8.0, 12.0, 0.14)] {
                painter.blurred_rounded_rect(BlurredRoundedRect {
                    transform: transform * Affine::translate((0.0, offset)),
                    rect: rect.inset(-1.0),
                    color: Color::from_rgba8(0, 0, 0, (alpha * 255.0) as u8),
                    radius: 2.0,
                    std_dev: blur,
                    composite: Composite::default(),
                });
            }
            painter
                .fill(rect.to_rounded_rect(1.5), colors.note)
                .transform(transform)
                .draw();
            if !options.skip_text {
                let ink = if theme.dark {
                    theme.text
                } else {
                    Color::from_rgb8(0x1d, 0x1d, 0x1d)
                };
                paint_text(painter, shape, engine, transform, ink);
            }
        }
        ShapeKind::Frame { w, h, .. } => {
            let rect = Rect::new(0.0, 0.0, *w, *h);
            painter
                .fill(rect, theme.frame_fill)
                .transform(transform)
                .draw();
            painter
                .stroke(rect, &Stroke::new(1.0), theme.frame_stroke)
                .transform(transform)
                .draw();
            if !options.skip_text {
                paint_text(painter, shape, engine, transform, theme.frame_heading);
            }
        }
    }
}

/// Paint one shape.
pub fn paint_shape<S: PaintSink + ?Sized>(
    painter: &mut Painter<'_, S>,
    shape: &Shape,
    theme: &Theme,
    engine: &mut TextEngine,
    options: &PaintOptions,
) {
    paint_shape_with_ink(
        painter,
        shape,
        theme,
        engine,
        options,
        &mut InkPaths::default(),
    );
}

pub(crate) fn paint_shape_with_ink<S: PaintSink + ?Sized>(
    painter: &mut Painter<'_, S>,
    shape: &Shape,
    theme: &Theme,
    engine: &mut TextEngine,
    options: &PaintOptions,
    ink: &mut InkPaths,
) {
    let opacity = (shape.style.opacity * options.opacity).clamp(0.0, 1.0);
    if opacity >= 0.999 {
        paint_body(painter, shape, theme, engine, options, ink);
    } else {
        let composite = Composite {
            alpha: opacity as f32,
            ..Composite::default()
        };
        painter.with_group(GroupRef::new().with_composite(composite), |p| {
            paint_body(p, shape, theme, engine, options, ink);
        });
    }
}
