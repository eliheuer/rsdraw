// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The document: pages of shapes in drawing order.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::shape::{Shape, ShapeId};

/// One page. Shapes are stored from back to front.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Page {
    /// The name shown in the page menu.
    pub name: String,
    /// The shapes, from back to front.
    pub shapes: Vec<Arc<Shape>>,
}

impl Page {
    /// An empty page.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            shapes: Vec::new(),
        }
    }

    /// The shape with `id`.
    pub fn get(&self, id: ShapeId) -> Option<&Shape> {
        self.shapes.iter().find(|s| s.id == id).map(|s| &**s)
    }

    /// The position of `id` in the drawing order.
    pub fn index_of(&self, id: ShapeId) -> Option<usize> {
        self.shapes.iter().position(|s| s.id == id)
    }

    /// The mutable shape with `id`. The shape is copied first if a history entry shares it.
    pub fn get_mut(&mut self, id: ShapeId) -> Option<&mut Shape> {
        self.shapes
            .iter_mut()
            .find(|s| s.id == id)
            .map(Arc::make_mut)
    }
}

/// The file format version written by this build.
pub const FORMAT_VERSION: u32 = 1;

/// A whole drawing.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Document {
    /// The file format version.
    pub version: u32,
    /// The pages, in menu order.
    pub pages: Vec<Page>,
    /// The next unused shape identity.
    pub next_id: u64,
}

impl PartialEq for Document {
    /// Two documents are equal when they draw the same pages. The identity counter is
    /// left out, so that making a shape and removing it again is not a change.
    fn eq(&self, other: &Self) -> bool {
        self.version == other.version && self.pages == other.pages
    }
}

impl Default for Document {
    fn default() -> Self {
        Self {
            version: FORMAT_VERSION,
            pages: vec![Page::new("Page 1")],
            next_id: 1,
        }
    }
}

impl Document {
    /// A new identity that no shape in this document has.
    pub fn allocate_id(&mut self) -> ShapeId {
        let id = ShapeId(self.next_id);
        self.next_id += 1;
        id
    }

    /// The document as formatted JSON.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a document always serializes")
    }

    /// Read a document from JSON.
    pub fn from_json(json: &str) -> Result<Self, String> {
        let document: Self = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if document.version > FORMAT_VERSION {
            return Err(format!(
                "The file has format version {}. This build reads version {FORMAT_VERSION}.",
                document.version
            ));
        }
        if document.pages.is_empty() {
            return Err("The file has no pages.".into());
        }
        Ok(document)
    }
}

/// The undo and redo stacks. Each entry is a whole document; shapes are shared between
/// entries, so an entry costs one pointer for each shape.
#[derive(Clone, Debug, Default)]
pub struct History {
    undo: Vec<(Document, usize)>,
    redo: Vec<(Document, usize)>,
}

/// The largest number of undo steps kept.
const HISTORY_LIMIT: usize = 500;

impl History {
    /// Record `document` as the state to return to.
    pub fn push(&mut self, document: &Document, page: usize) {
        if self.undo.last().is_some_and(|(last, _)| last == document) {
            return;
        }
        self.undo.push((document.clone(), page));
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// The newest undo entry.
    pub fn peek(&self) -> Option<&Document> {
        self.undo.last().map(|(document, _)| document)
    }

    /// Drop the newest undo entry, for an interaction that changed nothing.
    pub fn discard_last(&mut self) {
        self.undo.pop();
    }

    /// Go back to the newest undo entry and forget the abandoned state.
    pub fn revert(&mut self, document: &mut Document, page: &mut usize) -> bool {
        let Some((previous, previous_page)) = self.undo.pop() else {
            return false;
        };
        *document = previous;
        *page = previous_page.min(document.pages.len() - 1);
        true
    }

    /// Exchange `document` with the newest undo entry.
    pub fn undo(&mut self, document: &mut Document, page: &mut usize) -> bool {
        let Some((previous, previous_page)) = self.undo.pop() else {
            return false;
        };
        self.redo
            .push((std::mem::replace(document, previous), *page));
        *page = previous_page.min(document.pages.len() - 1);
        true
    }

    /// Exchange `document` with the newest redo entry.
    pub fn redo(&mut self, document: &mut Document, page: &mut usize) -> bool {
        let Some((next, next_page)) = self.redo.pop() else {
            return false;
        };
        self.undo.push((std::mem::replace(document, next), *page));
        *page = next_page.min(document.pages.len() - 1);
        true
    }

    /// True when there is a step to undo.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// True when there is a step to redo.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}
