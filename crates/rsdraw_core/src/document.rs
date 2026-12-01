// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The document: pages of shapes in drawing order.

use std::sync::Arc;

use kurbo::Point;
use serde::{Deserialize, Serialize};

use crate::shape::{Shape, ShapeId};

/// A connection from an arrow endpoint to a normalized point inside another shape.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArrowBinding {
    /// Identity of the connector.
    pub arrow: ShapeId,
    /// True for the tip, false for the tail.
    pub end: bool,
    /// Identity of the attached shape on the same page.
    pub target: ShapeId,
    /// Position relative to the target’s local bounding rectangle, from zero to one.
    pub anchor: Point,
}

/// One page. Shapes are stored from back to front.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Page {
    /// The name shown in the page menu.
    pub name: String,
    /// Arrow endpoint attachments on this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bindings: Vec<ArrowBinding>,
    /// The shapes, from back to front.
    pub shapes: Vec<Arc<Shape>>,
}

impl Page {
    /// An empty page.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            shapes: Vec::new(),
            bindings: Vec::new(),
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

    fn matches_snapshot(&self, other: &Self) -> bool {
        self.name == other.name
            && self.bindings == other.bindings
            && self.shapes.len() == other.shapes.len()
            && self.shapes.iter().zip(&other.shapes).all(|(a, b)| {
                // A shared allocation still holds the exact shape recorded in history.
                Arc::ptr_eq(a, b) || **a == **b
            })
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
    /// Whether the current drawing matches the newest undo entry, ignoring the ID counter.
    pub(crate) fn matches_last(&self, document: &Document) -> bool {
        self.peek().is_some_and(|last| {
            last.version == document.version
                && last.pages.len() == document.pages.len()
                && last
                    .pages
                    .iter()
                    .zip(&document.pages)
                    .all(|(a, b)| a.matches_snapshot(b))
        })
    }

    /// Record `document` as the state to return to.
    pub fn push(&mut self, document: &Document, page: usize) {
        if self.matches_last(document) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::freehand::InkPoint;
    use crate::shape::ShapeKind;

    fn ink_document() -> Document {
        let mut document = Document::default();
        for _ in 0..2 {
            let id = document.allocate_id();
            document.pages[0].shapes.push(Arc::new(Shape {
                id,
                x: 0.0,
                y: 0.0,
                rotation: 0.0,
                style: Default::default(),
                seed: 0,
                kind: ShapeKind::Draw {
                    points: vec![InkPoint::new(1.0, 2.0)],
                    closed: false,
                    complete: true,
                },
            }));
        }
        document
    }

    #[test]
    fn history_checks_detached_shapes_by_value_and_keeps_shared_ink() {
        let mut document = ink_document();
        let mut history = History::default();
        history.push(&document, 0);
        document.allocate_id();
        let last = &mut document.pages[0].shapes[1];
        Arc::make_mut(last);
        assert!(!Arc::ptr_eq(
            last,
            &history.peek().unwrap().pages[0].shapes[1]
        ));
        assert!(history.matches_last(&document));

        let edited = Arc::make_mut(&mut document.pages[0].shapes[1]);
        let ShapeKind::Draw { points, .. } = &mut edited.kind else {
            unreachable!()
        };
        points[0].x = 3.0;
        assert!(!history.matches_last(&document));
        history.push(&document, 0);
        assert_eq!(history.undo.len(), 2);
        assert!(Arc::ptr_eq(
            &history.undo[0].0.pages[0].shapes[0],
            &history.undo[1].0.pages[0].shapes[0],
        ));
    }

    #[test]
    fn history_recognizes_an_unchanged_allocation_with_a_nan() {
        let mut document = ink_document();
        Arc::make_mut(&mut document.pages[0].shapes[0]).rotation = f64::NAN;
        let mut history = History::default();
        history.push(&document, 0);
        assert_ne!(&document, history.peek().unwrap());
        assert!(history.matches_last(&document));
    }
}
