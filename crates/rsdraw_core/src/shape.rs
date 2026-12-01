// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shape record and its geometry.
//!
//! A shape has a position and a rotation on its page, a style, and data for its kind.
//! All geometry here is in the local space of the shape; [`Shape::transform`] maps it
//! to the page.

use kurbo::{Affine, Arc, BezPath, PathEl, Point, Rect, Shape as _, Vec2};
use serde::{Deserialize, Serialize};

use crate::freehand::{InkPoint, open_smooth_path};
use crate::geo::{self, GeoKind};
use crate::style::{ArrowHead, FillStyle, Style};

/// The identity of a shape within a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ShapeId(pub u64);

/// The side length of a note.
pub const NOTE_SIZE: f64 = 200.0;

/// The data of one kind of shape.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ShapeKind {
    /// A geometric shape with an optional label.
    Geo {
        /// Which outline.
        geo: GeoKind,
        /// Width.
        w: f64,
        /// Height.
        h: f64,
        /// The label.
        #[serde(default)]
        text: String,
    },
    /// A freehand stroke.
    Draw {
        /// The input points.
        points: Vec<InkPoint>,
        /// The stroke ends where it starts, so it can be filled.
        closed: bool,
        /// The stroke is finished.
        complete: bool,
    },
    /// A highlighter stroke.
    Highlight {
        /// The input points.
        points: Vec<InkPoint>,
        /// The stroke is finished.
        complete: bool,
    },
    /// A straight line or a polyline.
    Line {
        /// The vertices.
        points: Vec<Point>,
    },
    /// An arrow, straight or bent into a circular arc.
    Arrow {
        /// The tail.
        start: Point,
        /// The tip.
        end: Point,
        /// The signed distance of the arc middle from the straight line.
        bend: f64,
        /// The head at the tail.
        head_start: ArrowHead,
        /// The head at the tip.
        head_end: ArrowHead,
        /// The label.
        #[serde(default)]
        text: String,
    },
    /// A block of text.
    Text {
        /// The content.
        text: String,
        /// Laid-out width.
        w: f64,
        /// Laid-out height.
        h: f64,
        /// A multiplier on the font size, changed by resizing.
        scale: f64,
        /// The width follows the text. When false, the text wraps at `w`.
        auto_size: bool,
    },
    /// A square note.
    Note {
        /// The content.
        text: String,
    },
    /// A named rectangle that groups part of the page.
    Frame {
        /// Width.
        w: f64,
        /// Height.
        h: f64,
        /// The heading.
        name: String,
    },
}

/// One shape on a page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    /// The identity.
    pub id: ShapeId,
    /// Page position of the local origin.
    pub x: f64,
    /// Page position of the local origin.
    pub y: f64,
    /// Rotation around the local origin, in radians.
    #[serde(default)]
    pub rotation: f64,
    /// The style values.
    #[serde(default)]
    pub style: Style,
    /// A seed for the irregularity of the hand-drawn stroke style.
    #[serde(default)]
    pub seed: u32,
    /// The data of the kind.
    pub kind: ShapeKind,
}

/// How a point meets a shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// The point is on the stroke, on the fill or on the label.
    Solid,
    /// The point is inside a closed shape that has no fill.
    Hollow,
}

/// The straight or curved body of an arrow in local space.
#[derive(Clone, Copy, Debug)]
pub enum ArrowBody {
    /// A straight segment.
    Straight {
        /// The tail.
        start: Point,
        /// The tip.
        end: Point,
    },
    /// A circular arc.
    Arc {
        /// The circle center.
        center: Point,
        /// The circle radius.
        radius: f64,
        /// The angle of the tail.
        start_angle: f64,
        /// The signed sweep from the tail to the tip.
        sweep: f64,
    },
}

