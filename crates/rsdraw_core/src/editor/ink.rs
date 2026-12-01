// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Geometry shared by painting and hit testing finished ink.

use std::sync::{Arc, Weak};

use kurbo::{Point, Rect, Vec2};

use crate::render::InkPaths;
use crate::shape::{Shape, ShapeId, ShapeKind};

pub(super) struct CachedInk {
    // A weak reference identifies the exact version across edits, reordering and undo.
    source: Weak<Shape>,
    pub(super) id: ShapeId,
    local_bounds: Rect,
    pub(super) page_bounds: Rect,
    pub(super) paths: InkPaths,
}

impl CachedInk {
    fn new(shape: &Arc<Shape>) -> Self {
        let local_bounds = shape.local_bounds();
        Self {
            source: Arc::downgrade(shape),
            id: shape.id,
            local_bounds,
            page_bounds: shape.local_bounds_to_page(local_bounds),
            paths: InkPaths::default(),
        }
    }

    /// Advance the cache index for every finished stroke, including culled ones.
    pub(super) fn for_shape<'a>(
        entries: &'a mut Vec<Self>,
        ink_index: &mut usize,
        shape: &Arc<Shape>,
    ) -> Option<&'a mut Self> {
        if !matches!(
            shape.kind,
            ShapeKind::Draw { complete: true, .. } | ShapeKind::Highlight { complete: true, .. }
        ) {
            return None;
        }
        let index = *ink_index;
        *ink_index += 1;
        if entries.len() == index {
            entries.push(Self::new(shape));
        } else if entries[index].source.as_ptr() != Arc::as_ptr(shape) {
            entries[index] = Self::new(shape);
        }
        Some(&mut entries[index])
    }

    pub(super) fn first_hit(
        &mut self,
        shape: &Shape,
        samples: &[Point],
        sweep: Rect,
        margin: f64,
    ) -> Option<usize> {
        let reach = shape.stroke_width() / 2.0 + margin;
        let bounds = self.local_bounds.inflate(reach, reach);
        let local_sweep = if shape.rotation == 0.0 {
            sweep - Vec2::new(shape.x, shape.y)
        } else {
            shape.transform().inverse().transform_rect_bbox(sweep)
        };
        if !bounds.overlaps(local_sweep) {
            return None;
        }
        samples.iter().position(|&point| {
            let local = shape.to_local(point);
            bounds.contains(local) && self.paths.hits_ink(shape, local, reach)
        })
    }
}
