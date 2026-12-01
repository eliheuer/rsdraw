// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The outlines of the geometric shapes.
//!
//! Each outline is built in the local space of the shape, inside the rectangle from
//! `(0, 0)` to `(w, h)`.

use std::f64::consts::{PI, TAU};

use kurbo::{BezPath, Ellipse, Point, Rect, Shape as _, Vec2};
use serde::{Deserialize, Serialize};

/// The kind of a geometric shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GeoKind {
    /// A rectangle.
    #[default]
    Rectangle,
    /// An ellipse.
    Ellipse,
    /// A triangle that points up.
    Triangle,
    /// A diamond.
    Diamond,
    /// A pentagon.
    Pentagon,
    /// A hexagon.
    Hexagon,
    /// An octagon.
    Octagon,
    /// A five-pointed star.
    Star,
    /// A parallelogram that leans right.
    Rhombus,
    /// A parallelogram that leans left.
    Rhombus2,
    /// A rectangle with semicircular ends.
    Oval,
    /// A trapezoid.
    Trapezoid,
    /// A block arrow that points right.
    ArrowRight,
    /// A block arrow that points left.
    ArrowLeft,
    /// A block arrow that points up.
    ArrowUp,
    /// A block arrow that points down.
    ArrowDown,
    /// A rectangle with a cross.
    XBox,
    /// A rectangle with a check mark.
    CheckBox,
    /// A heart.
    Heart,
    /// A cloud.
    Cloud,
}

impl GeoKind {
    /// Every kind, in the order of the toolbar.
    pub const ALL: [Self; 20] = [
        Self::Rectangle,
        Self::Ellipse,
        Self::Triangle,
        Self::Diamond,
        Self::Hexagon,
        Self::Oval,
        Self::Rhombus,
        Self::Star,
        Self::Cloud,
        Self::Heart,
        Self::XBox,
        Self::CheckBox,
        Self::ArrowLeft,
        Self::ArrowUp,
        Self::ArrowDown,
        Self::ArrowRight,
        Self::Pentagon,
        Self::Octagon,
        Self::Rhombus2,
        Self::Trapezoid,
    ];

    /// The name shown in the interface.
    pub fn label(self) -> &'static str {
        match self {
            Self::Rectangle => "Rectangle",
            Self::Ellipse => "Ellipse",
            Self::Triangle => "Triangle",
            Self::Diamond => "Diamond",
            Self::Pentagon => "Pentagon",
            Self::Hexagon => "Hexagon",
            Self::Octagon => "Octagon",
            Self::Star => "Star",
            Self::Rhombus => "Rhombus",
            Self::Rhombus2 => "Rhombus 2",
            Self::Oval => "Oval",
            Self::Trapezoid => "Trapezoid",
            Self::ArrowRight => "Arrow Right",
            Self::ArrowLeft => "Arrow Left",
            Self::ArrowUp => "Arrow Up",
            Self::ArrowDown => "Arrow Down",
            Self::XBox => "X Box",
            Self::CheckBox => "Check Box",
            Self::Heart => "Heart",
            Self::Cloud => "Cloud",
        }
    }
}

/// The outline of a geometric shape, as corners or as curves.
#[derive(Clone, Debug)]
pub enum Outline {
    /// A closed polygon. The hand-drawn stroke style redraws it from these corners.
    Polygon(Vec<Point>),
    /// A closed curved path.
    Curve(BezPath),
}

impl Outline {
    /// The outline as a closed path.
    pub fn path(&self) -> BezPath {
        match self {
            Self::Polygon(points) => polygon_path(points),
            Self::Curve(path) => path.clone(),
        }
    }
}

/// A closed path through `points`.
pub fn polygon_path(points: &[Point]) -> BezPath {
    let mut path = BezPath::new();
    for (index, point) in points.iter().enumerate() {
        if index == 0 {
            path.move_to(*point);
        } else {
            path.line_to(*point);
        }
    }
    path.close_path();
    path
}

