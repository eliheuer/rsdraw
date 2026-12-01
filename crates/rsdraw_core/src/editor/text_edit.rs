// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Editing the text of a shape with Parley's plain text editor.

use kurbo::Point;
use parley::{PlainEditor, PlainEditorDriver};

use super::input::Key;
use super::{Editor, Modifiers};
use crate::label::{LabelBox, label_box};
use crate::shape::{ShapeId, ShapeKind};
use crate::text::{Ink, TextSpec, parley_alignment};

/// An open text editing session on one shape.
pub struct TextEdit {
    /// The shape whose text is edited.
    pub shape: ShapeId,
    /// The Parley editor that holds the text, the caret and the selection.
    pub editor: PlainEditor<Ink>,
    /// The layout settings that the editor has now.
    spec: Option<TextSpec>,
    /// Seconds since the last input, for the caret blink.
    pub idle: f64,
}

impl TextEdit {
    /// True while the caret is in the visible half of its blink.
    pub fn caret_visible(&self) -> bool {
        self.idle.rem_euclid(1.0) < 0.5
    }
}

impl Editor {
    /// The placement of the text that is being edited.
    pub fn edit_label(&mut self) -> Option<LabelBox> {
        let id = self.editing.as_ref()?.shape;
        let shape = self.document.pages[self.page].get(id)?;
        label_box(shape, &mut self.text)
    }

    /// Start editing the text of `id`.
    pub fn begin_editing(&mut self, id: ShapeId, select_all: bool) {
        self.end_editing();
        self.edit_shape(id, select_all, true);
    }

    /// Start editing. With `mark` false, the edit joins the undo step that the caller
    /// has already marked.
    pub(crate) fn edit_shape(&mut self, id: ShapeId, select_all: bool, mark: bool) {
        let Some(text) = self.shape(id).and_then(|s| s.text()) else {
            return;
        };
        let mut editor = PlainEditor::new(16.0);
        editor.set_text(text);
        if mark {
            self.mark();
        }
        self.editing = Some(TextEdit {
            shape: id,
            editor,
            spec: None,
            idle: 0.0,
        });
        self.selection = vec![id];
        self.sync_edit_layout();
        if let Some(edit) = &mut self.editing {
            let mut driver = edit
                .editor
                .driver(&mut self.text.font_cx, &mut self.text.layout_cx);
            if select_all {
                driver.select_all();
            } else {
                driver.move_to_text_end();
            }
        }
    }

    /// Finish editing. A text shape that is left empty is removed.
    pub fn end_editing(&mut self) {
        let Some(edit) = self.editing.take() else {
            return;
        };
        let id = edit.shape;
        let empty_text_shape = self.shape(id).is_some_and(
            |shape| matches!(&shape.kind, ShapeKind::Text { text, .. } if text.trim().is_empty()),
        );
        if empty_text_shape {
            self.page_mut().shapes.retain(|s| s.id != id);
            self.page_mut().bindings.retain(|b| b.target != id);
            self.selection.retain(|selected| *selected != id);
        }
        self.commit();
    }

    /// Copy a text edit into the shape and update its layout.
    fn sync_edit_text(&mut self) {
        let Some(edit) = &self.editing else {
            return;
        };
        let id = edit.shape;
        let text = edit.editor.raw_text().to_owned();
        self.update(id, |shape| {
            if let Some(target) = shape.text_mut() {
                *target = text;
            }
        });
        self.sync_edit_layout();
    }

    /// Give the editor the layout settings of the shape.
    pub(crate) fn sync_edit_layout(&mut self) {
        let Some(label) = self.edit_label() else {
            return;
        };
        let Some(edit) = &mut self.editing else {
            return;
        };
        if edit.spec != Some(label.spec) {
            edit.spec = Some(label.spec);
            let set = edit.editor.edit_styles();
            for style in self.text.styles(&label.spec) {
                set.insert(style);
            }
            edit.editor
                .set_width(label.spec.max_width.map(|w| w as f32));
            edit.editor
                .set_alignment(parley_alignment(label.spec.align));
        }
        edit.editor
            .refresh_layout(&mut self.text.font_cx, &mut self.text.layout_cx);
        edit.idle = 0.0;
    }

    /// Replace the selected text with `text`.
    pub(crate) fn edit_insert(&mut self, text: &str) {
        if let Some(edit) = &mut self.editing {
            edit.editor
                .driver(&mut self.text.font_cx, &mut self.text.layout_cx)
                .insert_or_replace_selection(text);
            self.sync_edit_text();
        }
    }