impl ArrowBody {
    /// The body of an arrow from `start` to `end` with the given `bend`.
    pub fn new(start: Point, end: Point, bend: f64) -> Self {
        let chord = end - start;
        let length = chord.hypot();
        if bend.abs() < 0.5 || length < 1.0 {
            return Self::Straight { start, end };
        }
        // The circle through the two ends and the bent middle point: with half chord c and
        // sagitta s, the radius is (c² + s²) / 2s.
        let half = length / 2.0;
        let radius = (half * half + bend * bend) / (2.0 * bend.abs());
        let normal = Vec2::new(-chord.y, chord.x) / length;
        let mid = start.midpoint(end) + normal * bend;
        let center = mid - normal * bend.signum() * radius;
        let start_angle = (start - center).atan2();
        let mid_angle = (mid - center).atan2();
        let end_angle = (end - center).atan2();
        // Sweep through the middle point: pick the direction whose half-way angle is nearer.
        let norm = |a: f64| a.rem_euclid(std::f64::consts::TAU);
        let ccw = norm(end_angle - start_angle);
        let to_mid = norm(mid_angle - start_angle);
        let sweep = if to_mid <= ccw {
            ccw
        } else {
            ccw - std::f64::consts::TAU
        };
        Self::Arc {
            center,
            radius,
            start_angle,
            sweep,
        }
    }

    /// The point at `t` from 0 at the tail to 1 at the tip.
    pub fn point_at(&self, t: f64) -> Point {
        match *self {
            Self::Straight { start, end } => start.lerp(end, t),
            Self::Arc {
                center,
                radius,
                start_angle,
                sweep,
            } => center + Vec2::from_angle(start_angle + sweep * t) * radius,
        }
    }

    /// The unit direction of travel at `t`.
    pub fn direction_at(&self, t: f64) -> Vec2 {
        match *self {
            Self::Straight { start, end } => {
                let d = end - start;
                let length = d.hypot();
                if length < 1e-9 {
                    Vec2::new(1.0, 0.0)
                } else {
                    d / length
                }
            }
            Self::Arc {
                start_angle, sweep, ..
            } => {
                let angle = start_angle + sweep * t;
                Vec2::new(-angle.sin(), angle.cos()) * sweep.signum()
            }
        }
    }

    /// The length of the body.
    pub fn length(&self) -> f64 {
        match *self {
            Self::Straight { start, end } => start.distance(end),
            Self::Arc { radius, sweep, .. } => radius * sweep.abs(),
        }
    }

    /// The body as an open path, from `t0` to `t1`.
    pub fn path(&self, t0: f64, t1: f64) -> BezPath {
        let mut path = BezPath::new();
        match *self {
            Self::Straight { .. } => {
                path.move_to(self.point_at(t0));
                path.line_to(self.point_at(t1));
            }
            Self::Arc {
                center,
                radius,
                start_angle,
                sweep,
            } => {
                let arc = Arc::new(
                    center,
                    (radius, radius),
                    start_angle + sweep * t0,
                    sweep * (t1 - t0),
                    0.0,
                );
                path.move_to(self.point_at(t0));
                for el in arc.append_iter(0.05) {
                    path.push(el);
                }
            }
        }
        path
    }
}

impl Shape {
    /// The transform from local space to page space.
    pub fn transform(&self) -> Affine {
        Affine::translate((self.x, self.y)) * Affine::rotate(self.rotation)
    }

    /// Map a page point into the local space used for pointer hit tests.
    pub(crate) fn to_local(&self, page: Point) -> Point {
        if self.rotation == 0.0 {
            page - Vec2::new(self.x, self.y)
        } else {
            self.transform().inverse() * page
        }
    }

    /// The bounding rectangle in local space.
    pub fn local_bounds(&self) -> Rect {
        match &self.kind {
            ShapeKind::Geo { w, h, .. }
            | ShapeKind::Frame { w, h, .. }
            | ShapeKind::Text { w, h, .. } => Rect::new(0.0, 0.0, w.max(1.0), h.max(1.0)),
            ShapeKind::Note { .. } => Rect::new(0.0, 0.0, NOTE_SIZE, NOTE_SIZE),
            ShapeKind::Draw { points, .. } | ShapeKind::Highlight { points, .. } => {
                bounds_of(points.iter().map(|p| p.point()))
            }
            ShapeKind::Line { points } => bounds_of(points.iter().copied()),
            ShapeKind::Arrow {
                start, end, bend, ..
            } => {
                let body = ArrowBody::new(*start, *end, *bend);
                body.path(0.0, 1.0).bounding_box()
            }
        }
    }