fn regular_polygon(w: f64, h: f64, sides: usize) -> Vec<Point> {
    let (cx, cy) = (w / 2.0, h / 2.0);
    // A flat top for an even count, a point at the top for an odd count.
    let start = if sides.is_multiple_of(2) {
        -PI / 2.0 + PI / sides as f64
    } else {
        -PI / 2.0
    };
    let raw: Vec<Vec2> = (0..sides)
        .map(|index| Vec2::from_angle(start + TAU * index as f64 / sides as f64))
        .collect();
    fit_unit_points(&raw, cx, cy, w, h)
}

/// Scale points around the origin so that their bounding box fills `w` by `h`.
fn fit_unit_points(raw: &[Vec2], cx: f64, cy: f64, w: f64, h: f64) -> Vec<Point> {
    let min_x = raw.iter().map(|v| v.x).fold(f64::MAX, f64::min);
    let max_x = raw.iter().map(|v| v.x).fold(f64::MIN, f64::max);
    let min_y = raw.iter().map(|v| v.y).fold(f64::MAX, f64::min);
    let max_y = raw.iter().map(|v| v.y).fold(f64::MIN, f64::max);
    let _ = (cx, cy);
    raw.iter()
        .map(|v| {
            Point::new(
                (v.x - min_x) / (max_x - min_x) * w,
                (v.y - min_y) / (max_y - min_y) * h,
            )
        })
        .collect()
}

fn star(w: f64, h: f64) -> Vec<Point> {
    let raw: Vec<Vec2> = (0..10)
        .map(|index| {
            let radius = if index % 2 == 0 { 1.0 } else { 0.42 };
            Vec2::from_angle(-PI / 2.0 + TAU * index as f64 / 10.0) * radius
        })
        .collect();
    fit_unit_points(&raw, w / 2.0, h / 2.0, w, h)
}

fn heart(w: f64, h: f64) -> BezPath {
    let p = |x: f64, y: f64| Point::new(x * w, y * h);
    let mut path = BezPath::new();
    path.move_to(p(0.5, 0.25));
    path.curve_to(p(0.5, 0.05), p(0.82, -0.08), p(0.95, 0.12));
    path.curve_to(p(1.1, 0.37), p(0.87, 0.67), p(0.5, 1.0));
    path.curve_to(p(0.13, 0.67), p(-0.1, 0.37), p(0.05, 0.12));
    path.curve_to(p(0.18, -0.08), p(0.5, 0.05), p(0.5, 0.25));
    path.close_path();
    path
}

fn cloud(w: f64, h: f64) -> BezPath {
    // Bumps around an ellipse: each bump is an arc that bulges outward between two points
    // on a smaller ellipse.
    let (cx, cy) = (w / 2.0, h / 2.0);
    let count = (((w + h) / 60.0).round() as usize).clamp(7, 14);
    let inner = 0.86;
    let point = |index: usize| {
        let angle = -PI / 2.0 + TAU * index as f64 / count as f64;
        Point::new(cx + angle.cos() * cx * inner, cy + angle.sin() * cy * inner)
    };
    let mut path = BezPath::new();
    path.move_to(point(0));
    for index in 0..count {
        let (a, b) = (point(index), point((index + 1) % count));
        let mid = a.midpoint(b);
        let out = Vec2::new((mid.x - cx) / cx.max(1.0), (mid.y - cy) / cy.max(1.0));
        let out = out / out.hypot().max(1e-6);
        let reach = a.distance(b) * 0.62;
        let c1 = a + out * reach + (a - mid) * 0.25;
        let c2 = b + out * reach + (b - mid) * 0.25;
        path.curve_to(c1, c2, b);
    }
    path.close_path();
    path
}

fn block_arrow(w: f64, h: f64) -> Vec<Point> {
    // Points right; the other directions rotate this one.
    let head = (h * 0.5).min(w * 0.5);
    let shaft = h * 0.25;
    vec![
        Point::new(0.0, shaft),
        Point::new(w - head, shaft),
        Point::new(w - head, 0.0),
        Point::new(w, h / 2.0),
        Point::new(w - head, h),
        Point::new(w - head, h - shaft),
        Point::new(0.0, h - shaft),
    ]
}

