// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The editor: a document, a camera, a selection, a tool and the commands on them.
//!
//! This file holds the state and the commands. The sibling files hold one concern each:
//! pointer and keyboard input, the selection frame, text editing and painting.

mod bindings;
mod ink;
mod input;
mod paint;
mod select;
mod text_edit;

pub use self::input::{Cursor, Key, PointerButton};
pub use self::paint::{rasterize, rasterize_scaled};
pub use self::select::{Handle, SelectionFrame};
pub use self::text_edit::TextEdit;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use kurbo::{Point, Rect, Size, Vec2};
use serde::{Deserialize, Serialize};

use self::input::Interaction;
use crate::camera::Camera;
use crate::document::{ArrowBinding, Document, History, Page};
use crate::geo::GeoKind;
use crate::label::refresh_text_size;
use crate::shape::{Shape, ShapeId, ShapeKind, bounds_of};
use crate::style::{
    Align, ArrowHead, ColorName, DashStyle, FillStyle, FontStyle, SizeStyle, Style, Theme,
};
use crate::text::TextEngine;

/// The active tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    /// Select, move, resize and rotate shapes.
    Select,
    /// Pan the view.
    Hand,
    /// Draw a freehand stroke.
    Draw,
    /// Erase shapes.
    Eraser,
    /// Draw an arrow.
    Arrow,
    /// Place text.
    Text,
    /// Place a note.
    Note,
    /// Draw a geometric shape.
    Geo(GeoKind),
    /// Draw a line.
    Line,
    /// Draw a highlighter stroke.
    Highlight,
    /// Draw a frame.
    Frame,
    /// Point with a trail that fades.
    Laser,
}

/// The modifier keys held during an input event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    /// Shift.
    pub shift: bool,
    /// Option on macOS, Alt elsewhere.
    pub alt: bool,
    /// Command on macOS, Control elsewhere.
    pub command: bool,
}

/// One point of the laser trail.
#[derive(Clone, Copy, Debug)]
pub struct LaserPoint {
    /// The position on the page.
    pub point: Point,
    /// Seconds since the point was added.
    pub age: f64,
}

/// A style property of the selection: one shared value, or mixed values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shared<T> {
    /// Every shape has this value.
    Value(T),
    /// The shapes differ.
    Mixed,
}

impl<T: PartialEq + Copy> Shared<T> {
    fn merge(current: Option<Self>, value: T) -> Option<Self> {
        Some(match current {
            None => Self::Value(value),
            Some(Self::Value(v)) if v == value => Self::Value(v),
            _ => Self::Mixed,
        })
    }

    /// True when the shared value is `value`.
    pub fn is(&self, value: T) -> bool {
        matches!(self, Self::Value(v) if *v == value)
    }
}

/// The style values that the style panel shows. A `None` property does not apply to the
/// selection or to the tool.
#[derive(Clone, Copy, Debug, Default)]
pub struct StyleSummary {
    /// Color.
    pub color: Option<Shared<ColorName>>,
    /// Opacity.
    pub opacity: Option<Shared<f64>>,
    /// Fill.
    pub fill: Option<Shared<FillStyle>>,
    /// Dash.
    pub dash: Option<Shared<DashStyle>>,
    /// Size.
    pub size: Option<Shared<SizeStyle>>,
    /// Font.
    pub font: Option<Shared<FontStyle>>,
    /// Text alignment.
    pub align: Option<Shared<Align>>,
    /// Geometric shape kind.
    pub geo: Option<Shared<GeoKind>>,
    /// Arrowhead at the tail.
    pub head_start: Option<Shared<ArrowHead>>,
    /// Arrowhead at the tip.
    pub head_end: Option<Shared<ArrowHead>>,
}

/// One change to a style property.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StyleChange {
    /// Set the color.
    Color(ColorName),
    /// Set the opacity.
    Opacity(f64),
    /// Set the fill.
    Fill(FillStyle),
    /// Set the dash.
    Dash(DashStyle),
    /// Set the size.
    Size(SizeStyle),
    /// Set the font.
    Font(FontStyle),
    /// Set the text alignment.
    Align(Align),
    /// Set the geometric shape kind.
    Geo(GeoKind),
    /// Set the arrowhead at the tail.
    HeadStart(ArrowHead),
    /// Set the arrowhead at the tip.
    HeadEnd(ArrowHead),
}

