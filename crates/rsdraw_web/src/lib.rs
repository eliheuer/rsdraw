// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Browser bindings for the same canvas, toolbar and menus as the desktop host.

#![cfg(target_arch = "wasm32")]

#[path = "../../rsdraw/src/app.rs"]
mod app;
#[path = "../../rsdraw/src/icons.rs"]
mod icons;
mod pan_cache;
mod platform;
mod renderer;
mod shadows;

use std::io::Cursor as IoCursor;
use std::path::PathBuf;

use app::App;
use imaging_vello_cpu::VelloCpuRenderer;
use rsdraw_core::document::Document;
use rsdraw_core::editor::{Cursor, Key, Modifiers, PointerButton};
use rsdraw_core::image::ImageFormat;
use rsdraw_core::imaging::record::Scene;
use rsdraw_core::imaging::render::ImageRenderer as _;
use rsdraw_core::imaging::{PaintSink, Painter};
use rsdraw_core::kurbo::{Affine, Point, Size, Vec2};
use wasm_bindgen::{Clamped, JsCast as _, prelude::*};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, ImageData};

fn modifiers(mask: u8) -> Modifiers {
    Modifiers {
        shift: mask & 1 != 0,
        alt: mask & 2 != 0,
        command: mask & 4 != 0,
    }
}

fn button(which: u8) -> PointerButton {
    match which {
        1 => PointerButton::Middle,
        2 => PointerButton::Secondary,
        _ => PointerButton::Primary,
    }
}

fn key(name: &str, mods: Modifiers) -> Option<Key> {
    Some(match name {
        " " => Key::Space,
        "Escape" => Key::Escape,
        "Enter" => Key::Enter,
        "Backspace" => Key::Backspace,
        "Delete" => Key::Delete,
        "Tab" => Key::Tab,
        "ArrowLeft" => Key::Left,
        "ArrowRight" => Key::Right,
        "ArrowUp" => Key::Up,
        "ArrowDown" => Key::Down,
        "Home" => Key::Home,
        "End" => Key::End,
        _ => {
            let mut chars = name.chars();
            let c = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            Key::Char(if mods.command {
                c.to_ascii_lowercase()
            } else {
                c
            })
        }
    })
}

#[wasm_bindgen]
pub struct WebApp {
    app: App,
    cpu: Option<VelloCpuRenderer>,
    cpu_shadows: shadows::ShadowCache,
}

impl WebApp {
    pub(crate) fn scene(&mut self, dpr: f64) -> Scene {
        let mut frame = Scene::new();
        self.app.paint(&mut Painter::new(&mut frame));
        Self::scale_scene(frame, dpr)
    }

    fn scale_scene(frame: Scene, dpr: f64) -> Scene {
        if dpr == 1.0 {
            return frame;
        }
        let mut scaled = Scene::new();
        scaled.append_transformed(&frame, Affine::scale(dpr));
        scaled
    }
}

impl Default for WebApp {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
impl WebApp {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        console_error_panic_hook::set_once();
        let mut app = App::new(false);
        app.editor.theme = rsdraw_core::style::Theme::dark();
        Self {
            app,
            cpu: None,
            cpu_shadows: shadows::ShadowCache::default(),
        }
    }

    #[wasm_bindgen(js_name = isDark)]
    pub fn is_dark(&self) -> bool {
        self.app.editor.theme.dark
    }

    pub fn resize(&mut self, width: f64, height: f64) {
        self.app.resize(Size::new(width.max(1.0), height.max(1.0)));
    }

    #[wasm_bindgen(js_name = paintCpu)]
    pub fn paint_cpu(&mut self, canvas: &HtmlCanvasElement, dpr: f64) -> Result<(), JsValue> {
        let (width, height) = (canvas.width(), canvas.height());
        if width == 0
            || height == 0
            || width > 16384
            || height > 16384
            || !dpr.is_finite()
            || dpr <= 0.0
        {
            return Err(JsValue::from_str(
                "Expected canvas dimensions between 1 and 16384 pixels and a positive, finite pixel ratio.",
            ));
        }
        let context = canvas
            .get_context("2d")?
            .ok_or("Canvas2D is unavailable")?
            .dyn_into::<CanvasRenderingContext2d>()?;
        let scene = self.scene(dpr);
        let renderer = self
            .cpu
            .get_or_insert_with(|| VelloCpuRenderer::new(width as u16, height as u16));
        let mut paint = |sink: &mut dyn PaintSink| self.cpu_shadows.replay_cpu(&scene, sink);
        let image = renderer
            .render_source(&mut paint, width, height)
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        let pixels =
            ImageData::new_with_u8_clamped_array_and_sh(Clamped(&image.data), width, height)?;
        context.put_image_data(&pixels, 0.0, 0.0)
    }

    #[wasm_bindgen(js_name = pointerDown)]
    pub fn pointer_down(&mut self, x: f64, y: f64, which: u8, mask: u8, clicks: u8) {
        self.app
            .pointer_down(Point::new(x, y), button(which), modifiers(mask), clicks);
    }

    #[wasm_bindgen(js_name = pointerMove)]
    pub fn pointer_move(&mut self, x: f64, y: f64, mask: u8) -> bool {
        self.app.pointer_move(Point::new(x, y), modifiers(mask))
    }

