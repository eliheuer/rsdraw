// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pointer and keyboard input, and what each tool does with it.

use std::collections::HashSet;
use std::sync::Arc;

use kurbo::{Affine, Point, Rect, Vec2};

use super::select::{Handle, HandleSet, SelectionFrame};
use super::{Editor, LaserPoint, Modifiers, Tool};
use crate::freehand::InkPoint;
use crate::geo::GeoKind;
use crate::shape::{Hit, NOTE_SIZE, Shape, ShapeId, ShapeKind};

/// A key, as far as the editor tells keys apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// A character key, in lower case when a letter.
    Char(char),
    /// The space bar.
    Space,
    /// Escape.
    Escape,
    /// Return or Enter.
    Enter,
    /// Backspace.
    Backspace,
    /// Forward delete.
    Delete,
    /// Tab.
    Tab,
    /// Left arrow.
    Left,
    /// Right arrow.
    Right,
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// Home.
    Home,
    /// End.
    End,
}

/// A pointer button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    /// The left mouse button, a touch or a pen tip.
    Primary,
    /// The right mouse button.
    Secondary,
    /// The middle mouse button.
    Middle,
}

/// The pointer shape that the host should show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    /// The arrow.
    Default,
    /// A cross, for the drawing tools.
    Cross,
    /// An open hand.
    Grab,
    /// A closed hand.
    Grabbing,
    /// A text caret.
    Text,
    /// Four arrows, over a shape that can be moved.
    Move,
    /// A horizontal resize arrow.
    ResizeEw,
    /// A vertical resize arrow.
    ResizeNs,
    /// A diagonal resize arrow, top left to bottom right.
    ResizeNwse,
    /// A diagonal resize arrow, top right to bottom left.
    ResizeNesw,
    /// A rotation cursor.
    Rotate,
}

/// The original drawing-order indices and shapes shared across moves of one drag.
pub(super) type DragShapes = Arc<[(usize, Arc<Shape>)]>;

/// The gesture in progress.
#[derive(Clone, Debug)]
pub(crate) enum Interaction {
    Idle,
    /// Dragging the view.
    Panning {
        last: Point,
    },
    /// The button is down on empty canvas or inside a hollow shape. A drag becomes a
    /// brush; a release selects `select_on_up`.
    PointingCanvas {
        start: Point,
        select_on_up: Option<ShapeId>,
    },
    /// Dragging the selection brush.
    Brushing {
        start: Point,
        initial: Arc<[ShapeId]>,
    },
    /// The button is down on a shape. A drag moves the selection.
    PointingShape {
        start: Point,
        id: ShapeId,
        /// The shape was selected before the press, so a release may narrow or toggle.
        was_selected: bool,
    },
    /// Moving the selection.
    Translating {
        start: Point,
        initial: DragShapes,
    },
    /// Resizing the selection.
    Resizing {
        handle: (i8, i8),
        initial: DragShapes,
        frame: SelectionFrame,
    },
    /// Rotating the selection.
    Rotating {
        frame: SelectionFrame,
        start_angle: f64,
        delta: f64,
        initial: DragShapes,
    },
    /// Dragging a point of an arrow or a line.
    DraggingPoint {
        handle: Handle,
        id: ShapeId,
    },
    /// Drawing a freehand or highlighter stroke.
    Drawing {
        id: ShapeId,
    },
    /// Dragging out a new shape.
    Creating {
        id: ShapeId,
        start: Point,
        dragged: bool,
    },
    /// Erasing.
    Erasing {
        last: Point,
    },
    /// Pointing with the laser.
    Lasering,
    /// Dragging a text selection.
    SelectingText,
}

/// The pointer must move this many screen pixels before a press becomes a drag.
const DRAG_THRESHOLD: f64 = 4.0;
/// Seconds that a laser point stays visible.
pub(crate) const LASER_LIFETIME: f64 = 1.2;

fn snap_angle(vector: Vec2) -> Vec2 {
    let step = std::f64::consts::PI / 12.0;
    let angle = (vector.atan2() / step).round() * step;
    Vec2::from_angle(angle) * vector.hypot()
}

impl Editor {
    fn page_point(&self, screen: Point) -> Point {
        self.camera().to_page(screen)
    }