/// Shapes on the clipboard, wrapped so that pasted text can be told apart from them.
#[derive(Serialize, Deserialize)]
struct ClipboardPayload {
    rsdraw_clipboard: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bindings: Vec<ArrowBinding>,
    shapes: Vec<Shape>,
}

const SMALL_ID_LIST: usize = 16;

/// Test membership repeatedly during a page traversal.
fn id_membership(ids: &[ShapeId]) -> impl Fn(ShapeId) -> bool + '_ {
    let set = (ids.len() > SMALL_ID_LIST).then(|| ids.iter().copied().collect::<HashSet<_>>());
    move |id| match &set {
        Some(set) => set.contains(&id),
        None => ids.contains(&id),
    }
}

/// Resolve a batch in one page scan, storing only requested IDs. Like
/// `Page::index_of`, keep the first occurrence if the page contains duplicate IDs.
fn batch_lookup<'p>(
    page: &'p Page,
    ids: &[ShapeId],
) -> impl Fn(ShapeId) -> Option<usize> + use<'p> {
    let indices = (ids.len() > SMALL_ID_LIST).then(|| {
        let mut indices: HashMap<_, _> = ids.iter().map(|&id| (id, None)).collect();
        let mut missing = indices.len();
        for (index, shape) in page.shapes.iter().enumerate() {
            if let Some(slot @ None) = indices.get_mut(&shape.id) {
                *slot = Some(index);
                missing -= 1;
                if missing == 0 {
                    break;
                }
            }
        }
        indices
    });
    move |id| match &indices {
        Some(indices) => indices.get(&id).copied().flatten(),
        None => page.index_of(id),
    }
}

/// The editor state.
pub struct Editor {
    /// The drawing.
    pub document: Document,
    /// The index of the page on screen.
    pub page: usize,
    cameras: Vec<Camera>,
    /// The selected shapes.
    pub selection: Vec<ShapeId>,
    /// The active tool.
    pub tool: Tool,
    /// Keep a shape tool active after it makes a shape.
    pub tool_locked: bool,
    /// The style of the next shape.
    pub style: Style,
    /// The arrowheads of the next arrow: tail, then tip.
    pub arrow_heads: (ArrowHead, ArrowHead),
    /// The colors.
    pub theme: Theme,
    /// Draw the dot grid.
    pub show_grid: bool,
    /// Undo and redo.
    pub history: History,
    /// Fonts and text layout.
    pub text: TextEngine,
    ink_cache: Vec<ink::CachedInk>,
    visible_ink_points: usize,
    /// The size of the canvas in screen pixels.
    pub viewport: Size,
    pub(crate) interaction: Interaction,
    /// The last pointer position in screen pixels.
    pub pointer: Point,
    /// The modifier keys of the last event.
    pub modifiers: Modifiers,
    /// The shape under the pointer.
    pub hover: Option<ShapeId>,
    /// The open text editing session.
    pub editing: Option<TextEdit>,
    /// The selection brush in page space.
    pub brush: Option<Rect>,
    /// Shapes that the eraser stroke in progress has touched.
    pub erasing: Vec<ShapeId>,
    /// The laser trail.
    pub laser: Vec<LaserPoint>,
    pub(crate) space_held: bool,
    /// The document has changes that are not saved.
    pub unsaved: bool,
    seed: u32,
}

impl Default for Editor {
    fn default() -> Self {
        Self::new()
    }
}

impl Editor {
    /// An editor with an empty document.
    pub fn new() -> Self {
        Self {
            document: Document::default(),
            page: 0,
            cameras: vec![Camera::default()],
            selection: Vec::new(),
            tool: Tool::Select,
            tool_locked: false,
            style: Style::default(),
            arrow_heads: (ArrowHead::None, ArrowHead::Arrow),
            theme: Theme::light(),
            show_grid: false,
            history: History::default(),
            text: TextEngine::new(),
            ink_cache: Vec::new(),
            visible_ink_points: 0,
            viewport: Size::new(1280.0, 800.0),
            interaction: Interaction::Idle,
            pointer: Point::ZERO,
            modifiers: Modifiers::default(),
            hover: None,
            editing: None,
            brush: None,
            erasing: Vec::new(),
            laser: Vec::new(),
            space_held: false,
            unsaved: false,
            seed: 1,
        }
    }