    #[wasm_bindgen(js_name = pointerUp)]
    pub fn pointer_up(&mut self, x: f64, y: f64, which: u8, mask: u8) {
        self.app
            .pointer_up(Point::new(x, y), button(which), modifiers(mask));
    }

    #[wasm_bindgen(js_name = pointerLeave)]
    pub fn pointer_leave(&mut self) {
        self.app.pointer_left();
    }

    #[wasm_bindgen(js_name = pointerCancel)]
    pub fn pointer_cancel(&mut self) {
        self.app.pointer_cancel();
    }

    pub fn wheel(&mut self, x: f64, y: f64, dx: f64, dy: f64, mask: u8) {
        self.app
            .wheel(Point::new(x, y), Vec2::new(dx, dy), modifiers(mask));
    }

    pub fn pinch(&mut self, x: f64, y: f64, factor: f64) {
        self.app.pinch(Point::new(x, y), factor);
    }

    #[wasm_bindgen(js_name = keyDown)]
    pub fn key_down(&mut self, name: &str, mask: u8) -> bool {
        let mods = modifiers(mask);
        key(name, mods).is_some_and(|key| self.app.key_down(key, mods))
    }

    #[wasm_bindgen(js_name = keyUp)]
    pub fn key_up(&mut self, name: &str, mask: u8) {
        let mods = modifiers(mask);
        if let Some(key) = key(name, mods) {
            self.app.key_up(key, mods);
        }
    }

    #[wasm_bindgen(js_name = insertText)]
    pub fn insert_text(&mut self, text: &str) {
        if self.is_editing() {
            self.app.editor.paste(text);
        }
    }

    pub fn cursor(&mut self) -> String {
        match self.app.cursor() {
            Cursor::Default => "default",
            Cursor::Cross => "crosshair",
            Cursor::Grab => "grab",
            Cursor::Grabbing => "grabbing",
            Cursor::Text => "text",
            Cursor::Move => "move",
            Cursor::ResizeEw => "ew-resize",
            Cursor::ResizeNs => "ns-resize",
            Cursor::ResizeNwse => "nwse-resize",
            Cursor::ResizeNesw => "nesw-resize",
            Cursor::Rotate => "alias",
        }
        .to_owned()
    }

    #[wasm_bindgen(js_name = needsAnimation)]
    pub fn needs_animation(&self) -> bool {
        self.is_editing() || !self.app.editor.laser.is_empty()
    }

    pub fn tick(&mut self, seconds: f64) -> bool {
        let editor = &mut self.app.editor;
        let laser = !editor.laser.is_empty();
        let was_visible = editor
            .editing
            .as_ref()
            .is_some_and(|edit| edit.caret_visible());
        editor.tick(seconds);
        laser
            || editor
                .editing
                .as_ref()
                .is_some_and(|edit| edit.caret_visible())
                != was_visible
    }

    #[wasm_bindgen(js_name = isEditing)]
    pub fn is_editing(&self) -> bool {
        self.app.editor.editing.is_some()
    }

    #[wasm_bindgen(js_name = takeRequest)]
    pub fn take_request(&mut self) -> String {
        self.app.platform.request.take().unwrap_or("").to_owned()
    }

    #[wasm_bindgen(js_name = newDocument)]
    pub fn new_document(&mut self) {
        self.app.new_document();
    }

    #[wasm_bindgen(js_name = documentJson)]
    pub fn document_json(&self) -> String {
        self.app.editor.document.to_json()
    }

    #[wasm_bindgen(js_name = loadDocument)]
    pub fn load_document(&mut self, json: &str, filename: &str) -> Result<(), JsValue> {
        let doc = Document::from_json(json).map_err(|err| JsValue::from_str(&err))?;
        self.app.pointer_cancel();
        self.app.editor.load(doc);
        self.mark_saved(filename);
        self.app.notice = None;
        Ok(())
    }

    #[wasm_bindgen(js_name = markSaved)]
    pub fn mark_saved(&mut self, filename: &str) {
        self.app.path = (!filename.is_empty()).then(|| PathBuf::from(filename));
        self.app.editor.unsaved = false;
    }

    pub fn title(&self) -> String {
        self.app.title()
    }

    #[wasm_bindgen(js_name = isDirty)]
    pub fn is_dirty(&self) -> bool {
        self.app.editor.unsaved
    }

    #[wasm_bindgen(js_name = clipboardText)]
    pub fn clipboard_text(&self) -> String {
        self.app.platform.clipboard.clone()
    }

    #[wasm_bindgen(js_name = pasteText)]
    pub fn paste_text(&mut self, text: &str) {
        self.app.editor.paste(text);
    }

    #[wasm_bindgen(js_name = exportPng)]
    pub fn export_png(&mut self) -> Result<Vec<u8>, JsValue> {
        let Some(image) = self.app.editor.export_image(2.0) else {
            self.app.notice = Some("There is nothing to export.".into());
            return Ok(Vec::new());
        };
        let mut data = IoCursor::new(Vec::new());
        image
            .write_to(&mut data, ImageFormat::Png)
            .map_err(|err| JsValue::from_str(&err.to_string()))?;
        Ok(data.into_inner())
    }

    #[wasm_bindgen(js_name = setNotice)]
    pub fn set_notice(&mut self, message: &str) {
        self.app.notice = (!message.is_empty()).then(|| message.to_owned());
    }
}
