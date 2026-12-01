// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Variable-width freehand strokes.
//!
//! The outline algorithm follows the method of the MIT-licensed `perfect-freehand`
//! library by Steve Ruiz: smooth the input points, give each point a radius from its
//! real or simulated pressure, offset both sides, and close the ends with round caps.

use std::f64::consts::PI;

use kurbo::{BezPath, Point, Vec2};
use serde::{Deserialize, Serialize};

/// One input point of a stroke, in the local space of its shape.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct InkPoint {
    /// Horizontal position.
    pub x: f64,
    /// Vertical position.
    pub y: f64,
    /// Pen pressure from 0 to 1, or 0.5 when the device reports none.
    pub z: f64,
}

impl InkPoint {
    /// A point with the neutral pressure.
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y, z: 0.5 }
    }

    /// The position without the pressure.
    pub fn point(self) -> Point {
        Point::new(self.x, self.y)
    }
}

/// The settings of a stroke outline.
#[derive(Clone, Copy, Debug)]
pub struct StrokeOptions {
    /// The base diameter of the stroke.
    pub size: f64,
    /// How much pressure changes the width, from 0 to 1.
    pub thinning: f64,
    /// How much the outline edges are simplified, from 0 to 1.
    pub smoothing: f64,
    /// How much the input points are smoothed, from 0 to 1.
    pub streamline: f64,
    /// Derive pressure from pointer speed.
    pub simulate_pressure: bool,
    /// The stroke is finished, so its last point is exact.
    pub complete: bool,
}

struct StrokePoint {
    point: Point,
    pressure: f64,
    /// Unit vector from this point back to the previous one.
    vector: Vec2,
    distance: f64,
    running: f64,
}

const RATE_OF_PRESSURE_CHANGE: f64 = 0.275;
const FIXED_PI: f64 = PI + 0.0001;

fn perpendicular(v: Vec2) -> Vec2 {
    Vec2::new(v.y, -v.x)
}

fn rotate_around(point: Point, center: Point, angle: f64) -> Point {
    let (sin, cos) = angle.sin_cos();
    let d = point - center;
    Point::new(
        center.x + d.x * cos - d.y * sin,
        center.y + d.x * sin + d.y * cos,
    )
}

fn stroke_points(points: &[InkPoint], options: &StrokeOptions) -> Vec<StrokePoint> {
    if points.is_empty() {
        return Vec::new();
    }
    let t = 0.15 + (1.0 - options.streamline) * 0.85;
    let dot;
    let input = if let [only] = points {
        dot = [
            *only,
            InkPoint {
                x: only.x + 1.0,
                y: only.y + 1.0,
                z: only.z,
            },
        ];
        &dot[..]
    } else {
        points
    };
    let mut out = Vec::with_capacity(input.len());
    out.push(StrokePoint {
        point: input[0].point(),
        pressure: input[0].z,
        vector: Vec2::new(1.0, 1.0),
        distance: 0.0,
        running: 0.0,
    });
    let mut reached_minimum = false;
    let mut running = 0.0;
    let last = input.len() - 1;
    let mut prev = input[0].point();
    for (index, raw) in input.iter().enumerate().skip(1) {
        let point = if options.complete && index == last {
            raw.point()
        } else {
            prev.lerp(raw.point(), t)
        };
        if point == prev {
            continue;
        }
        let distance = point.distance(prev);
        running += distance;
        // The first few points are noisy; skip them until the stroke has some length.
        if index < last && !reached_minimum {
            if running < options.size {
                continue;
            }
            reached_minimum = true;
        }
        out.push(StrokePoint {
            point,
            pressure: raw.z,
            vector: if distance < 1e-12 {
                Vec2::ZERO
            } else {
                (prev - point) / distance
            },
            distance,
            running,
        });
        prev = point;
    }
    if out.len() > 1 {
        out[0].vector = out[1].vector;
    }
    out
}

fn radius_for(size: f64, thinning: f64, pressure: f64) -> f64 {
    // A sine ease out keeps light strokes from collapsing to a hairline.
    let t = (0.5 - thinning * (0.5 - pressure)).clamp(0.0, 1.0);
    size * (t * PI / 2.0).sin()
}