    // --- Access ---

    /// The page on screen.
    pub fn current_page(&self) -> &Page {
        &self.document.pages[self.page]
    }

    pub(crate) fn page_mut(&mut self) -> &mut Page {
        self.unsaved = true;
        &mut self.document.pages[self.page]
    }

    /// The camera of the page on screen.
    pub fn camera(&self) -> Camera {
        self.cameras.get(self.page).copied().unwrap_or_default()
    }

    /// The mutable camera of the page on screen.
    pub fn camera_mut(&mut self) -> &mut Camera {
        if self.cameras.len() < self.document.pages.len() {
            self.cameras
                .resize(self.document.pages.len(), Camera::default());
        }
        &mut self.cameras[self.page]
    }

    /// The shape with `id` on the current page.
    pub fn shape(&self, id: ShapeId) -> Option<&Shape> {
        self.current_page().get(id)
    }

    /// The selected shapes, in drawing order.
    pub fn selected_shapes(&self) -> Vec<&Shape> {
        if self.selection.is_empty() {
            return Vec::new();
        }
        let selected = id_membership(&self.selection);
        self.current_page()
            .shapes
            .iter()
            .filter(|s| selected(s.id))
            .map(|s| &**s)
            .collect()
    }

    /// Change the shape with `id`, then bring its text size up to date.
    pub(crate) fn update(&mut self, id: ShapeId, change: impl FnOnce(&mut Shape)) {
        self.update_with_hint(id, None, change);
    }

    /// During a drag, the original index usually still points to the same shape.
    fn update_with_hint(
        &mut self,
        id: ShapeId,
        index: Option<usize>,
        change: impl FnOnce(&mut Shape),
    ) {
        self.unsaved = true;
        let page = self.current_page();
        let index = index
            .filter(|&i| page.shapes.get(i).is_some_and(|s| s.id == id))
            .or_else(|| page.index_of(id));
        if let Some(index) = index {
            self.update_at(index, change);
        }
    }

    fn update_at(&mut self, index: usize, change: impl FnOnce(&mut Shape)) {
        let shape = Arc::make_mut(&mut self.document.pages[self.page].shapes[index]);
        change(shape);
        refresh_text_size(shape, &mut self.text);
        let id = shape.id;
        self.page_mut().sync_bindings(Some(id));
    }

    /// Resolve the selected IDs before editing their shapes. A style change can
    /// also target the open text editor after its shape has been deselected.
    fn update_selection(&mut self, extra: Option<ShapeId>, change: impl Fn(&mut Shape)) {
        let extra = extra.filter(|id| !self.selection.contains(id));
        let indices: Vec<_> = self
            .selection
            .iter()
            .copied()
            .filter_map(batch_lookup(self.current_page(), &self.selection))
            .collect();
        self.unsaved = true;
        for index in indices {
            self.update_at(index, &change);
        }
        if let Some(id) = extra {
            self.update(id, change);
        }
    }

    pub(crate) fn make_shape(&mut self, at: Point, kind: ShapeKind) -> Shape {
        self.seed = self
            .seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        let mut shape = Shape {
            id: self.document.allocate_id(),
            x: at.x,
            y: at.y,
            rotation: 0.0,
            style: self.style,
            seed: self.seed,
            kind,
        };
        refresh_text_size(&mut shape, &mut self.text);
        shape
    }

    pub(crate) fn add_shape(&mut self, shape: Shape) -> ShapeId {
        let id = shape.id;
        self.page_mut().shapes.push(Arc::new(shape));
        id
    }

    // --- History ---

    /// Record the document as an undo step, before a change.
    pub fn mark(&mut self) {
        self.history.push(&self.document, self.page);
    }

    /// Finish a change that began with [`Self::mark`]. A change that changed nothing
    /// leaves no undo step.
    pub(crate) fn commit(&mut self) {
        if self.history.matches_last(&self.document) {
            self.history.discard_last();
        }
    }

    /// Undo one step.
    pub fn undo(&mut self) {
        self.end_editing();
        self.cancel_interaction();
        if self.history.undo(&mut self.document, &mut self.page) {
            self.after_history_jump();
        }
    }

    /// Redo one step.
    pub fn redo(&mut self) {
        self.end_editing();
        self.cancel_interaction();
        if self.history.redo(&mut self.document, &mut self.page) {
            self.after_history_jump();
        }
    }