    /// The four corners of the local bounds in page space, clockwise from the top left.
    pub fn page_corners(&self) -> [Point; 4] {
        let b = self.local_bounds();
        let t = self.transform();
        [
            t * Point::new(b.x0, b.y0),
            t * Point::new(b.x1, b.y0),
            t * Point::new(b.x1, b.y1),
            t * Point::new(b.x0, b.y1),
        ]
    }

    /// The axis-aligned bounds in page space.
    pub fn page_bounds(&self) -> Rect {
        self.local_bounds_to_page(self.local_bounds())
    }

    pub(crate) fn local_bounds_to_page(&self, bounds: Rect) -> Rect {
        if self.rotation == 0.0 {
            bounds + Vec2::new(self.x, self.y)
        } else {
            self.transform().transform_rect_bbox(bounds)
        }
    }

    /// The center of the local bounds in page space.
    pub fn page_center(&self) -> Point {
        self.transform() * self.local_bounds().center()
    }

    /// True for a kind whose inside can be filled.
    pub fn is_closed(&self) -> bool {
        match &self.kind {
            ShapeKind::Geo { .. }
            | ShapeKind::Note { .. }
            | ShapeKind::Frame { .. }
            | ShapeKind::Text { .. } => true,
            ShapeKind::Draw { closed, .. } => *closed,
            _ => false,
        }
    }

    /// True when a click inside the outline lands on paint.
    pub fn is_filled(&self) -> bool {
        match &self.kind {
            ShapeKind::Note { .. } | ShapeKind::Text { .. } => true,
            ShapeKind::Geo { .. } => self.style.fill != FillStyle::None,
            ShapeKind::Draw { closed, .. } => *closed && self.style.fill != FillStyle::None,
            _ => false,
        }
    }

    /// The label or content text, for the kinds that have one.
    pub fn text(&self) -> Option<&str> {
        match &self.kind {
            ShapeKind::Geo { text, .. }
            | ShapeKind::Arrow { text, .. }
            | ShapeKind::Text { text, .. }
            | ShapeKind::Note { text } => Some(text),
            ShapeKind::Frame { name, .. } => Some(name),
            _ => None,
        }
    }

    /// The mutable label or content text.
    pub fn text_mut(&mut self) -> Option<&mut String> {
        match &mut self.kind {
            ShapeKind::Geo { text, .. }
            | ShapeKind::Arrow { text, .. }
            | ShapeKind::Text { text, .. }
            | ShapeKind::Note { text } => Some(text),
            ShapeKind::Frame { name, .. } => Some(name),
            _ => None,
        }
    }

    /// The path that the selection and hover indicators trace, in local space.
    pub fn outline_path(&self) -> BezPath {
        match &self.kind {
            ShapeKind::Geo { geo, w, h, .. } => geo::outline(*geo, *w, *h).path(),
            ShapeKind::Frame { .. } | ShapeKind::Text { .. } | ShapeKind::Note { .. } => {
                self.local_bounds().to_path(0.1)
            }
            ShapeKind::Draw { points, closed, .. } => {
                let points: Vec<Point> = points.iter().map(|p| p.point()).collect();
                let mut path = open_smooth_path(&points);
                if *closed {
                    path.close_path();
                }
                path
            }
            ShapeKind::Highlight { points, .. } => {
                let points: Vec<Point> = points.iter().map(|p| p.point()).collect();
                open_smooth_path(&points)
            }
            ShapeKind::Line { points } => {
                let mut path = BezPath::new();
                for (index, point) in points.iter().enumerate() {
                    if index == 0 {
                        path.move_to(*point);
                    } else {
                        path.line_to(*point);
                    }
                }
                path
            }
            ShapeKind::Arrow {
                start, end, bend, ..
            } => ArrowBody::new(*start, *end, *bend).path(0.0, 1.0),
        }
    }

