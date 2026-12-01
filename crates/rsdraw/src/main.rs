// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! rsdraw: an infinite canvas whiteboard built on the Linebender stack.

mod app;
mod icons;
mod widget;

use std::path::PathBuf;
use std::process::ExitCode;

use rsdraw_core::editor::rasterize;
use rsdraw_core::imaging::Painter;
use rsdraw_core::imaging::record::{Scene, replay_transformed};
use rsdraw_core::kurbo::{Affine, Size};
use winit::dpi::LogicalSize;
use xilem::{AppState, EventLoop, WindowId, Xilem, window};

use crate::app::App;
use crate::widget::{WindowState, canvas};

const USAGE: &str = "\
Usage: rsdraw [FILE]
       rsdraw --screenshot OUTPUT.png [--size WIDTHxHEIGHT] [--scale N] [FILE]

With FILE, opens that drawing. With --screenshot, renders one frame of the
application to a PNG file without opening a window.";

impl AppState for WindowState {
    fn keep_running(&self) -> bool {
        self.running
    }
}

/// Render one frame of the whole application to an image, with no window.
pub(crate) fn render(app: &mut App, scale: f64) -> rsdraw_core::image::RgbaImage {
    let mut frame = Scene::new();
    app.paint(&mut Painter::new(&mut frame));
    let mut scaled = Scene::new();
    replay_transformed(&frame, &mut scaled, Affine::scale(scale));
    rasterize(
        &mut scaled,
        (app.size.width * scale).ceil() as u32,
        (app.size.height * scale).ceil() as u32,
    )
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut file: Option<PathBuf> = None;
    let mut screenshot: Option<PathBuf> = None;
    let mut size = Size::new(1280.0, 800.0);
    let mut scale = 2.0;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--screenshot" => screenshot = args.next().map(PathBuf::from),
            "--size" => {
                let parsed = args.next().and_then(|value| {
                    let (w, h) = value.split_once('x')?;
                    Some(Size::new(w.parse().ok()?, h.parse().ok()?))
                });
                match parsed {
                    Some(parsed) => size = parsed,
                    None => {
                        eprintln!("--size takes WIDTHxHEIGHT, for example 1280x800.\n\n{USAGE}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            "--scale" => match args.next().and_then(|value| value.parse().ok()) {
                Some(parsed) => scale = parsed,
                None => {
                    eprintln!("--scale takes a number, for example 2.\n\n{USAGE}");
                    return ExitCode::FAILURE;
                }
            },
            other if other.starts_with('-') => {
                eprintln!("Unknown option {other}.\n\n{USAGE}");
                return ExitCode::FAILURE;
            }
            other => file = Some(PathBuf::from(other)),
        }
    }

    if let Some(output) = screenshot {
        let mut app = App::new(true);
        app.resize(size);
        if let Some(file) = file {
            app.open_path(file);
            if let Some(notice) = &app.notice {
                eprintln!("{notice}");
                return ExitCode::FAILURE;
            }
        }
        return match render(&mut app, scale).save(&output) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Could not write {}: {error}", output.display());
                ExitCode::FAILURE
            }
        };
    }

    let state = WindowState {
        title: "Untitled - rsdraw".into(),
        running: true,
    };
    let window_id = WindowId::next();
    let application = Xilem::new(state, move |state: &mut WindowState| {
        let view =
            window(window_id, state.title.clone(), canvas(file.clone())).with_options(|options| {
                options
                    .with_initial_inner_size(LogicalSize::new(1280.0, 800.0))
                    .with_min_inner_size(LogicalSize::new(640.0, 480.0))
                    .on_close(|state: &mut WindowState| state.running = false)
            });
        std::iter::once(view)
    });
    match application.run_in(EventLoop::with_user_event()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("The window could not start: {error}");
            ExitCode::FAILURE
        }
    }
}
