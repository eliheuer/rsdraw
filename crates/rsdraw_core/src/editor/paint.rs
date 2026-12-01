// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Painting the canvas: the background, the shapes and the overlays of the tools.

use imaging::record::Scene;
use imaging::render::{ImageRenderer as _, RenderSource};
use imaging::{PaintSink, Painter};
use kurbo::{Affine, BezPath, Cap, Circle, Join, Line, Point, Rect, Shape as _, Size, Stroke};
use peniko::Color;

use super::ink::CachedInk;
use super::input::{Interaction, LASER_LIFETIME};
use super::select::HandleSet;
use super::{Editor, Tool, id_membership};
use crate::camera::Camera;
use crate::render::{InkPaths, PaintOptions, paint_shape, paint_shape_with_ink};
use crate::shape::ShapeKind;
use crate::style::with_opacity;
use crate::text::draw_layout;

/// The opacity of a shape that the eraser has marked.
const ERASING_OPACITY: f64 = 0.32;
/// The side of a corner handle in screen pixels.
const HANDLE_SIZE: f64 = 8.0;

impl Editor {
    /// Paint the canvas into `painter`, at the size of [`Editor::viewport`].
    pub fn paint<S: PaintSink + ?Sized>(&mut self, painter: &mut Painter<'_, S>) {
        self.paint_page(painter, self.camera(), self.viewport);
        self.paint_overlays(painter);
    }

    /// Paint the document plane, including the grid, for a given camera and viewport.
    pub fn paint_page<S: PaintSink + ?Sized>(
        &mut self,
        painter: &mut Painter<'_, S>,
        camera: Camera,
        viewport: Size,
    ) {
        painter.fill_rect(viewport.to_rect(), self.theme.background);
        if self.show_grid {
            self.paint_grid(painter, &camera, viewport);
        }
        self.paint_shapes(painter, camera.transform(), camera.visible(viewport));
    }

    /// Paint all interactive overlays above the document plane.
    pub fn paint_overlays<S: PaintSink + ?Sized>(&mut self, painter: &mut Painter<'_, S>) {
        let camera = self.camera();
        let view = camera.transform();
        let zoom = camera.zoom;
        self.paint_text_edit(painter, view);

        let selection_color = self.theme.selection;
        let hairline = Stroke::new(1.5 / zoom).with_join(Join::Round);
        let quiet = matches!(
            self.interaction,
            Interaction::Drawing { .. } | Interaction::Creating { .. }
        );

        // The outline of the shape under the pointer.
        if let Some(shape) = self.hover.and_then(|id| self.shape(id))
            && !self.selection.contains(&shape.id)
            && matches!(self.interaction, Interaction::Idle)
        {
            painter
                .stroke(shape.outline_path(), &hairline, selection_color)
                .transform(view * shape.transform())
                .draw();
        }

        if self.tool == Tool::Select && !quiet && !self.selection.is_empty() {
            let selected = self.selected_shapes();
            if selected.len() <= 200 {
                for shape in &selected {
                    painter
                        .stroke(shape.outline_path(), &hairline, selection_color)
                        .transform(view * shape.transform())
                        .draw();
                }
            }
            let handle_set = self.handle_set();
            let moving = matches!(
                self.interaction,
                Interaction::Translating { .. } | Interaction::Rotating { .. }
            );
            if handle_set == HandleSet::Points {
                if self.editing.is_none() && !moving {
                    for (_, at) in self.point_handles() {
                        let dot = Circle::new(camera.to_screen(at), HANDLE_SIZE / 2.0);
                        painter.fill(dot.to_path(0.1), self.theme.background).draw();
                        painter
                            .stroke(dot.to_path(0.1), &Stroke::new(1.5), selection_color)
                            .draw();
                    }
                }
            } else if let Some(frame) = self.selection_frame() {
                let to_screen = view * frame.to_page();
                painter
                    .stroke(frame.rect, &hairline, selection_color)
                    .transform(to_screen)
                    .draw();
                let show_handles = self.editing.is_none()
                    && !moving
                    && handle_set != HandleSet::RotateOnly
                    && frame.rect.width().max(frame.rect.height()) * zoom > HANDLE_SIZE * 2.0;
                if show_handles {
                    let r = frame.rect;
                    for corner in [
                        Point::new(r.x0, r.y0),
                        Point::new(r.x1, r.y0),
                        Point::new(r.x1, r.y1),
                        Point::new(r.x0, r.y1),
                    ] {
                        let at = to_screen * corner;
                        let square = Rect::from_center_size(
                            Point::ZERO,
                            Size::new(HANDLE_SIZE, HANDLE_SIZE),
                        );
                        let place =
                            Affine::translate(at.to_vec2()) * Affine::rotate(frame.rotation);
                        painter
                            .fill(square, self.theme.background)
                            .transform(place)
                            .draw();
                        painter
                            .stroke(square, &Stroke::new(1.5), selection_color)
                            .transform(place)
                            .draw();
                    }
                }
            }
        }

        if let Some(brush) = self.brush {
            painter
                .fill(brush, self.theme.brush_fill)
                .transform(view)
                .draw();
            painter
                .stroke(brush, &Stroke::new(1.0 / zoom), self.theme.brush_stroke)
                .transform(view)
                .draw();
        }

        if self.laser.len() > 1 {
            let stroke = Stroke::new(4.0 / zoom).with_caps(Cap::Round);
            for pair in self.laser.windows(2) {
                let alpha = (1.0 - pair[1].age / LASER_LIFETIME).clamp(0.0, 1.0);
                painter
                    .stroke(
                        Line::new(pair[0].point, pair[1].point).to_path(0.1),
                        &stroke,
                        with_opacity(self.theme.laser, alpha),
                    )
                    .transform(view)
                    .draw();
            }
        }
    }