    /// Stop the gesture in progress without finishing it.
    pub fn cancel_interaction(&mut self) {
        let interaction = std::mem::replace(&mut self.interaction, Interaction::Idle);
        self.brush = None;
        self.erasing.clear();
        // Each gesture that edits shapes began with a mark, so going back to the mark
        // restores the document.
        let edits = matches!(
            interaction,
            Interaction::Translating { .. }
                | Interaction::Resizing { .. }
                | Interaction::Rotating { .. }
                | Interaction::DraggingPoint { .. }
                | Interaction::Drawing { .. }
                | Interaction::Creating { .. }
        );
        if edits && self.history.revert(&mut self.document, &mut self.page) {
            self.retain_live_selection();
        }
    }

    /// True while a gesture that changes or selects shapes is in progress.
    pub fn is_interacting(&self) -> bool {
        !matches!(self.interaction, Interaction::Idle)
    }

    /// True while a pointer gesture is marking shapes for erasure.
    pub fn is_erasing(&self) -> bool {
        matches!(self.interaction, Interaction::Erasing { .. })
    }

    fn finish_shape_tool(&mut self, id: ShapeId) {
        self.commit();
        if !self.tool_locked {
            self.tool = Tool::Select;
            self.selection = vec![id];
        }
    }

    // --- Pointer ---

    /// A pointer button went down at a screen position. `clicks` counts rapid presses.
    pub fn pointer_down(
        &mut self,
        screen: Point,
        button: PointerButton,
        mods: Modifiers,
        clicks: u8,
    ) {
        self.pointer = screen;
        self.modifiers = mods;
        let page = self.page_point(screen);
        if button == PointerButton::Middle
            || (button == PointerButton::Primary && (self.space_held || self.tool == Tool::Hand))
        {
            self.interaction = Interaction::Panning { last: screen };
            return;
        }
        if button != PointerButton::Primary {
            return;
        }
        if let Some(edit) = &self.editing {
            let id = edit.shape;
            let inside = self.shape(id).is_some_and(|shape| {
                let local = shape.to_local(page);
                shape.local_bounds().inflate(8.0, 8.0).contains(local)
            }) || self.edit_label().is_some_and(|label| {
                self.shape(id).is_some_and(|shape| {
                    let local = shape.to_local(page);
                    Rect::from_origin_size(label.origin, label.size)
                        .inflate(8.0, 8.0)
                        .contains(local)
                })
            });
            if inside {
                self.edit_pointer(page, mods.shift, clicks);
                self.interaction = Interaction::SelectingText;
                return;
            }
            self.end_editing();
            // A click on empty canvas only finishes the edit.
            if self.tool == Tool::Select && self.shape_at(page).is_none() {
                self.selection.clear();
                return;
            }
        }
        match self.tool {
            Tool::Select => self.select_down(page, screen, mods, clicks),
            Tool::Hand => {}
            Tool::Draw | Tool::Highlight => {
                self.mark();
                let points = vec![InkPoint::new(0.0, 0.0)];
                let kind = if self.tool == Tool::Draw {
                    ShapeKind::Draw {
                        points,
                        closed: false,
                        complete: false,
                    }
                } else {
                    ShapeKind::Highlight {
                        points,
                        complete: false,
                    }
                };
                let shape = self.make_shape(page, kind);
                let id = self.add_shape(shape);
                self.selection.clear();
                self.interaction = Interaction::Drawing { id };
            }
            Tool::Eraser => {
                self.interaction = Interaction::Erasing { last: page };
                self.erase_at(page, page);
            }
            Tool::Laser => {
                self.interaction = Interaction::Lasering;
                self.laser.push(LaserPoint {
                    point: page,
                    age: 0.0,
                });
            }
            Tool::Geo(geo) => {
                self.mark();
                let shape = self.make_shape(
                    page,
                    ShapeKind::Geo {
                        geo,
                        w: 1.0,
                        h: 1.0,
                        text: String::new(),
                    },
                );
                let id = self.add_shape(shape);
                self.interaction = Interaction::Creating {
                    id,
                    start: page,
                    dragged: false,
                };
            }
            Tool::Frame => {
                self.mark();
                let mut shape = self.make_shape(
                    page,
                    ShapeKind::Frame {
                        w: 1.0,
                        h: 1.0,
                        name: "Frame".into(),
                    },
                );
                shape.style.opacity = 1.0;
                let id = self.add_shape(shape);
                self.interaction = Interaction::Creating {
                    id,
                    start: page,
                    dragged: false,
                };
            }
            Tool::Arrow => {
                self.mark();
                let (head_start, head_end) = self.arrow_heads;
                let shape = self.make_shape(
                    page,
                    ShapeKind::Arrow {
                        start: Point::ZERO,
                        end: Point::ZERO,
                        bend: 0.0,
                        head_start,
                        head_end,
                        text: String::new(),
                    },
                );
                let id = self.add_shape(shape);
                self.interaction = Interaction::Creating {
                    id,
                    start: page,
                    dragged: false,
                };
            }
            Tool::Line => {
                self.mark();
                let shape = self.make_shape(
                    page,
                    ShapeKind::Line {
                        points: vec![Point::ZERO, Point::ZERO],
                    },
                );
                let id = self.add_shape(shape);
                self.interaction = Interaction::Creating {
                    id,
                    start: page,
                    dragged: false,
                };
            }
            Tool::Note => {
                self.mark();
                let shape = self.make_shape(
                    page - Vec2::new(NOTE_SIZE / 2.0, NOTE_SIZE / 2.0),
                    ShapeKind::Note {
                        text: String::new(),
                    },
                );
                let id = self.add_shape(shape);
                self.tool = Tool::Select;
                // The note and its text are one undo step.
                self.edit_shape(id, false, false);
            }
            Tool::Text => self.create_text_at(page),
        }
    }