    /// The outline as line segments in local space.
    pub fn outline_polyline(&self) -> Vec<Point> {
        flatten(&self.outline_path())
    }

    /// The width of the painted stroke.
    pub fn stroke_width(&self) -> f64 {
        match &self.kind {
            ShapeKind::Highlight { .. } => self.style.size.highlight_width(),
            ShapeKind::Text { .. } | ShapeKind::Note { .. } => 0.0,
            ShapeKind::Frame { .. } => 1.0,
            _ => self.style.size.stroke_width(),
        }
    }

    /// Test a local point against the shape, with `margin` of slack around strokes.
    pub fn hit_test(&self, point: Point, margin: f64) -> Option<Hit> {
        let reach = self.stroke_width() / 2.0 + margin;
        if !self.local_bounds().inflate(reach, reach).contains(point) {
            return None;
        }
        let path = self.outline_path();
        let polyline = flatten(&path);
        if distance_to_polyline(&polyline, point) <= reach {
            return Some(Hit::Solid);
        }
        if let ShapeKind::Geo { geo, w, h, .. } = &self.kind {
            for [a, b] in geo::inner_lines(*geo, *w, *h) {
                if distance_to_segment(a, b, point) <= reach {
                    return Some(Hit::Solid);
                }
            }
        }
        if self.is_closed() && path.contains(point) {
            // A frame is selected by its edge or its heading, so that shapes inside it
            // stay easy to reach.
            if matches!(self.kind, ShapeKind::Frame { .. }) {
                return None;
            }
            return Some(if self.is_filled() {
                Hit::Solid
            } else {
                Hit::Hollow
            });
        }
        None
    }

    /// True when the outline crosses or lies inside `rect`, which is in page space.
    pub fn intersects_page_rect(&self, rect: Rect) -> bool {
        let bounds = self.page_bounds();
        if rect.intersect(bounds).area() <= 0.0 && !rect.overlaps(bounds) {
            return false;
        }
        if rect.contains_rect(bounds) {
            return true;
        }
        let transform = self.transform();
        let mut polyline: Vec<Point> = self
            .outline_polyline()
            .into_iter()
            .map(|p| transform * p)
            .collect();
        if self.is_closed()
            && let Some(first) = polyline.first().copied()
        {
            polyline.push(first);
        }
        if polyline.iter().any(|p| rect.contains(*p)) {
            return true;
        }
        let corners = [
            Point::new(rect.x0, rect.y0),
            Point::new(rect.x1, rect.y0),
            Point::new(rect.x1, rect.y1),
            Point::new(rect.x0, rect.y1),
        ];
        polyline.windows(2).any(|pair| {
            (0..4).any(|i| segments_intersect(pair[0], pair[1], corners[i], corners[(i + 1) % 4]))
        })
    }

    /// Apply an affine map, given in local space, to the geometry.
    ///
    /// The map must be a scale with an optional flip and a translation. The rotation of
    /// the shape is kept, and the local origin moves to the new top left corner.
    pub fn apply_local_affine(&mut self, map: Affine) {
        let coeffs = map.as_coeffs();
        let (sx, sy) = (coeffs[0], coeffs[3]);
        let old_transform = self.transform();
        let mapped = map.transform_rect_bbox(self.local_bounds());
        let mut new_origin = mapped.origin();
        match &mut self.kind {
            ShapeKind::Geo { w, h, .. } | ShapeKind::Frame { w, h, .. } => {
                *w = mapped.width().max(1.0);
                *h = mapped.height().max(1.0);
            }
            ShapeKind::Text { w, h, scale, .. } => {
                let factor = sx.abs().max(sy.abs()).max(0.01);
                *scale = (*scale * factor).clamp(0.1, 50.0);
                *w *= factor;
                *h *= factor;
            }
            ShapeKind::Note { .. } => {
                // A note keeps its size; only its position follows the selection.
                let center = map * Rect::new(0.0, 0.0, NOTE_SIZE, NOTE_SIZE).center();
                new_origin = center - Vec2::new(NOTE_SIZE / 2.0, NOTE_SIZE / 2.0);
            }
            ShapeKind::Draw { points, .. } | ShapeKind::Highlight { points, .. } => {
                for p in points.iter_mut() {
                    let q = map * p.point();
                    p.x = q.x - new_origin.x;
                    p.y = q.y - new_origin.y;
                }
            }
            ShapeKind::Line { points } => {
                for p in points.iter_mut() {
                    *p = map * *p - new_origin.to_vec2();
                }
            }
            ShapeKind::Arrow {
                start, end, bend, ..
            } => {
                // The local bounds of an arrow do not start at its points, so keep the
                // points and move the origin by the translation of the map only.
                *start = map * *start;
                *end = map * *end;
                if sx * sy < 0.0 {
                    *bend = -*bend;
                }
                *bend *= (sx.abs() + sy.abs()) / 2.0;
                let shift = start.to_vec2();
                new_origin = *start;
                *end -= shift;
                *start = Point::ZERO;
            }
        }
        let page_origin = old_transform * new_origin;
        self.x = page_origin.x;
        self.y = page_origin.y;
    }