    /// Finished ink input points visible in the last page paint.
    pub fn visible_ink_points(&self) -> usize {
        self.visible_ink_points
    }

    fn paint_shapes<S: PaintSink + ?Sized>(
        &mut self,
        painter: &mut Painter<'_, S>,
        view: Affine,
        visible: Rect,
    ) {
        let erasing = id_membership(&self.erasing);
        let editing_id = self.editing.as_ref().map(|edit| edit.shape);
        let mut ink_index = 0;
        self.visible_ink_points = 0;
        for shape in &self.document.pages[self.page].shapes {
            let mut transient = InkPaths::default();
            let (bounds, paths) =
                match CachedInk::for_shape(&mut self.ink_cache, &mut ink_index, shape) {
                    Some(entry) => (entry.page_bounds, &mut entry.paths),
                    None => (shape.page_bounds(), &mut transient),
                };
            let reach = shape.stroke_width() + 32.0;
            if !visible.overlaps(bounds.inflate(reach, reach)) {
                // Keep only the inexpensive bounds when this stroke leaves the viewport.
                *paths = InkPaths::default();
                continue;
            }
            if let ShapeKind::Draw {
                points,
                complete: true,
                ..
            }
            | ShapeKind::Highlight {
                points,
                complete: true,
                ..
            } = &shape.kind
            {
                self.visible_ink_points += points.len();
            }
            let options = PaintOptions {
                view,
                opacity: if erasing(shape.id) {
                    ERASING_OPACITY
                } else {
                    1.0
                },
                skip_text: editing_id == Some(shape.id),
            };
            paint_shape_with_ink(painter, shape, &self.theme, &mut self.text, &options, paths);
        }
        self.ink_cache.truncate(ink_index);
    }

    fn paint_grid<S: PaintSink + ?Sized>(
        &self,
        painter: &mut Painter<'_, S>,
        camera: &Camera,
        viewport: Size,
    ) {
        // Dots on multiples of 8 page units; skip levels until the dots are at least
        // 14 screen pixels apart.
        let mut step = 8.0;
        while step * camera.zoom < 14.0 {
            step *= 2.0;
        }
        let visible = camera.visible(viewport);
        let radius = 1.0 / camera.zoom;
        let mut dots = BezPath::new();
        let mut y = (visible.y0 / step).floor() * step;
        while y <= visible.y1 {
            let mut x = (visible.x0 / step).floor() * step;
            while x <= visible.x1 {
                dots.extend(
                    Rect::new(x - radius, y - radius, x + radius, y + radius).path_elements(0.1),
                );
                x += step;
            }
            y += step;
        }
        painter
            .fill(&dots, self.theme.grid)
            .transform(camera.transform())
            .draw();
    }

    fn paint_text_edit<S: PaintSink + ?Sized>(
        &mut self,
        painter: &mut Painter<'_, S>,
        view: Affine,
    ) {
        let Some(label) = self.edit_label() else {
            return;
        };
        let Some(id) = self.editing.as_ref().map(|edit| edit.shape) else {
            return;
        };
        let Some(shape) = self.document.pages[self.page].get(id) else {
            return;
        };
        let ink = match shape.kind {
            ShapeKind::Note { .. } if !self.theme.dark => Color::from_rgb8(0x1d, 0x1d, 0x1d),
            ShapeKind::Note { .. } => self.theme.text,
            ShapeKind::Frame { .. } => self.theme.frame_heading,
            _ => self.theme.color(shape.style.color).solid,
        };
        let transform = view * shape.transform() * Affine::translate(label.origin.to_vec2());
        let selection_color = with_opacity(self.theme.selection, 0.3);
        let caret_color = self.theme.text;
        let Some(edit) = &mut self.editing else {
            return;
        };
        edit.editor
            .refresh_layout(&mut self.text.font_cx, &mut self.text.layout_cx);
        for (rect, _) in edit.editor.selection_geometry() {
            painter
                .fill(
                    Rect::new(rect.x0, rect.y0, rect.x1, rect.y1),
                    selection_color,
                )
                .transform(transform)
                .draw();
        }
        if let Some(layout) = edit.editor.try_layout() {
            draw_layout(painter, layout, transform, ink);
        }
        if edit.caret_visible()
            && let Some(caret) = edit.editor.cursor_geometry(1.5)
        {
            painter
                .fill(
                    Rect::new(caret.x0, caret.y0, caret.x1, caret.y1),
                    caret_color,
                )
                .transform(transform)
                .draw();
        }
    }