    fn create_text_at(&mut self, page: Point) {
        self.mark();
        let mut shape = self.make_shape(
            page,
            ShapeKind::Text {
                text: String::new(),
                w: 0.0,
                h: 0.0,
                scale: 1.0,
                auto_size: true,
            },
        );
        shape.y -= shape.local_bounds().height() / 2.0;
        let id = self.add_shape(shape);
        self.tool = Tool::Select;
        // The shape and its text are one undo step.
        self.edit_shape(id, false, false);
    }

    fn drag_shapes(&self) -> DragShapes {
        let selected = super::id_membership(&self.selection);
        self.current_page()
            .shapes
            .iter()
            .enumerate()
            .filter(|(_, shape)| selected(shape.id))
            .map(|(i, shape)| (i, Arc::clone(shape)))
            .collect()
    }

    fn select_down(&mut self, page: Point, screen: Point, mods: Modifiers, clicks: u8) {
        if let Some(handle) = self.handle_at(page) {
            let Some(frame) = self.selection_frame() else {
                return;
            };
            match handle {
                Handle::Resize(hx, hy) => {
                    self.mark();
                    self.interaction = Interaction::Resizing {
                        handle: (hx, hy),
                        initial: self.drag_shapes(),
                        frame,
                    };
                }
                Handle::Rotate(..) => {
                    self.mark();
                    let start_angle = (page - frame.center()).atan2();
                    self.interaction = Interaction::Rotating {
                        frame,
                        start_angle,
                        delta: 0.0,
                        initial: self.drag_shapes(),
                    };
                }
                Handle::ArrowStart
                | Handle::ArrowEnd
                | Handle::ArrowBend
                | Handle::LineVertex(_) => {
                    if clicks >= 2 && handle == Handle::ArrowBend {
                        self.begin_editing(self.selection[0], true);
                        return;
                    }
                    self.mark();
                    self.interaction = Interaction::DraggingPoint {
                        handle,
                        id: self.selection[0],
                    };
                }
            }
            return;
        }
        match self.shape_at(page) {
            Some((id, hit)) => {
                if clicks >= 2 && self.shape(id).is_some_and(|s| s.text().is_some()) {
                    self.begin_editing(id, true);
                    return;
                }
                let was_selected = self.selection.contains(&id);
                if hit == Hit::Hollow && !was_selected {
                    // Inside a hollow shape that is not selected: a drag is a brush, a
                    // click selects the shape. Inside the frame of a selection, a drag
                    // moves the selection.
                    if self.in_selection_frame(page) && !mods.shift {
                        self.interaction = Interaction::PointingShape {
                            start: screen,
                            id: self.selection[0],
                            was_selected: true,
                        };
                    } else {
                        self.interaction = Interaction::PointingCanvas {
                            start: screen,
                            select_on_up: Some(id),
                        };
                    }
                    return;
                }
                if !was_selected {
                    if mods.shift {
                        self.selection.push(id);
                    } else {
                        self.selection = vec![id];
                    }
                }
                self.interaction = Interaction::PointingShape {
                    start: screen,
                    id,
                    was_selected,
                };
            }
            None => {
                if self.in_selection_frame(page) && !mods.shift && self.selection.len() > 1 {
                    self.interaction = Interaction::PointingShape {
                        start: screen,
                        id: self.selection[0],
                        was_selected: true,
                    };
                } else if clicks >= 2 {
                    self.selection.clear();
                    self.create_text_at(page);
                } else {
                    self.interaction = Interaction::PointingCanvas {
                        start: screen,
                        select_on_up: None,
                    };
                }
            }
        }
    }