    /// Handle a key while editing. Returns true when the key was used.
    pub(crate) fn edit_key(&mut self, key: Key, mods: Modifiers) -> bool {
        if key == Key::Escape || (key == Key::Enter && mods.command) {
            self.end_editing();
            return true;
        }
        let Some(edit) = &mut self.editing else {
            return false;
        };
        let mut driver = edit
            .editor
            .driver(&mut self.text.font_cx, &mut self.text.layout_cx);
        if apply_text_key(&mut driver, key, mods) {
            self.sync_edit_text();
            return true;
        }
        let word = mods.alt;
        match key {
            Key::Left => match (mods.shift, mods.command, word) {
                (true, true, _) => driver.select_to_line_start(),
                (false, true, _) => driver.move_to_line_start(),
                (true, _, true) => driver.select_word_left(),
                (false, _, true) => driver.move_word_left(),
                (true, ..) => driver.select_left(),
                (false, ..) => driver.move_left(),
            },
            Key::Right => match (mods.shift, mods.command, word) {
                (true, true, _) => driver.select_to_line_end(),
                (false, true, _) => driver.move_to_line_end(),
                (true, _, true) => driver.select_word_right(),
                (false, _, true) => driver.move_word_right(),
                (true, ..) => driver.select_right(),
                (false, ..) => driver.move_right(),
            },
            Key::Up => match (mods.shift, mods.command) {
                (true, true) => driver.select_to_text_start(),
                (false, true) => driver.move_to_text_start(),
                (true, false) => driver.select_up(),
                (false, false) => driver.move_up(),
            },
            Key::Down => match (mods.shift, mods.command) {
                (true, true) => driver.select_to_text_end(),
                (false, true) => driver.move_to_text_end(),
                (true, false) => driver.select_down(),
                (false, false) => driver.move_down(),
            },
            Key::Home if mods.shift => driver.select_to_line_start(),
            Key::Home => driver.move_to_line_start(),
            Key::End if mods.shift => driver.select_to_line_end(),
            Key::End => driver.move_to_line_end(),
            Key::Char('a') if mods.command => driver.select_all(),
            // The host handles copy, cut, paste, undo and redo.
            _ => return false,
        }
        edit.idle = 0.0;
        true
    }

    /// Move the caret to a page point, or extend the selection to it.
    pub(crate) fn edit_pointer(&mut self, page: Point, extend: bool, clicks: u8) {
        let Some(label) = self.edit_label() else {
            return;
        };
        let Some(id) = self.editing.as_ref().map(|edit| edit.shape) else {
            return;
        };
        let Some(transform) = self.shape(id).map(|shape| shape.transform()) else {
            return;
        };
        let local = transform.inverse() * page - label.origin.to_vec2();
        let (x, y) = (local.x as f32, local.y as f32);
        if let Some(edit) = &mut self.editing {
            let mut driver = edit
                .editor
                .driver(&mut self.text.font_cx, &mut self.text.layout_cx);
            match (extend, clicks) {
                (true, _) => driver.extend_selection_to_point(x, y),
                (false, 2) => driver.select_word_at_point(x, y),
                (false, 3..) => driver.select_hard_line_at_point(x, y),
                (false, _) => driver.move_to_point(x, y),
            }
            edit.idle = 0.0;
        }
    }
}

/// Apply a key that inserts or deletes text. Navigation only changes the selection.
fn apply_text_key(driver: &mut PlainEditorDriver<'_, Ink>, key: Key, mods: Modifiers) -> bool {
    match key {
        Key::Enter => driver.insert_or_replace_selection("\n"),
        Key::Tab => driver.insert_or_replace_selection("\t"),
        Key::Backspace if mods.command => {
            driver.select_to_line_start();
            driver.delete_selection();
        }
        Key::Backspace if mods.alt => driver.backdelete_word(),
        Key::Backspace => driver.backdelete(),
        Key::Delete if mods.alt => driver.delete_word(),
        Key::Delete => driver.delete(),
        Key::Char(c) if !mods.command => {
            let mut buffer = [0_u8; 4];
            driver.insert_or_replace_selection(c.encode_utf8(&mut buffer));
        }
        Key::Space => driver.insert_or_replace_selection(" "),
        _ => return false,
    }
    true
}