/// The outline of `kind` inside the rectangle from `(0, 0)` to `(w, h)`.
pub fn outline(kind: GeoKind, w: f64, h: f64) -> Outline {
    let w = w.max(1.0);
    let h = h.max(1.0);
    let p = Point::new;
    match kind {
        GeoKind::Rectangle | GeoKind::XBox | GeoKind::CheckBox => {
            Outline::Polygon(vec![p(0.0, 0.0), p(w, 0.0), p(w, h), p(0.0, h)])
        }
        GeoKind::Ellipse => {
            Outline::Curve(Ellipse::new((w / 2.0, h / 2.0), (w / 2.0, h / 2.0), 0.0).to_path(0.05))
        }
        GeoKind::Triangle => Outline::Polygon(vec![p(w / 2.0, 0.0), p(w, h), p(0.0, h)]),
        GeoKind::Diamond => Outline::Polygon(vec![
            p(w / 2.0, 0.0),
            p(w, h / 2.0),
            p(w / 2.0, h),
            p(0.0, h / 2.0),
        ]),
        GeoKind::Pentagon => Outline::Polygon(regular_polygon(w, h, 5)),
        GeoKind::Hexagon => {
            // A point on the left and on the right.
            let inset = w * 0.25;
            Outline::Polygon(vec![
                p(inset, 0.0),
                p(w - inset, 0.0),
                p(w, h / 2.0),
                p(w - inset, h),
                p(inset, h),
                p(0.0, h / 2.0),
            ])
        }
        GeoKind::Octagon => Outline::Polygon(regular_polygon(w, h, 8)),
        GeoKind::Star => Outline::Polygon(star(w, h)),
        GeoKind::Rhombus => {
            let offset = (w * 0.38).min(h * 0.38);
            Outline::Polygon(vec![p(offset, 0.0), p(w, 0.0), p(w - offset, h), p(0.0, h)])
        }
        GeoKind::Rhombus2 => {
            let offset = (w * 0.38).min(h * 0.38);
            Outline::Polygon(vec![p(0.0, 0.0), p(w - offset, 0.0), p(w, h), p(offset, h)])
        }
        GeoKind::Trapezoid => {
            let offset = (w * 0.38).min(h * 0.38);
            Outline::Polygon(vec![p(offset, 0.0), p(w - offset, 0.0), p(w, h), p(0.0, h)])
        }
        GeoKind::Oval => {
            let radius = w.min(h) / 2.0;
            Outline::Curve(
                Rect::new(0.0, 0.0, w, h)
                    .to_rounded_rect(radius)
                    .to_path(0.05),
            )
        }
        GeoKind::ArrowRight => Outline::Polygon(block_arrow(w, h)),
        GeoKind::ArrowLeft => Outline::Polygon(
            block_arrow(w, h)
                .into_iter()
                .map(|q| p(w - q.x, q.y))
                .rev()
                .collect(),
        ),
        GeoKind::ArrowDown => Outline::Polygon(
            block_arrow(h, w)
                .into_iter()
                .map(|q| p(w - q.y, q.x))
                .collect(),
        ),
        GeoKind::ArrowUp => Outline::Polygon(
            block_arrow(h, w)
                .into_iter()
                .map(|q| p(q.y, h - q.x))
                .collect(),
        ),
        GeoKind::Heart => Outline::Curve(heart(w, h)),
        GeoKind::Cloud => Outline::Curve(cloud(w, h)),
    }
}

/// The open strokes drawn inside the outline: the cross of an X box, the mark of a check box.
pub fn inner_lines(kind: GeoKind, w: f64, h: f64) -> Vec<[Point; 2]> {
    let p = Point::new;
    match kind {
        GeoKind::XBox => vec![[p(0.0, 0.0), p(w, h)], [p(w, 0.0), p(0.0, h)]],
        GeoKind::CheckBox => {
            let size = w.min(h) * 0.82;
            let (ox, oy) = ((w - size) / 2.0, (h - size) / 2.0);
            let q = |x: f64, y: f64| p(ox + x * size, oy + y * size);
            vec![
                [q(0.2, 0.52), q(0.42, 0.75)],
                [q(0.42, 0.75), q(0.82, 0.27)],
            ]
        }
        _ => Vec::new(),
    }
}
