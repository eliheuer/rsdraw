// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Requests handled by the browser shell after a toolbar or keyboard command.

use crate::app::{Action, App};

#[derive(Default)]
pub(crate) struct Platform {
    pub(crate) request: Option<&'static str>,
    pub(crate) clipboard: String,
}

impl Platform {
    pub(crate) fn new(_headless: bool) -> Self {
        Self::default()
    }

    pub(crate) fn write_clipboard(&mut self, text: String) {
        self.clipboard = text;
        self.request = Some("copy");
    }
}

impl App {
    pub(crate) fn request_new(&mut self) {
        self.platform.request = Some("new");
    }

    pub(crate) fn paste_clipboard(&mut self) {
        self.platform.request = Some("paste");
    }

    pub(crate) fn file_action(&mut self, action: Action) {
        self.platform.request = Some(match action {
            Action::Open => "open",
            Action::Save => "save",
            Action::SaveAs => "saveAs",
            Action::ExportPng => "export",
            _ => unreachable!("only file actions reach the browser host"),
        });
    }
}
