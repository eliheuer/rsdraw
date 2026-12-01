// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The selection frame, its handles, and hit testing.

use std::collections::HashSet;
use std::sync::Arc;

use kurbo::{Affine, Point, Rect, Vec2};

use super::ink::CachedInk;
use super::input::Interaction;
use super::{Editor, id_membership};
use crate::label::{FRAME_HEADING_HEIGHT, label_box};
use crate::shape::{ArrowBody, Hit, Shape, ShapeId, ShapeKind, bounds_of};
use crate::text::TextEngine;

/// The rectangle around the selection. It is rotated when every selected shape has the
/// same rotation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectionFrame {
    /// The rectangle, in page space turned back by `rotation`.
    pub rect: Rect,
    /// The rotation of the frame around the page origin.
    pub rotation: f64,
}

impl SelectionFrame {
    /// The transform from frame space to page space.
    pub fn to_page(&self) -> Affine {
        Affine::rotate(self.rotation)
    }

    /// The center of the frame in page space.
    pub fn center(&self) -> Point {
        self.to_page() * self.rect.center()
    }

    /// The same frame turned by `delta` around its center.
    pub fn rotated(&self, delta: f64) -> Self {
        let center = self.center();
        let rotation = self.rotation + delta;
        let local_center = Affine::rotate(-rotation) * center;
        Self {
            rect: Rect::from_center_size(local_center, self.rect.size()),
            rotation,
        }
    }
}

/// A part of the selection that the pointer can drag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Handle {
    /// Resize from a corner or an edge. Each value is -1, 0 or 1: which side moves.
    Resize(i8, i8),
    /// Rotate, from just outside a corner.
    Rotate(i8, i8),
    /// The tail of an arrow.
    ArrowStart,
    /// The tip of an arrow.
    ArrowEnd,
    /// The middle of an arrow, which bends it.
    ArrowBend,
    /// A vertex of a line.
    LineVertex(usize),
}

/// Which handles a selection shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandleSet {
    /// Corners, edges and rotation.
    Full,
    /// Corners and rotation; the aspect ratio is locked.
    Corners,
    /// Rotation only.
    RotateOnly,
    /// The points of an arrow or a line.
    Points,
}

/// The radius, in screen pixels, within which the pointer grabs a handle.
const HANDLE_REACH: f64 = 8.0;

impl Editor {
    /// The frame around the selected shapes.
    pub fn selection_frame(&self) -> Option<SelectionFrame> {
        if let Interaction::Rotating { frame, delta, .. } = &self.interaction {
            return Some(frame.rotated(*delta));
        }
        let shapes = self.selected_shapes();
        let first = shapes.first()?;
        let rotation = if shapes
            .iter()
            .all(|s| (s.rotation - first.rotation).abs() < 1e-6)
        {
            first.rotation
        } else {
            0.0
        };
        let back = Affine::rotate(-rotation);
        let rect = bounds_of(
            shapes
                .iter()
                .flat_map(|s| s.page_corners())
                .map(|p| back * p),
        );
        Some(SelectionFrame { rect, rotation })
    }

    /// Which handles the selection shows.
    pub fn handle_set(&self) -> HandleSet {
        let shapes = self.selected_shapes();
        if let [only] = shapes.as_slice() {
            return match only.kind {
                ShapeKind::Arrow { .. } | ShapeKind::Line { .. } => HandleSet::Points,
                ShapeKind::Note { .. } => HandleSet::RotateOnly,
                ShapeKind::Text { .. } => HandleSet::Corners,
                _ => HandleSet::Full,
            };
        }
        if shapes
            .iter()
            .any(|s| matches!(s.kind, ShapeKind::Text { .. }))
        {
            HandleSet::Corners
        } else {
            HandleSet::Full
        }
    }

