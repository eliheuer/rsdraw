// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The rsdraw engine: the document model, the tools and the canvas renderer.
//!
//! This crate has no window, no event loop and no widget toolkit. A host passes it
//! pointer and keyboard input and asks it to paint through an [`imaging::Painter`].

pub mod camera;
pub mod document;
pub mod editor;
pub mod freehand;
pub mod geo;
pub mod label;
pub mod render;
pub mod shape;
pub mod style;
pub mod text;

pub use editor::Editor;
pub use image;
pub use imaging;
pub use kurbo;
pub use peniko;