    /// The pointer moved to a screen position.
    pub fn pointer_move(&mut self, screen: Point, mods: Modifiers) {
        let previous = self.pointer;
        self.pointer = screen;
        self.modifiers = mods;
        let page = self.page_point(screen);
        let zoom = self.camera().zoom;
        match self.interaction.clone() {
            Interaction::Idle => {
                self.hover = if self.tool == Tool::Select && self.editing.is_none() {
                    self.shape_at(page).map(|(id, _)| id)
                } else {
                    None
                };
            }
            Interaction::Panning { last } => {
                self.camera_mut().pan(screen - last);
                self.interaction = Interaction::Panning { last: screen };
            }
            Interaction::PointingCanvas { start, .. } => {
                if start.distance(screen) > DRAG_THRESHOLD {
                    let initial = if mods.shift {
                        Arc::from(self.selection.as_slice())
                    } else {
                        Arc::default()
                    };
                    self.interaction = Interaction::Brushing {
                        start: self.page_point(start),
                        initial,
                    };
                    self.pointer_move(screen, mods);
                }
            }
            Interaction::Brushing { start, initial } => {
                let rect = Rect::from_points(start, page);
                self.brush = Some(rect);
                // Consecutive brush positions usually cover about as many shapes.
                let mut seen = HashSet::with_capacity(self.selection.len().max(initial.len()));
                seen.extend(initial.iter().copied());
                self.selection.clear();
                self.selection.extend_from_slice(&initial);
                for shape in &self.document.pages[self.page].shapes {
                    if !seen.contains(&shape.id) && shape.intersects_page_rect(rect) {
                        seen.insert(shape.id);
                        self.selection.push(shape.id);
                    }
                }
            }
            Interaction::PointingShape { start, .. } => {
                if start.distance(screen) > DRAG_THRESHOLD {
                    self.mark();
                    if mods.alt {
                        // Leave the originals where they are and move copies.
                        let shapes: Vec<Shape> =
                            self.selected_shapes().into_iter().cloned().collect();
                        self.insert_copies(shapes, self.selected_bindings(), Vec2::ZERO);
                    }
                    self.detach_stationary_targets();
                    let initial = self.drag_shapes();
                    self.interaction = Interaction::Translating {
                        start: self.page_point(start),
                        initial,
                    };
                    self.hover = None;
                    self.pointer_move(screen, mods);
                }
            }
            Interaction::Translating { start, initial } => {
                let mut delta = page - start;
                if mods.shift {
                    if delta.x.abs() > delta.y.abs() {
                        delta.y = 0.0;
                    } else {
                        delta.x = 0.0;
                    }
                }
                for (index, original) in initial.iter() {
                    self.update_with_hint(original.id, Some(*index), |shape| {
                        shape.x = original.x + delta.x;
                        shape.y = original.y + delta.y;
                    });
                }
            }
            Interaction::Resizing {
                handle: (hx, hy),
                initial,
                frame,
            } => {
                let q = Affine::rotate(-frame.rotation) * page;
                let rect = frame.rect;
                let center = rect.center();
                let grabbed = Point::new(
                    match hx {
                        -1 => rect.x0,
                        1 => rect.x1,
                        _ => center.x,
                    },
                    match hy {
                        -1 => rect.y0,
                        1 => rect.y1,
                        _ => center.y,
                    },
                );
                let anchor = if mods.alt {
                    center
                } else {
                    Point::new(
                        match hx {
                            -1 => rect.x1,
                            1 => rect.x0,
                            _ => center.x,
                        },
                        match hy {
                            -1 => rect.y1,
                            1 => rect.y0,
                            _ => center.y,
                        },
                    )
                };
                let ratio = |pointer: f64, grabbed: f64, anchor: f64| {
                    let span = grabbed - anchor;
                    if span.abs() < 1e-6 {
                        1.0
                    } else {
                        let s = (pointer - anchor) / span;
                        if s.abs() < 1e-3 { 1e-3 } else { s }
                    }
                };
                let mut sx = if hx != 0 {
                    ratio(q.x, grabbed.x, anchor.x)
                } else {
                    1.0
                };
                let mut sy = if hy != 0 {
                    ratio(q.y, grabbed.y, anchor.y)
                } else {
                    1.0
                };
                let locked = mods.shift || self.handle_set() == HandleSet::Corners;
                if locked {
                    if hx != 0 && hy != 0 {
                        let s = sx.abs().max(sy.abs());
                        sx = s * sx.signum();
                        sy = s * sy.signum();
                    } else if hx != 0 {
                        sy = sx.abs();
                    } else {
                        sx = sy.abs();
                    }
                }
                self.resize_shapes(&initial, &frame, anchor, Vec2::new(sx, sy));
            }
            Interaction::Rotating {
                frame,
                start_angle,
                initial,
                ..
            } => {
                let center = frame.center();
                let mut delta = (page - center).atan2() - start_angle;
                if mods.shift {
                    let step = std::f64::consts::PI / 12.0;
                    delta = ((frame.rotation + delta) / step).round() * step - frame.rotation;
                }
                for (index, original) in initial.iter() {
                    self.update_with_hint(original.id, Some(*index), |shape| {
                        shape.x = original.x;
                        shape.y = original.y;
                        shape.rotation = original.rotation;
                        shape.rotate_around(center, delta);
                    });
                }
                self.interaction = Interaction::Rotating {
                    frame,
                    start_angle,
                    delta,
                    initial,
                };
            }
            Interaction::DraggingPoint { handle, id } => {
                if matches!(handle, Handle::ArrowStart | Handle::ArrowEnd) {
                    self.page_mut()
                        .bindings
                        .retain(|b| !(b.arrow == id && b.end == (handle == Handle::ArrowEnd)));
                }
                let Some(local) = self.shape(id).map(|s| s.to_local(page)) else {
                    return;
                };
                self.update(id, |shape| match (&mut shape.kind, handle) {
                    (ShapeKind::Arrow { start, end, .. }, Handle::ArrowStart) => {
                        *start = if mods.shift {
                            *end + snap_angle(local - *end)
                        } else {
                            local
                        };
                    }
                    (ShapeKind::Arrow { start, end, .. }, Handle::ArrowEnd) => {
                        *end = if mods.shift {
                            *start + snap_angle(local - *start)
                        } else {
                            local
                        };
                    }
                    (
                        ShapeKind::Arrow {
                            start, end, bend, ..
                        },
                        Handle::ArrowBend,
                    ) => {
                        let chord = *end - *start;
                        let length = chord.hypot().max(1e-6);
                        let normal = Vec2::new(-chord.y, chord.x) / length;
                        let offset = (local - start.midpoint(*end)).dot(normal);
                        // A nearly straight arrow snaps straight.
                        *bend = if offset.abs() < 6.0 / zoom {
                            0.0
                        } else {
                            offset
                        };
                    }
                    (ShapeKind::Line { points }, Handle::LineVertex(index)) => {
                        if let Some(point) = points.get_mut(index) {
                            *point = local;
                        }
                    }
                    _ => {}
                });
            }
            Interaction::Drawing { id } => {
                let Some(origin) = self.shape(id).map(|s| Point::new(s.x, s.y)) else {
                    return;
                };
                let local = page - origin;
                self.update(id, |shape| {
                    if let ShapeKind::Draw { points, .. } | ShapeKind::Highlight { points, .. } =
                        &mut shape.kind
                    {
                        let far_enough = points.last().is_none_or(|last| {
                            last.point().distance(local.to_point()) > 0.75 / zoom
                        });
                        if far_enough {
                            points.push(InkPoint::new(local.x, local.y));
                        }
                    }
                });
            }
            Interaction::Creating { id, start, .. } => {
                if self.page_point(previous).distance(start) * zoom < 1.0
                    && page.distance(start) * zoom < DRAG_THRESHOLD
                {
                    return;
                }
                self.interaction = Interaction::Creating {
                    id,
                    start,
                    dragged: true,
                };
                self.update(id, |shape| match &mut shape.kind {
                    ShapeKind::Geo { w, h, .. } | ShapeKind::Frame { w, h, .. } => {
                        let mut delta = page - start;
                        if mods.shift {
                            let side = delta.x.abs().max(delta.y.abs());
                            delta = Vec2::new(side * delta.x.signum(), side * delta.y.signum());
                        }
                        let rect = if mods.alt {
                            Rect::from_points(start - delta, start + delta)
                        } else {
                            Rect::from_points(start, start + delta)
                        };
                        shape.x = rect.x0;
                        shape.y = rect.y0;
                        *w = rect.width().max(1.0);
                        *h = rect.height().max(1.0);
                    }
                    ShapeKind::Arrow { end, .. } => {
                        let delta = page - start;
                        *end = (if mods.shift { snap_angle(delta) } else { delta }).to_point();
                    }
                    ShapeKind::Line { points } => {
                        let delta = page - start;
                        points[1] = (if mods.shift { snap_angle(delta) } else { delta }).to_point();
                    }
                    _ => {}
                });
            }
            Interaction::Erasing { last } => {
                self.erase_at(last, page);
                self.interaction = Interaction::Erasing { last: page };
            }
            Interaction::Lasering => {
                self.laser.push(LaserPoint {
                    point: page,
                    age: 0.0,
                });
            }
            Interaction::SelectingText => self.edit_pointer(page, true, 1),
        }
    }