    /// Move the shape so that its geometry stays in place while the rotation changes.
    pub fn rotate_around(&mut self, center: Point, delta: f64) {
        let origin = Point::new(self.x, self.y);
        let rotated = Affine::rotate_about(delta, center) * origin;
        self.x = rotated.x;
        self.y = rotated.y;
        self.rotation = normalize_angle(self.rotation + delta);
    }

    /// Shift freehand and line points so that the local bounds start at the origin.
    pub fn normalize_origin(&mut self) {
        let bounds = self.local_bounds();
        let shift = bounds.origin().to_vec2();
        if shift.hypot() < 1e-9 {
            return;
        }
        let moved = match &mut self.kind {
            ShapeKind::Draw { points, .. } | ShapeKind::Highlight { points, .. } => {
                for p in points.iter_mut() {
                    p.x -= shift.x;
                    p.y -= shift.y;
                }
                true
            }
            ShapeKind::Line { points } => {
                for p in points.iter_mut() {
                    *p -= shift;
                }
                true
            }
            _ => false,
        };
        if moved {
            let page = self.transform() * shift.to_point();
            self.x = page.x;
            self.y = page.y;
        }
    }
}

/// An angle in the range from 0 to a full turn.
pub fn normalize_angle(angle: f64) -> f64 {
    let turn = std::f64::consts::TAU;
    let a = angle.rem_euclid(turn);
    if (a - turn).abs() < 1e-9 { 0.0 } else { a }
}

/// The bounding rectangle of `points`, or an empty rectangle at the origin.
pub fn bounds_of(points: impl Iterator<Item = Point>) -> Rect {
    let mut rect: Option<Rect> = None;
    for p in points {
        rect = Some(match rect {
            Some(r) => r.union_pt(p),
            None => Rect::from_points(p, p),
        });
    }
    rect.unwrap_or(Rect::ZERO)
}

/// The vertices of `path` after its curves are flattened.
pub fn flatten(path: &BezPath) -> Vec<Point> {
    let mut points = Vec::new();
    let mut start = Point::ZERO;
    kurbo::flatten(path.elements().iter().copied(), 0.25, |el| match el {
        PathEl::MoveTo(p) => {
            start = p;
            points.push(p);
        }
        PathEl::LineTo(p) => points.push(p),
        PathEl::ClosePath => points.push(start),
        _ => {}
    });
    points
}

/// The distance from `p` to the segment from `a` to `b`.
pub fn distance_to_segment(a: Point, b: Point, p: Point) -> f64 {
    let ab = b - a;
    let length_squared = ab.hypot2();
    if length_squared < 1e-12 {
        return a.distance(p);
    }
    let t = ((p - a).dot(ab) / length_squared).clamp(0.0, 1.0);
    (a + ab * t).distance(p)
}

