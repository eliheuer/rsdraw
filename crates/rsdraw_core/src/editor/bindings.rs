// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

use kurbo::{Line, Point};

use super::Editor;
use crate::document::{ArrowBinding, Page};
use crate::shape::{Shape, ShapeId, ShapeKind};

fn accepts_binding(shape: &Shape) -> bool {
    matches!(
        shape.kind,
        ShapeKind::Geo { .. }
            | ShapeKind::Note { .. }
            | ShapeKind::Text { .. }
            | ShapeKind::Frame { .. }
    )
}

impl Page {
    fn resolve_arrow(&mut self, id: ShapeId) {
        let Some(arrow) = self.get(id) else {
            return;
        };
        let ShapeKind::Arrow { start, end, .. } = arrow.kind else {
            return;
        };
        let transform = arrow.transform();
        let mut anchors = [transform * start, transform * end];
        let mut targets = [None, None];
        for binding in self.bindings.iter().filter(|b| b.arrow == id) {
            if let Some(target) = self.get(binding.target).filter(|s| accepts_binding(s)) {
                let bounds = target.local_bounds();
                let local = Point::new(
                    bounds.x0 + bounds.width() * binding.anchor.x,
                    bounds.y0 + bounds.height() * binding.anchor.y,
                );
                let i = usize::from(binding.end);
                anchors[i] = target.transform() * local;
                targets[i] = Some((target, local));
            }
        }
        let mut points = [start, end];
        for (i, target) in targets.into_iter().enumerate() {
            if let Some((target, local)) = target {
                let direction = target.to_local(anchors[1 - i]) - local;
                let bounds = target.local_bounds();
                let length = bounds.width().hypot(bounds.height()) * 2.0;
                let mut point = local;
                if direction.hypot() > 1e-8 {
                    let ray = Line::new(local, local + direction.normalize() * length);
                    if let Some(t) = target
                        .outline_path()
                        .segments()
                        .flat_map(|seg| seg.intersect_line(ray))
                        .map(|hit| hit.line_t)
                        .min_by(f64::total_cmp)
                    {
                        point = local + (ray.p1 - ray.p0) * t;
                    }
                }
                points[i] = transform.inverse() * (target.transform() * point);
            }
        }
        if points != [start, end]
            && let Some(shape) = self.get_mut(id)
            && let ShapeKind::Arrow { start, end, .. } = &mut shape.kind
        {
            [*start, *end] = points;
        }
    }

    pub(super) fn sync_bindings(&mut self, changed: Option<ShapeId>) {
        if self.bindings.is_empty() {
            return;
        }
        let mut arrows: Vec<_> = self
            .bindings
            .iter()
            .filter(|b| changed.is_none_or(|id| b.arrow == id || b.target == id))
            .map(|b| b.arrow)
            .collect();
        arrows.sort_unstable();
        arrows.dedup();
        for arrow in arrows {
            self.resolve_arrow(arrow);
        }
    }
}

impl Editor {
    /// Moving a connector by its body detaches the ends whose targets stay behind.
    pub(super) fn detach_stationary_targets(&mut self) {
        let page = &mut self.document.pages[self.page];
        if page.bindings.is_empty() {
            return;
        }
        let moving = super::id_membership(&self.selection);
        page.bindings
            .retain(|b| !moving(b.arrow) || moving(b.target));
    }

    pub(super) fn bind_endpoint(&mut self, arrow: ShapeId, end: bool, point: Point) {
        let margin = 4.0 / self.camera().zoom;
        let binding = self.current_page().shapes.iter().rev().find_map(|s| {
            if !accepts_binding(s) {
                return None;
            }
            let local = s.to_local(point);
            s.hit_test(local, margin)?;
            let bounds = s.local_bounds();
            let anchor = Point::new(
                ((local.x - bounds.x0) / bounds.width()).clamp(0., 1.),
                ((local.y - bounds.y0) / bounds.height()).clamp(0., 1.),
            );
            Some(ArrowBinding {
                arrow,
                end,
                target: s.id,
                anchor,
            })
        });
        let page = self.page_mut();
        page.bindings
            .retain(|b| !(b.arrow == arrow && b.end == end));
        page.bindings.extend(binding);
        page.sync_bindings(Some(arrow));
    }
}