    fn after_history_jump(&mut self) {
        self.unsaved = true;
        self.retain_live_selection();
        self.hover = None;
        self.erasing.clear();
    }

    fn retain_live_selection(&mut self) {
        let page = &self.document.pages[self.page];
        // Select-all and brush selections normally follow drawing order. A single
        // forward scan can confirm that every ID survived without building an index.
        let mut shapes = page.shapes.iter();
        if self
            .selection
            .iter()
            .all(|id| shapes.any(|shape| shape.id == *id))
        {
            return;
        }
        let lookup = batch_lookup(page, &self.selection);
        self.selection.retain(|&id| lookup(id).is_some());
    }

    // --- Tools and selection ---

    /// Make `tool` the active tool.
    pub fn set_tool(&mut self, tool: Tool) {
        self.end_editing();
        self.cancel_interaction();
        self.tool = tool;
        if tool != Tool::Select {
            // A shape tool starts with nothing selected, so that the style panel sets the
            // style of the next shape and not the style of an old one.
            self.hover = None;
            self.selection.clear();
        }
    }

    /// Select every shape on the page.
    pub fn select_all(&mut self) {
        self.set_tool(Tool::Select);
        self.selection = self.current_page().shapes.iter().map(|s| s.id).collect();
    }

    /// Clear the selection.
    pub fn select_none(&mut self) {
        self.selection.clear();
    }