    /// A pointer button went up at a screen position.
    pub fn pointer_up(&mut self, screen: Point, button: PointerButton, mods: Modifiers) {
        self.pointer = screen;
        self.modifiers = mods;
        let page = self.page_point(screen);
        let _ = button;
        let interaction = std::mem::replace(&mut self.interaction, Interaction::Idle);
        match interaction {
            Interaction::Idle | Interaction::Panning { .. } | Interaction::SelectingText => {}
            Interaction::PointingCanvas { select_on_up, .. } => match select_on_up {
                Some(id) if mods.shift => {
                    if !self.selection.contains(&id) {
                        self.selection.push(id);
                    }
                }
                Some(id) => self.selection = vec![id],
                None if mods.shift => {}
                None => self.selection.clear(),
            },
            Interaction::Brushing { .. } => self.brush = None,
            Interaction::PointingShape {
                id, was_selected, ..
            } => {
                // A click without a drag on a shape that was already selected.
                if was_selected {
                    if mods.shift {
                        self.selection.retain(|selected| *selected != id);
                    } else if let Some((hit, _)) = self.shape_at(page) {
                        self.selection = vec![hit];
                    }
                }
            }
            Interaction::Translating { .. }
            | Interaction::Resizing { .. }
            | Interaction::Rotating { .. } => self.commit(),
            Interaction::DraggingPoint { id, handle } => {
                if matches!(handle, Handle::ArrowStart | Handle::ArrowEnd)
                    && !self
                        .current_page()
                        .bindings
                        .iter()
                        .any(|b| b.arrow == id && b.end == (handle == Handle::ArrowEnd))
                {
                    self.bind_endpoint(id, handle == Handle::ArrowEnd, page);
                }
                self.update(id, Shape::normalize_origin);
                self.commit();
            }
            Interaction::Drawing { id } => {
                let zoom = self.camera().zoom;
                self.update(id, |shape| {
                    let width = shape.style.size.stroke_width();
                    match &mut shape.kind {
                        ShapeKind::Draw {
                            points,
                            closed,
                            complete,
                        } => {
                            *complete = true;
                            if let (Some(first), Some(last)) = (points.first(), points.last()) {
                                let gap = first.point().distance(last.point());
                                *closed = points.len() > 8 && gap < (width * 2.0).max(8.0 / zoom);
                            }
                        }
                        ShapeKind::Highlight { complete, .. } => *complete = true,
                        _ => {}
                    }
                    shape.normalize_origin();
                });
                self.commit();
            }
            Interaction::Creating { id, start, dragged } => {
                if dragged {
                    if matches!(
                        self.shape(id).map(|s| &s.kind),
                        Some(ShapeKind::Arrow { .. })
                    ) {
                        self.bind_endpoint(id, false, start);
                        self.bind_endpoint(id, true, page);
                    }
                    self.update(id, Shape::normalize_origin);
                    self.finish_shape_tool(id);
                    return;
                }
                // A click without a drag makes a shape of the default size around the
                // pointer. An arrow or a line with no length is dropped.
                let default_size = match self.shape(id).map(|s| &s.kind) {
                    Some(ShapeKind::Geo { geo, .. }) => Some(match geo {
                        GeoKind::Star => (200.0, 190.0),
                        GeoKind::Cloud => (300.0, 180.0),
                        _ => (200.0, 200.0),
                    }),
                    Some(ShapeKind::Frame { .. }) => Some((320.0, 180.0)),
                    _ => None,
                };
                match default_size {
                    Some((width, height)) => {
                        self.update(id, |shape| {
                            if let ShapeKind::Geo { w, h, .. } | ShapeKind::Frame { w, h, .. } =
                                &mut shape.kind
                            {
                                *w = width;
                                *h = height;
                            }
                            shape.x = start.x - width / 2.0;
                            shape.y = start.y - height / 2.0;
                        });
                        self.finish_shape_tool(id);
                    }
                    None => {
                        self.page_mut().shapes.retain(|s| s.id != id);
                        self.commit();
                    }
                }
            }
            Interaction::Erasing { .. } => {
                let erased = std::mem::take(&mut self.erasing);
                if !erased.is_empty() {
                    self.mark();
                    let is_erased = super::id_membership(&erased);
                    self.page_mut().shapes.retain(|s| !is_erased(s.id));
                    self.page_mut()
                        .bindings
                        .retain(|b| !is_erased(b.arrow) && !is_erased(b.target));
                    self.selection.retain(|id| !is_erased(*id));
                    // Keep the cached paths of the surviving strokes in page order.
                    self.ink_cache.retain(|ink| !is_erased(ink.id));
                }
            }
            Interaction::Lasering => {}
        }
    }

