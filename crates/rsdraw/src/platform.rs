// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Desktop file dialogs, document storage and system clipboard.

use std::path::PathBuf;

use crate::app::{Action, App};
use rsdraw_core::document::Document;

pub(crate) struct Platform {
    headless: bool,
    clipboard: Option<copypasta::ClipboardContext>,
    local_clipboard: String,
}

impl Platform {
    pub(crate) fn new(headless: bool) -> Self {
        Self {
            headless,
            clipboard: None,
            local_clipboard: String::new(),
        }
    }

    pub(crate) fn write_clipboard(&mut self, text: String) {
        use copypasta::ClipboardProvider as _;
        if !self.headless {
            if self.clipboard.is_none() {
                self.clipboard = copypasta::ClipboardContext::new().ok();
            }
            if let Some(clipboard) = &mut self.clipboard
                && clipboard.set_contents(text.clone()).is_ok()
            {
                return;
            }
        }
        self.local_clipboard = text;
    }

    fn read_clipboard(&mut self) -> String {
        use copypasta::ClipboardProvider as _;
        if !self.headless {
            if self.clipboard.is_none() {
                self.clipboard = copypasta::ClipboardContext::new().ok();
            }
            if let Some(clipboard) = &mut self.clipboard
                && let Ok(text) = clipboard.get_contents()
            {
                return text;
            }
        }
        self.local_clipboard.clone()
    }
}

impl App {
    pub(crate) fn request_new(&mut self) {
        self.new_document();
    }

    pub(crate) fn paste_clipboard(&mut self) {
        let text = self.platform.read_clipboard();
        self.editor.paste(&text);
    }

    pub(crate) fn open_path(&mut self, path: PathBuf) {
        let result = std::fs::read_to_string(&path)
            .map_err(|error| error.to_string())
            .and_then(|json| Document::from_json(&json));
        match result {
            Ok(document) => {
                self.editor.load(document);
                self.path = Some(path);
                self.notice = None;
            }
            Err(error) => {
                self.notice = Some(format!("Could not open {}: {error}", path.display()));
            }
        }
    }

    fn save_to(&mut self, path: PathBuf) {
        match std::fs::write(&path, self.editor.document.to_json()) {
            Ok(()) => {
                self.editor.unsaved = false;
                self.path = Some(path);
                self.notice = None;
            }
            Err(error) => {
                self.notice = Some(format!("Could not save {}: {error}", path.display()));
            }
        }
    }

    pub(crate) fn file_action(&mut self, action: Action) {
        match action {
            Action::Open => {
                if self.platform.headless {
                    return;
                }
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("rsdraw drawing", &["rsdraw", "json"])
                    .pick_file()
                {
                    self.open_path(path);
                }
            }
            Action::Save | Action::SaveAs => {
                let known = if action == Action::Save {
                    self.path.clone()
                } else {
                    None
                };
                let path = known.or_else(|| {
                    if self.platform.headless {
                        return None;
                    }
                    rfd::FileDialog::new()
                        .add_filter("rsdraw drawing", &["rsdraw"])
                        .set_file_name("Untitled.rsdraw")
                        .save_file()
                });
                if let Some(path) = path {
                    self.save_to(path);
                }
            }
            Action::ExportPng => {
                let Some(image) = self.editor.export_image(2.0) else {
                    self.notice = Some("There is nothing to export.".into());
                    return;
                };
                if self.platform.headless {
                    return;
                }
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("PNG image", &["png"])
                    .set_file_name("drawing.png")
                    .save_file()
                    && let Err(error) = image.save(&path)
                {
                    self.notice = Some(format!("Could not export {}: {error}", path.display()));
                }
            }
            _ => unreachable!("only file actions reach the desktop host"),
        }
    }
}