    /// Delete the selected shapes.
    pub fn delete_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        self.end_editing();
        self.mark();
        let selection = std::mem::take(&mut self.selection);
        let selected = id_membership(&selection);
        self.page_mut().shapes.retain(|s| !selected(s.id));
        self.page_mut()
            .bindings
            .retain(|b| !selected(b.arrow) && !selected(b.target));
        self.hover = None;
    }

    /// Copy `shapes` into the page with new identities, moved by `offset`, and select
    /// the copies.
    fn insert_copies(&mut self, shapes: Vec<Shape>, bindings: Vec<ArrowBinding>, offset: Vec2) {
        let mut ids = Vec::new();
        let mut mapping = HashMap::new();
        for mut shape in shapes {
            let old = shape.id;
            shape.id = self.document.allocate_id();
            if !bindings.is_empty() {
                mapping.insert(old, shape.id);
            }
            shape.x += offset.x;
            shape.y += offset.y;
            ids.push(self.add_shape(shape));
        }
        self.page_mut()
            .bindings
            .extend(bindings.into_iter().filter_map(|b| {
                Some(ArrowBinding {
                    arrow: *mapping.get(&b.arrow)?,
                    target: *mapping.get(&b.target)?,
                    ..b
                })
            }));
        self.selection = ids;
    }

    /// Duplicate the selected shapes beside the originals.
    pub fn duplicate_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        self.end_editing();
        self.mark();
        let shapes: Vec<Shape> = self.selected_shapes().into_iter().cloned().collect();
        self.insert_copies(shapes, self.selected_bindings(), Vec2::new(20.0, 20.0));
    }

    /// Change the drawing order of the selection.
    ///
    /// `to_end` moves all the way to the front or the back; otherwise the selection moves
    /// one step past its nearest neighbor.
    pub fn reorder(&mut self, forward: bool, to_end: bool) {
        if self.selection.is_empty() {
            return;
        }
        self.mark();
        self.unsaved = true;
        let selected = id_membership(&self.selection);
        let shapes = &mut self.document.pages[self.page].shapes;
        let is_selected = |s: &Arc<Shape>| selected(s.id);
        if to_end {
            let (mut picked, mut rest): (Vec<_>, Vec<_>) =
                shapes.drain(..).partition(|s| is_selected(s));
            if forward {
                rest.append(&mut picked);
                *shapes = rest;
            } else {
                picked.append(&mut rest);
                *shapes = picked;
            }
        } else if forward {
            for index in (0..shapes.len().saturating_sub(1)).rev() {
                if is_selected(&shapes[index]) && !is_selected(&shapes[index + 1]) {
                    shapes.swap(index, index + 1);
                }
            }
        } else {
            for index in 1..shapes.len() {
                if is_selected(&shapes[index]) && !is_selected(&shapes[index - 1]) {
                    shapes.swap(index, index - 1);
                }
            }
        }
        drop(selected);
        self.commit();
    }

    /// Move the selection by a distance in page units.
    pub fn nudge(&mut self, delta: Vec2) {
        if self.selection.is_empty() {
            return;
        }
        self.mark();
        if delta != Vec2::ZERO {
            self.detach_stationary_targets();
        }
        self.update_selection(None, |shape| {
            shape.x += delta.x;
            shape.y += delta.y;
        });
    }

    // --- Styles ---

    /// The style values for the style panel: those of the selection, or those of the next
    /// shape when nothing is selected.
    pub fn style_summary(&self) -> StyleSummary {
        let mut summary = StyleSummary::default();
        let selected = self.selected_shapes();
        if selected.is_empty() || self.tool != Tool::Select {
            let style = &self.style;
            summary.color = Some(Shared::Value(style.color));
            summary.opacity = Some(Shared::Value(style.opacity));
            let (fill, dash, size, text, geo, arrow) = match self.tool {
                Tool::Select | Tool::Hand | Tool::Eraser | Tool::Laser => {
                    (true, true, true, false, false, false)
                }
                Tool::Draw => (true, true, true, false, false, false),
                Tool::Highlight => (false, false, true, false, false, false),
                Tool::Geo(_) => (true, true, true, true, true, false),
                Tool::Arrow => (false, true, true, true, false, true),
                Tool::Line => (false, true, true, false, false, false),
                Tool::Text => (false, false, true, true, false, false),
                Tool::Note => (false, false, true, true, false, false),
                Tool::Frame => (false, false, false, false, false, false),
            };
            if fill {
                summary.fill = Some(Shared::Value(style.fill));
            }
            if dash {
                summary.dash = Some(Shared::Value(style.dash));
            }
            if size {
                summary.size = Some(Shared::Value(style.size));
            }
            if text {
                summary.font = Some(Shared::Value(style.font));
                summary.align = Some(Shared::Value(style.align));
            }
            if geo && let Tool::Geo(kind) = self.tool {
                summary.geo = Some(Shared::Value(kind));
            }
            if arrow {
                summary.head_start = Some(Shared::Value(self.arrow_heads.0));
                summary.head_end = Some(Shared::Value(self.arrow_heads.1));
            }
            return summary;
        }
        for shape in selected {
            let style = &shape.style;
            summary.opacity = Shared::merge(summary.opacity, style.opacity);
            if !matches!(shape.kind, ShapeKind::Frame { .. }) {
                summary.color = Shared::merge(summary.color, style.color);
            }
            match &shape.kind {
                ShapeKind::Geo { geo, .. } => {
                    summary.fill = Shared::merge(summary.fill, style.fill);
                    summary.dash = Shared::merge(summary.dash, style.dash);
                    summary.size = Shared::merge(summary.size, style.size);
                    summary.font = Shared::merge(summary.font, style.font);
                    summary.align = Shared::merge(summary.align, style.align);
                    summary.geo = Shared::merge(summary.geo, *geo);
                }
                ShapeKind::Draw { .. } => {
                    summary.fill = Shared::merge(summary.fill, style.fill);
                    summary.dash = Shared::merge(summary.dash, style.dash);
                    summary.size = Shared::merge(summary.size, style.size);
                }
                ShapeKind::Highlight { .. } => {
                    summary.size = Shared::merge(summary.size, style.size);
                }
                ShapeKind::Line { .. } => {
                    summary.dash = Shared::merge(summary.dash, style.dash);
                    summary.size = Shared::merge(summary.size, style.size);
                }
                ShapeKind::Arrow {
                    head_start,
                    head_end,
                    ..
                } => {
                    summary.dash = Shared::merge(summary.dash, style.dash);
                    summary.size = Shared::merge(summary.size, style.size);
                    summary.font = Shared::merge(summary.font, style.font);
                    summary.head_start = Shared::merge(summary.head_start, *head_start);
                    summary.head_end = Shared::merge(summary.head_end, *head_end);
                }
                ShapeKind::Text { .. } | ShapeKind::Note { .. } => {
                    summary.size = Shared::merge(summary.size, style.size);
                    summary.font = Shared::merge(summary.font, style.font);
                    summary.align = Shared::merge(summary.align, style.align);
                }
                ShapeKind::Frame { .. } => {}
            }
        }
        summary
    }

    /// Apply a style change to the selection and to the next shape.
    pub fn apply_style(&mut self, change: StyleChange) {
        match change {
            StyleChange::Color(v) => self.style.color = v,
            StyleChange::Opacity(v) => self.style.opacity = v,
            StyleChange::Fill(v) => self.style.fill = v,
            StyleChange::Dash(v) => self.style.dash = v,
            StyleChange::Size(v) => self.style.size = v,
            StyleChange::Font(v) => self.style.font = v,
            StyleChange::Align(v) => self.style.align = v,
            StyleChange::Geo(v) => {
                if matches!(self.tool, Tool::Geo(_)) {
                    self.tool = Tool::Geo(v);
                }
            }
            StyleChange::HeadStart(v) => self.arrow_heads.0 = v,
            StyleChange::HeadEnd(v) => self.arrow_heads.1 = v,
        }
        let editing_id = self.editing.as_ref().map(|edit| edit.shape);
        if self.selection.is_empty() && editing_id.is_none() {
            return;
        }
        if self.editing.is_none() {
            self.mark();
        }
        self.update_selection(editing_id, |shape| match change {
            StyleChange::Color(v) => shape.style.color = v,
            StyleChange::Opacity(v) => shape.style.opacity = v,
            StyleChange::Fill(v) => shape.style.fill = v,
            StyleChange::Dash(v) => shape.style.dash = v,
            StyleChange::Size(v) => shape.style.size = v,
            StyleChange::Font(v) => shape.style.font = v,
            StyleChange::Align(v) => shape.style.align = v,
            StyleChange::Geo(v) => {
                if let ShapeKind::Geo { geo, .. } = &mut shape.kind {
                    *geo = v;
                }
            }
            StyleChange::HeadStart(v) => {
                if let ShapeKind::Arrow { head_start, .. } = &mut shape.kind {
                    *head_start = v;
                }
            }
            StyleChange::HeadEnd(v) => {
                if let ShapeKind::Arrow { head_end, .. } = &mut shape.kind {
                    *head_end = v;
                }
            }
        });
        if self.editing.is_some() {
            self.sync_edit_layout();
        } else {
            self.commit();
        }
    }

    // --- Clipboard ---

    fn selected_bindings(&self) -> Vec<ArrowBinding> {
        if self.current_page().bindings.is_empty() {
            return Vec::new();
        }
        let selected = id_membership(&self.selection);
        self.current_page()
            .bindings
            .iter()
            .copied()
            .filter(|b| selected(b.arrow) && selected(b.target))
            .collect()
    }

    /// The selected shapes as clipboard text, or the selected text while editing.
    pub fn copy(&self) -> Option<String> {
        if let Some(edit) = &self.editing {
            return edit.editor.selected_text().map(str::to_owned);
        }
        let shapes: Vec<Shape> = self.selected_shapes().into_iter().cloned().collect();
        if shapes.is_empty() {
            return None;
        }
        serde_json::to_string(&ClipboardPayload {
            rsdraw_clipboard: 1,
            bindings: self.selected_bindings(),
            shapes,
        })
        .ok()
    }

    /// Copy, then delete what was copied.
    pub fn cut(&mut self) -> Option<String> {
        let copied = self.copy()?;
        if self.editing.is_some() {
            self.edit_insert("");
        } else {
            self.delete_selection();
        }
        Some(copied)
    }

    /// Paste clipboard text: shapes that this program copied, or plain text.
    pub fn paste(&mut self, clipboard: &str) {
        if self.editing.is_some() {
            self.edit_insert(clipboard);
            return;
        }
        let target = self.camera().to_page(self.viewport.to_rect().center());
        if let Ok(payload) = serde_json::from_str::<ClipboardPayload>(clipboard) {
            if payload.shapes.is_empty() {
                return;
            }
            self.set_tool(Tool::Select);
            self.mark();
            let bounds = bounds_of(payload.shapes.iter().flat_map(|s| s.page_corners()));
            let visible = self.camera().visible(self.viewport);
            // Paste in place when that is on screen, beside the original; otherwise in the
            // middle of the view.
            let offset = if visible.contains_rect(bounds) {
                Vec2::new(20.0, 20.0)
            } else {
                target - bounds.center()
            };
            self.insert_copies(payload.shapes, payload.bindings, offset);
            return;
        }
        let text = clipboard.trim_end();
        if text.is_empty() {
            return;
        }
        self.set_tool(Tool::Select);
        self.mark();
        let mut shape = self.make_shape(
            target,
            ShapeKind::Text {
                text: text.to_owned(),
                w: 0.0,
                h: 0.0,
                scale: 1.0,
                auto_size: true,
            },
        );
        let bounds = shape.local_bounds();
        shape.x -= bounds.width() / 2.0;
        shape.y -= bounds.height() / 2.0;
        let id = self.add_shape(shape);
        self.selection = vec![id];
    }

    // --- View ---

    /// The bounds of every shape on the page.
    pub fn page_bounds(&self) -> Option<Rect> {
        let shapes = &self.current_page().shapes;
        (!shapes.is_empty()).then(|| bounds_of(shapes.iter().flat_map(|s| s.page_corners())))
    }

    /// The bounds of the selection.
    pub fn selection_bounds(&self) -> Option<Rect> {
        let shapes = self.selected_shapes();
        (!shapes.is_empty()).then(|| bounds_of(shapes.iter().flat_map(|s| s.page_corners())))
    }

    /// Zoom one step in around the middle of the view.
    pub fn zoom_in(&mut self) {
        let center = self.viewport.to_rect().center();
        let zoom = self.camera().step_in();
        self.camera_mut().zoom_about(center, zoom);
    }

    /// Zoom one step out around the middle of the view.
    pub fn zoom_out(&mut self) {
        let center = self.viewport.to_rect().center();
        let zoom = self.camera().step_out();
        self.camera_mut().zoom_about(center, zoom);
    }

    /// Zoom to 100%.
    pub fn zoom_reset(&mut self) {
        let center = self.viewport.to_rect().center();
        self.camera_mut().zoom_about(center, 1.0);
    }

    /// Show the whole page.
    pub fn zoom_to_fit(&mut self) {
        if let Some(bounds) = self.page_bounds() {
            let viewport = self.viewport;
            self.camera_mut().fit(bounds, viewport, 128.0, 1.0);
        }
    }

    /// Show the selection.
    pub fn zoom_to_selection(&mut self) {
        if let Some(bounds) = self.selection_bounds() {
            let viewport = self.viewport;
            self.camera_mut().fit(bounds, viewport, 128.0, 8.0);
        }
    }

    /// Switch between the light and the dark theme.
    pub fn toggle_dark(&mut self) {
        self.theme = if self.theme.dark {
            Theme::light()
        } else {
            Theme::dark()
        };
    }

    // --- Pages and files ---

    /// Show the page at `index`.
    pub fn switch_page(&mut self, index: usize) {
        if index >= self.document.pages.len() || index == self.page {
            return;
        }
        self.end_editing();
        self.cancel_interaction();
        self.selection.clear();
        self.hover = None;
        self.page = index;
        self.camera_mut();
    }

    /// Add a page after the last one and show it.
    pub fn add_page(&mut self) {
        self.end_editing();
        self.mark();
        let name = format!("Page {}", self.document.pages.len() + 1);
        self.document.pages.push(Page::new(name));
        self.unsaved = true;
        self.switch_page(self.document.pages.len() - 1);
    }

    /// Delete the page on screen, unless it is the only page.
    pub fn delete_page(&mut self) {
        if self.document.pages.len() < 2 {
            return;
        }
        self.end_editing();
        self.mark();
        self.document.pages.remove(self.page);
        if self.page < self.cameras.len() {
            self.cameras.remove(self.page);
        }
        self.page = self.page.min(self.document.pages.len() - 1);
        self.selection.clear();
        self.unsaved = true;
    }

    /// Replace the document.
    pub fn load(&mut self, document: Document) {
        self.end_editing();
        self.cancel_interaction();
        self.cameras = vec![Camera::default(); document.pages.len()];
        self.document = document;
        self.page = 0;
        self.selection.clear();
        self.hover = None;
        self.history = History::default();
        self.unsaved = false;
        self.tool = Tool::Select;
        // Text sizes depend on the fonts of this build, so measure them again.
        for page in &mut self.document.pages {
            for shape in &mut page.shapes {
                if matches!(shape.kind, ShapeKind::Text { .. }) {
                    refresh_text_size(Arc::make_mut(shape), &mut self.text);
                }
            }
            page.sync_bindings(None);
        }
        self.zoom_to_fit();
    }
}