    /// The wheel or the trackpad scrolled by `delta` screen pixels. With the command
    /// modifier, the vertical distance zooms around the pointer.
    pub fn wheel(&mut self, screen: Point, delta: Vec2, mods: Modifiers) {
        if mods.command {
            let zoom = self.camera().zoom * (delta.y * 0.01).exp();
            self.camera_mut().zoom_about(screen, zoom);
        } else {
            self.camera_mut().pan(delta);
        }
    }

    /// A pinch gesture scaled the view by `factor` around a screen position.
    pub fn pinch(&mut self, screen: Point, factor: f64) {
        let zoom = self.camera().zoom * factor;
        self.camera_mut().zoom_about(screen, zoom);
    }

    // --- Keyboard ---

    /// A key went down. Returns true when the editor used it.
    pub fn key_down(&mut self, key: Key, mods: Modifiers) -> bool {
        self.modifiers = mods;
        // Shortcuts ignore case; typed text keeps it.
        let key = match key {
            Key::Char(c) if self.editing.is_none() || mods.command => {
                Key::Char(c.to_lowercase().next().unwrap_or(c))
            }
            other => other,
        };
        if self.editing.is_some() {
            if mods.command && key == Key::Char('z') {
                // Undo while typing ends the edit first, so one step removes the typing.
                self.end_editing();
                if mods.shift {
                    self.redo();
                } else {
                    self.undo();
                }
                return true;
            }
            return self.edit_key(key, mods);
        }
        if mods.command {
            match key {
                Key::Char('z') if mods.shift => self.redo(),
                Key::Char('z') => self.undo(),
                Key::Char('y') => self.redo(),
                Key::Char('a') => self.select_all(),
                Key::Char('d') => self.duplicate_selection(),
                Key::Char('=' | '+') => self.zoom_in(),
                Key::Char('-') => self.zoom_out(),
                Key::Char('/') => self.toggle_dark(),
                Key::Char('\'') => self.show_grid = !self.show_grid,
                _ => return false,
            }
            return true;
        }
        let step = if mods.shift { 10.0 } else { 1.0 };
        match key {
            Key::Space => self.space_held = true,
            Key::Escape => {
                if self.is_interacting() {
                    self.cancel_interaction();
                } else if self.tool != Tool::Select {
                    self.set_tool(Tool::Select);
                } else {
                    self.selection.clear();
                }
            }
            Key::Backspace | Key::Delete => self.delete_selection(),
            Key::Enter => {
                if let [id] = self.selection[..]
                    && self.shape(id).is_some_and(|s| s.text().is_some())
                {
                    self.begin_editing(id, true);
                }
            }
            Key::Left => self.nudge(Vec2::new(-step, 0.0)),
            Key::Right => self.nudge(Vec2::new(step, 0.0)),
            Key::Up => self.nudge(Vec2::new(0.0, -step)),
            Key::Down => self.nudge(Vec2::new(0.0, step)),
            Key::Char(']') => self.reorder(true, mods.shift),
            Key::Char('[') => self.reorder(false, mods.shift),
            Key::Char('}') => self.reorder(true, true),
            Key::Char('{') => self.reorder(false, true),
            Key::Char('0' | ')') if mods.shift => self.zoom_reset(),
            Key::Char('1' | '!') if mods.shift => self.zoom_to_fit(),
            Key::Char('2' | '@') if mods.shift => self.zoom_to_selection(),
            Key::Char('d') if mods.shift => self.set_tool(Tool::Highlight),
            Key::Char('v') => self.set_tool(Tool::Select),
            Key::Char('h') => self.set_tool(Tool::Hand),
            Key::Char('d' | 'b' | 'x') => self.set_tool(Tool::Draw),
            Key::Char('e') => self.set_tool(Tool::Eraser),
            Key::Char('a') => self.set_tool(Tool::Arrow),
            Key::Char('l') => self.set_tool(Tool::Line),
            Key::Char('t') => self.set_tool(Tool::Text),
            Key::Char('n') => self.set_tool(Tool::Note),
            Key::Char('r') => self.set_tool(Tool::Geo(GeoKind::Rectangle)),
            Key::Char('o') => self.set_tool(Tool::Geo(GeoKind::Ellipse)),
            Key::Char('f') => self.set_tool(Tool::Frame),
            Key::Char('k') => self.set_tool(Tool::Laser),
            Key::Char('q') => self.tool_locked = !self.tool_locked,
            _ => return false,
        }
        true
    }