    /// Render the canvas, as [`Editor::paint`] draws it, to an image.
    pub fn render_image(&mut self, scale: f64) -> image::RgbaImage {
        let mut scene = Scene::new();
        self.paint(&mut Painter::new(&mut scene));
        rasterize_scaled(
            &scene,
            scale,
            (self.viewport.width * scale).ceil() as u32,
            (self.viewport.height * scale).ceil() as u32,
        )
    }

    /// Render the selected shapes, or the whole page when nothing is selected, to an
    /// image with a margin and without the overlays of the tools.
    pub fn export_image(&mut self, scale: f64) -> Option<image::RgbaImage> {
        let is_selected = id_membership(&self.selection);
        let shapes = self.document.pages[self.page]
            .shapes
            .iter()
            .filter(|s| self.selection.is_empty() || is_selected(s.id));
        let margin = 32.0;
        let bounds = shapes
            .clone()
            .map(|s| {
                let reach = s.stroke_width();
                s.page_bounds().inflate(reach, reach)
            })
            .reduce(|bounds, next| bounds.union(next))?
            .inflate(margin, margin);
        let view = Affine::scale(scale) * Affine::translate(-bounds.origin().to_vec2());
        let mut paint = |sink: &mut dyn PaintSink| {
            let mut painter = Painter::new(sink);
            painter.fill_rect(
                Rect::new(0.0, 0.0, bounds.width() * scale, bounds.height() * scale),
                self.theme.background,
            );
            let options = PaintOptions {
                view,
                opacity: 1.0,
                skip_text: false,
            };
            for shape in shapes.clone() {
                paint_shape(&mut painter, shape, &self.theme, &mut self.text, &options);
            }
        };
        Some(rasterize_source(
            &mut paint,
            (bounds.width() * scale).ceil() as u32,
            (bounds.height() * scale).ceil() as u32,
        ))
    }
}

/// Rasterize a recorded scene on the CPU.
pub fn rasterize(scene: &mut Scene, width: u32, height: u32) -> image::RgbaImage {
    rasterize_source(scene, width, height)
}

/// Scale a recorded scene directly into a CPU-rendered image.
pub fn rasterize_scaled(scene: &Scene, scale: f64, width: u32, height: u32) -> image::RgbaImage {
    let mut paint = |sink: &mut dyn PaintSink| {
        imaging::record::replay_transformed(scene, sink, Affine::scale(scale));
    };
    rasterize_source(&mut paint, width, height)
}

fn rasterize_source(source: &mut dyn RenderSource, width: u32, height: u32) -> image::RgbaImage {
    let (width, height) = (width.clamp(1, 16384), height.clamp(1, 16384));
    let mut renderer = imaging_vello_cpu::VelloCpuRenderer::new(width as u16, height as u16);
    let rendered = renderer
        .render_source(source, width, height)
        .expect("the CPU renderer accepts every recorded scene");
    image::RgbaImage::from_vec(rendered.width, rendered.height, rendered.data)
        .expect("the renderer returns a buffer of the requested size")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::freehand::InkPoint;

    fn record(editor: &mut Editor) -> Scene {
        let mut scene = Scene::new();
        editor.paint(&mut Painter::new(&mut scene));
        scene
    }

    #[test]
    fn ink_cache_follows_shape_edits_culling_and_undo() {
        let mut editor = Editor::new();
        let stroke = editor.make_shape(
            Point::new(40.0, 40.0),
            ShapeKind::Draw {
                points: vec![InkPoint::new(0.0, 0.0), InkPoint::new(50.0, 10.0)],
                complete: true,
                closed: false,
            },
        );
        let id = editor.add_shape(stroke);
        let original = record(&mut editor);
        assert_eq!(editor.visible_ink_points(), 2);
        assert_eq!(record(&mut editor), original);
        editor.mark();
        let shape = editor.document.pages[0].get_mut(id).unwrap();
        if let ShapeKind::Draw { points, .. } = &mut shape.kind {
            points.push(InkPoint::new(90.0, 0.0));
        }
        let edited = record(&mut editor);
        assert_ne!(edited, original);
        assert_eq!(editor.visible_ink_points(), 3);
        editor.camera_mut().origin.x = 3000.0;
        assert_eq!(record(&mut editor).commands().len(), 1);
        assert_eq!(editor.visible_ink_points(), 0);
        editor.camera_mut().origin.x = 0.0;
        assert_eq!(record(&mut editor), edited);
        editor.undo();
        assert_eq!(record(&mut editor), original);
        assert_eq!(editor.visible_ink_points(), 2);
    }
}