/// The distance from `p` to the nearest segment of `polyline`.
pub fn distance_to_polyline(polyline: &[Point], p: Point) -> f64 {
    match polyline {
        [] => f64::MAX,
        [only] => only.distance(p),
        _ => polyline
            .windows(2)
            .map(|pair| distance_to_segment(pair[0], pair[1], p))
            .fold(f64::MAX, f64::min),
    }
}

/// A flattened outline with bounds for runs of segments on long ink strokes.
pub(crate) struct HitPolyline {
    points: Vec<Point>,
    bounds: Vec<Rect>,
}

impl HitPolyline {
    const SEGMENTS_PER_CHUNK: usize = 32;

    pub(crate) fn new(path: &BezPath) -> Self {
        let points = flatten(path);
        let bounds = if points.len() > Self::SEGMENTS_PER_CHUNK + 1 {
            Self::chunks(&points)
                .map(|chunk| bounds_of(chunk.iter().copied()))
                .collect()
        } else {
            Vec::new()
        };
        Self { points, bounds }
    }

    fn chunks(points: &[Point]) -> impl Iterator<Item = &[Point]> {
        // Adjacent chunks share a vertex so the segment across a boundary is tested.
        (0..points.len().saturating_sub(1))
            .step_by(Self::SEGMENTS_PER_CHUNK)
            .map(|start| &points[start..(start + Self::SEGMENTS_PER_CHUNK + 1).min(points.len())])
    }

    pub(crate) fn touches(&self, point: Point, reach: f64) -> bool {
        if self.bounds.is_empty() {
            return distance_to_polyline(&self.points, point) <= reach;
        }
        let query = Rect::from_points(point, point).inflate(reach, reach);
        self.bounds
            .iter()
            .zip(Self::chunks(&self.points))
            .any(|(bounds, chunk)| {
                bounds.overlaps(query) && distance_to_polyline(chunk, point) <= reach
            })
    }
}

fn segments_intersect(a: Point, b: Point, c: Point, d: Point) -> bool {
    let cross = |o: Point, p: Point, q: Point| (p - o).cross(q - o);
    let d1 = cross(c, d, a);
    let d2 = cross(c, d, b);
    let d3 = cross(a, b, c);
    let d4 = cross(a, b, d);
    (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Style;

    fn rect(w: f64, h: f64) -> Shape {
        Shape {
            id: ShapeId(1),
            x: 10.0,
            y: 20.0,
            rotation: 0.0,
            style: Style::default(),
            seed: 0,
            kind: ShapeKind::Geo {
                geo: GeoKind::Rectangle,
                w,
                h,
                text: String::new(),
            },
        }
    }

    #[test]
    fn a_hollow_rectangle_is_solid_on_its_edge_only() {
        let shape = rect(100.0, 50.0);
        assert_eq!(shape.hit_test(Point::new(0.5, 25.0), 2.0), Some(Hit::Solid));
        assert_eq!(
            shape.hit_test(Point::new(50.0, 25.0), 2.0),
            Some(Hit::Hollow)
        );
        assert_eq!(shape.hit_test(Point::new(150.0, 25.0), 2.0), None);
    }

    #[test]
    fn a_flip_keeps_the_size_and_moves_the_origin() {
        let mut shape = rect(100.0, 50.0);
        // Mirror around the right edge.
        let map = Affine::translate((100.0, 0.0))
            * Affine::scale_non_uniform(-1.0, 1.0)
            * Affine::translate((-100.0, 0.0));
        shape.apply_local_affine(map);
        assert_eq!(shape.local_bounds(), Rect::new(0.0, 0.0, 100.0, 50.0));
        assert!((shape.x - 110.0).abs() < 1e-9);
    }

    #[test]
    fn an_arc_passes_through_its_bent_middle() {
        let body = ArrowBody::new(Point::new(0.0, 0.0), Point::new(100.0, 0.0), 30.0);
        let mid = body.point_at(0.5);
        assert!(
            (mid.x - 50.0).abs() < 1e-6 && (mid.y - 30.0).abs() < 1e-6,
            "{mid:?}"
        );
        let end = body.point_at(1.0);
        assert!((end.x - 100.0).abs() < 1e-6 && end.y.abs() < 1e-6);
    }
}