    /// The page positions of the point handles of the single selected arrow or line.
    pub fn point_handles(&self) -> Vec<(Handle, Point)> {
        let shapes = self.selected_shapes();
        let [shape] = shapes.as_slice() else {
            return Vec::new();
        };
        let transform = shape.transform();
        match &shape.kind {
            ShapeKind::Arrow {
                start, end, bend, ..
            } => {
                let body = ArrowBody::new(*start, *end, *bend);
                vec![
                    (Handle::ArrowStart, transform * *start),
                    (Handle::ArrowBend, transform * body.point_at(0.5)),
                    (Handle::ArrowEnd, transform * *end),
                ]
            }
            ShapeKind::Line { points } => points
                .iter()
                .enumerate()
                .map(|(index, p)| (Handle::LineVertex(index), transform * *p))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The handle under a page point.
    pub fn handle_at(&self, page: Point) -> Option<Handle> {
        if self.selection.is_empty() || self.editing.is_some() {
            return None;
        }
        let reach = HANDLE_REACH / self.camera().zoom;
        let set = self.handle_set();
        if set == HandleSet::Points {
            // The ends win over the middle when an arrow is short.
            let handles = self.point_handles();
            return handles
                .iter()
                .filter(|(handle, _)| *handle != Handle::ArrowBend)
                .chain(
                    handles
                        .iter()
                        .filter(|(handle, _)| *handle == Handle::ArrowBend),
                )
                .find(|(_, at)| at.distance(page) <= reach)
                .map(|(handle, _)| *handle);
        }
        let frame = self.selection_frame()?;
        let q = Affine::rotate(-frame.rotation) * page;
        let rect = frame.rect;
        let corners = [(-1_i8, -1_i8), (1, -1), (1, 1), (-1, 1)];
        let corner_point = |(hx, hy): (i8, i8)| {
            Point::new(
                if hx < 0 { rect.x0 } else { rect.x1 },
                if hy < 0 { rect.y0 } else { rect.y1 },
            )
        };
        if set != HandleSet::RotateOnly {
            for corner in corners {
                if corner_point(corner).distance(q) <= reach {
                    return Some(Handle::Resize(corner.0, corner.1));
                }
            }
        }
        if !rect.contains(q) {
            for corner in corners {
                if corner_point(corner).distance(q) <= reach * 3.0 {
                    return Some(Handle::Rotate(corner.0, corner.1));
                }
            }
        }
        if set == HandleSet::Full {
            let inside_x = q.x > rect.x0 && q.x < rect.x1;
            let inside_y = q.y > rect.y0 && q.y < rect.y1;
            let edge = reach * 0.75;
            if inside_x && (q.y - rect.y0).abs() <= edge {
                return Some(Handle::Resize(0, -1));
            }
            if inside_x && (q.y - rect.y1).abs() <= edge {
                return Some(Handle::Resize(0, 1));
            }
            if inside_y && (q.x - rect.x0).abs() <= edge {
                return Some(Handle::Resize(-1, 0));
            }
            if inside_y && (q.x - rect.x1).abs() <= edge {
                return Some(Handle::Resize(1, 0));
            }
        }
        None
    }

    /// True when the page point is inside the frame of a selection.
    pub fn in_selection_frame(&self, page: Point) -> bool {
        self.selection_frame()
            .is_some_and(|frame| frame.rect.contains(Affine::rotate(-frame.rotation) * page))
    }

    fn hit_shape(shape: &Shape, page: Point, margin: f64, text: &mut TextEngine) -> Option<Hit> {
        let local = shape.to_local(page);
        if let Some(hit) = shape.hit_test(local, margin) {
            return Some(hit);
        }
        // The heading of a frame and the label of an arrow lie outside the outline.
        if matches!(
            shape.kind,
            ShapeKind::Frame { .. } | ShapeKind::Arrow { .. }
        ) && shape.text().is_some_and(|t| !t.is_empty())
            && let Some(label) = label_box(shape, text)
        {
            let mut rect = Rect::from_origin_size(label.origin, label.size);
            if matches!(shape.kind, ShapeKind::Frame { .. }) {
                rect = rect.union(Rect::new(0.0, -FRAME_HEADING_HEIGHT, label.size.width, 0.0));
            }
            if rect.inflate(margin, margin).contains(local) {
                return Some(Hit::Solid);
            }
        }
        None
    }

    /// The front shape under a page point.
    ///
    /// Paint wins over emptiness: a filled shape or a stroke is chosen before a hollow
    /// shape that merely contains the point, and among hollow shapes the smallest wins.
    pub fn shape_at(&mut self, page: Point) -> Option<(ShapeId, Hit)> {
        let margin = 4.0 / self.camera().zoom;
        let shapes = &self.document.pages[self.page].shapes;
        let mut hollow: Option<(ShapeId, f64)> = None;
        for shape in shapes.iter().rev() {
            match Self::hit_shape(shape, page, margin, &mut self.text) {
                Some(Hit::Solid) => return Some((shape.id, Hit::Solid)),
                Some(Hit::Hollow) => {
                    let area = shape.local_bounds().area();
                    if hollow.is_none_or(|(_, smallest)| area < smallest) {
                        hollow = Some((shape.id, area));
                    }
                }
                None => {}
            }
        }
        hollow.map(|(id, _)| (id, Hit::Hollow))
    }

    pub(super) fn erase_at(&mut self, from: Point, to: Point) {
        let margin = 5.0 / self.camera().zoom;
        let steps = ((from.distance(to) / (margin * 0.75)).ceil() as usize).clamp(1, 64);
        let last = if from == to { 0 } else { steps };
        let samples: Vec<_> = (0..=last)
            .map(|step| from.lerp(to, step as f64 / steps as f64))
            .collect();
        let sweep = Rect::from_points(samples[0], samples[last]);
        let already_marked = id_membership(&self.erasing);
        let mut hits = Vec::new();
        let mut ink_index = 0;
        for shape in &self.document.pages[self.page].shapes {
            let ink = CachedInk::for_shape(&mut self.ink_cache, &mut ink_index, shape);
            if already_marked(shape.id) {
                continue;
            }
            let first = match ink {
                Some(ink) => ink.first_hit(shape, &samples, sweep, margin),
                None => samples.iter().position(|&point| {
                    Self::hit_shape(shape, point, margin, &mut self.text) == Some(Hit::Solid)
                }),
            };
            if let Some(sample) = first {
                hits.push((sample, shape.id));
            }
        }
        self.ink_cache.truncate(ink_index);
        drop(already_marked);

        // Mark in pointer order, keeping page order for shapes hit by the same sample.
        hits.sort_by_key(|&(sample, _)| sample);
        let mut seen = HashSet::new();
        self.erasing.extend(
            hits.into_iter()
                .map(|(_, id)| id)
                .filter(|id| seen.insert(*id)),
        );
    }

    /// Resize `initial` shapes: the frame point `anchor` stays, and the frame scales by
    /// `scale` around it.
    pub(crate) fn resize_shapes(
        &mut self,
        initial: &[(usize, Arc<Shape>)],
        frame: &SelectionFrame,
        anchor: Point,
        scale: Vec2,
    ) {
        let in_frame = Affine::translate(anchor.to_vec2())
            * Affine::scale_non_uniform(scale.x, scale.y)
            * Affine::translate(-anchor.to_vec2());
        let in_page = frame.to_page() * in_frame * frame.to_page().inverse();
        for (index, original) in initial {
            let transform = original.transform();
            let local = transform.inverse() * in_page * transform;
            let c = local.as_coeffs();
            let mut shape = (**original).clone();
            if c[1].abs() < 1e-6 && c[2].abs() < 1e-6 {
                shape.apply_local_affine(local);
            } else {
                // The shape is turned against the frame, so a stretch would shear it.
                // Scale it evenly and move its center instead.
                let even = (scale.x * scale.y).abs().sqrt();
                let center = original.local_bounds().center();
                shape.apply_local_affine(
                    Affine::translate(center.to_vec2())
                        * Affine::scale(even)
                        * Affine::translate(-center.to_vec2()),
                );
                let wanted = in_page * original.page_center();
                let shift = wanted - shape.page_center();
                shape.x += shift.x;
                shape.y += shift.y;
            }
            self.update_with_hint(original.id, Some(*index), |target| *target = shape);
        }
    }
}