    /// A key went up.
    pub fn key_up(&mut self, key: Key, mods: Modifiers) {
        self.modifiers = mods;
        if key == Key::Space {
            self.space_held = false;
        }
    }

    /// Advance animations by `dt` seconds. Returns true while another frame is needed.
    pub fn tick(&mut self, dt: f64) -> bool {
        let mut animating = false;
        for point in &mut self.laser {
            point.age += dt;
        }
        self.laser.retain(|point| point.age < LASER_LIFETIME);
        animating |= !self.laser.is_empty();
        if let Some(edit) = &mut self.editing {
            edit.idle += dt;
            animating = true;
        }
        animating
    }

    /// The pointer shape for the current state.
    pub fn cursor(&mut self) -> Cursor {
        match &self.interaction {
            Interaction::Panning { .. } => return Cursor::Grabbing,
            Interaction::Translating { .. } => return Cursor::Move,
            Interaction::Rotating { .. } => return Cursor::Rotate,
            Interaction::Resizing { handle, frame, .. } => {
                return resize_cursor(*handle, frame.rotation);
            }
            Interaction::SelectingText => return Cursor::Text,
            _ => {}
        }
        if self.space_held {
            return Cursor::Grab;
        }
        match self.tool {
            Tool::Hand => Cursor::Grab,
            Tool::Select => {
                let page = self.page_point(self.pointer);
                if self.editing.is_some() {
                    return Cursor::Text;
                }
                match self.handle_at(page) {
                    Some(Handle::Resize(hx, hy)) => {
                        let rotation = self.selection_frame().map_or(0.0, |f| f.rotation);
                        resize_cursor((hx, hy), rotation)
                    }
                    Some(Handle::Rotate(..)) => Cursor::Rotate,
                    Some(_) => Cursor::Grab,
                    None => Cursor::Default,
                }
            }
            Tool::Text => Cursor::Text,
            _ => Cursor::Cross,
        }
    }
}

fn resize_cursor(handle: (i8, i8), rotation: f64) -> Cursor {
    // The direction in which the handle moves, turned with the frame, picks one of the
    // four resize cursors.
    let direction = Vec2::new(f64::from(handle.0), f64::from(handle.1));
    let angle = (direction.atan2() + rotation).rem_euclid(std::f64::consts::PI);
    let sector = (angle / (std::f64::consts::PI / 4.0)).round() as i32 % 4;
    match sector {
        0 => Cursor::ResizeEw,
        1 => Cursor::ResizeNwse,
        2 => Cursor::ResizeNs,
        _ => Cursor::ResizeNesw,
    }
}