/// The closed outline polygon of a stroke through `points`.
pub fn stroke_outline(points: &[InkPoint], options: &StrokeOptions) -> Vec<Point> {
    let sps = stroke_points(points, options);
    if sps.is_empty() {
        return Vec::new();
    }
    let size = options.size;
    let total = sps[sps.len() - 1].running;
    let min_distance = (size * options.smoothing).powi(2);
    let mut left: Vec<Point> = Vec::new();
    let mut right: Vec<Point> = Vec::new();

    // Start from the average pressure of the first points, so the stroke does not open
    // with a blob or a hairline.
    let mut prev_pressure = sps.iter().take(10).fold(sps[0].pressure, |acc, sp| {
        let mut pressure = sp.pressure;
        if options.simulate_pressure {
            let speed = (sp.distance / size).min(1.0);
            let rate = (1.0 - speed).min(1.0);
            pressure = (acc + (rate - acc) * (speed * RATE_OF_PRESSURE_CHANGE)).min(1.0);
        }
        (acc + pressure) / 2.0
    });

    let mut radius = radius_for(size, options.thinning, sps[sps.len() - 1].pressure);
    let mut first_radius: Option<f64> = None;
    let mut prev_vector = sps[0].vector;
    let mut pl = sps[0].point;
    let mut pr = pl;
    let mut prev_sharp = false;

    for index in 0..sps.len() {
        let sp = &sps[index];
        let is_last = index == sps.len() - 1;
        // Points very near the end make the end cap noisy.
        if !is_last && total - sp.running < 3.0 {
            continue;
        }
        let mut pressure = sp.pressure;
        if options.thinning != 0.0 {
            if options.simulate_pressure {
                let speed = (sp.distance / size).min(1.0);
                let rate = (1.0 - speed).min(1.0);
                pressure = (prev_pressure
                    + (rate - prev_pressure) * (speed * RATE_OF_PRESSURE_CHANGE))
                    .min(1.0);
            }
            radius = radius_for(size, options.thinning, pressure);
        } else {
            radius = size / 2.0;
        }
        radius = radius.max(0.01);
        first_radius.get_or_insert(radius);

        let next_vector = if is_last {
            sp.vector
        } else {
            sps[index + 1].vector
        };
        let next_dot = if is_last {
            1.0
        } else {
            sp.vector.dot(next_vector)
        };
        let prev_dot = sp.vector.dot(prev_vector);
        let sharp = prev_dot < 0.0 && !prev_sharp;
        let next_sharp = next_dot < 0.0;

        if sharp || next_sharp {
            // Draw a cap around a sharp corner, so the outline does not fold over itself.
            let offset = perpendicular(prev_vector) * radius;
            let steps = 13;
            for step in 0..=steps {
                let t = step as f64 / steps as f64;
                pl = rotate_around(sp.point - offset, sp.point, FIXED_PI * t);
                left.push(pl);
                pr = rotate_around(sp.point + offset, sp.point, FIXED_PI * -t);
                right.push(pr);
            }
            if next_sharp {
                prev_sharp = true;
            }
            continue;
        }
        prev_sharp = false;

        if is_last {
            let offset = perpendicular(sp.vector) * radius;
            left.push(sp.point - offset);
            right.push(sp.point + offset);
            continue;
        }

        let blended = next_vector.lerp(sp.vector, next_dot);
        let offset = perpendicular(blended) * radius;
        let tl = sp.point - offset;
        if index <= 1 || pl.distance_squared(tl) > min_distance {
            left.push(tl);
            pl = tl;
        }
        let tr = sp.point + offset;
        if index <= 1 || pr.distance_squared(tr) > min_distance {
            right.push(tr);
            pr = tr;
        }
        prev_pressure = pressure;
        prev_vector = sp.vector;
    }

    let first_point = sps[0].point;
    let last_sp = &sps[sps.len() - 1];
    let last_point = last_sp.point;

    // A very short stroke is a dot.
    if left.len() < 2 || right.len() < 2 || total < 1.0 {
        let r = first_radius.unwrap_or(radius).max(size / 2.5);
        let start = first_point + Vec2::new(r, 0.0);
        return (0..=24)
            .map(|step| rotate_around(start, first_point, 2.0 * PI * step as f64 / 24.0))
            .collect();
    }

    let mut outline = left;
    let start_cap = right[0];
    outline.reserve(28 + right.len() + 13);
    let direction = perpendicular(-last_sp.vector);
    let start = last_point + direction * radius;
    for step in 1..29 {
        let t = step as f64 / 29.0;
        outline.push(rotate_around(start, last_point, FIXED_PI * 3.0 * t));
    }
    outline.extend(right.into_iter().rev());
    for step in 1..=13 {
        let t = step as f64 / 13.0;
        outline.push(rotate_around(start_cap, first_point, FIXED_PI * t));
    }
    outline
}

/// A closed path that passes smoothly through the midpoints of `points`.
pub fn closed_smooth_path(points: &[Point]) -> BezPath {
    let count = points.len();
    if count < 3 {
        return BezPath::new();
    }
    let mut path = BezPath::with_capacity(count + 2);
    let last = points[count - 1];
    let start = last.midpoint(points[0]);
    path.move_to(start);
    for &[a, b] in points.array_windows() {
        path.quad_to(a, a.midpoint(b));
    }
    path.quad_to(last, start);
    path.close_path();
    path
}

/// An open path that passes smoothly near `points` and ends exactly on the last one.
pub fn open_smooth_path(points: &[Point]) -> BezPath {
    let mut path = BezPath::new();
    let Some(first) = points.first() else {
        return path;
    };
    path.move_to(*first);
    match points.len() {
        1 => path.line_to(*first + Vec2::new(0.01, 0.0)),
        2 => path.line_to(points[1]),
        count => {
            for index in 1..count - 1 {
                path.quad_to(points[index], points[index].midpoint(points[index + 1]));
            }
            path.line_to(points[count - 1]);
        }
    }
    path
}

/// The filled path of a freehand stroke.
pub fn stroke_path(points: &[InkPoint], options: &StrokeOptions) -> BezPath {
    closed_smooth_path(&stroke_outline(points, options))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Shape as _;

    fn options() -> StrokeOptions {
        StrokeOptions {
            size: 8.0,
            thinning: 0.5,
            smoothing: 0.5,
            streamline: 0.5,
            simulate_pressure: true,
            complete: true,
        }
    }

    #[test]
    fn a_single_point_is_a_dot() {
        let path = stroke_path(&[InkPoint::new(10.0, 10.0)], &options());
        let bounds = path.bounding_box();
        assert!(bounds.width() > 4.0 && bounds.width() < 20.0);
        assert!(bounds.contains(Point::new(10.0, 10.0)));
    }

    #[test]
    fn a_line_has_the_width_of_the_stroke() {
        let points: Vec<InkPoint> = (0..50)
            .map(|i| InkPoint::new(i as f64 * 4.0, 0.0))
            .collect();
        let bounds = stroke_path(&points, &options()).bounding_box();
        assert!(bounds.width() > 190.0);
        assert!(
            bounds.height() > 3.0 && bounds.height() < 17.0,
            "{bounds:?}"
        );
    }
}
