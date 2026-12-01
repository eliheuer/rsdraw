// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The camera: which part of the page the viewport shows.

use kurbo::{Affine, Point, Rect, Size, Vec2};

/// The zoom levels that the zoom commands step through.
pub const ZOOM_STEPS: [f64; 7] = [0.1, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0];
/// The smallest zoom.
pub const MIN_ZOOM: f64 = 0.1;
/// The largest zoom.
pub const MAX_ZOOM: f64 = 8.0;

/// A pan and a zoom. A page point `p` is drawn at `(p - origin) * zoom`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// The page point at the top left of the viewport.
    pub origin: Point,
    /// Screen pixels for each page unit.
    pub zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            origin: Point::ZERO,
            zoom: 1.0,
        }
    }
}

impl Camera {
    /// The transform from page space to screen space.
    pub fn transform(&self) -> Affine {
        Affine::scale(self.zoom) * Affine::translate(-self.origin.to_vec2())
    }

    /// Map a screen point to the page.
    pub fn to_page(&self, screen: Point) -> Point {
        self.origin + screen.to_vec2() / self.zoom
    }

    /// Map a page point to the screen.
    pub fn to_screen(&self, page: Point) -> Point {
        ((page - self.origin) * self.zoom).to_point()
    }

    /// Move the view by a distance in screen pixels.
    pub fn pan(&mut self, screen_delta: Vec2) {
        self.origin -= screen_delta / self.zoom;
    }

    /// Set the zoom and keep the page point under `screen` in place.
    pub fn zoom_about(&mut self, screen: Point, zoom: f64) {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let anchor = self.to_page(screen);
        self.zoom = zoom;
        self.origin = anchor - screen.to_vec2() / zoom;
    }

    /// The next zoom step above the current zoom.
    pub fn step_in(&self) -> f64 {
        ZOOM_STEPS
            .iter()
            .copied()
            .find(|z| *z > self.zoom * 1.001)
            .unwrap_or(MAX_ZOOM)
    }

    /// The next zoom step below the current zoom.
    pub fn step_out(&self) -> f64 {
        ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|z| *z < self.zoom * 0.999)
            .unwrap_or(MIN_ZOOM)
    }

    /// The page rectangle visible in a viewport of `size`.
    pub fn visible(&self, size: Size) -> Rect {
        Rect::from_origin_size(self.origin, size / self.zoom)
    }

    /// Show `bounds` centered in a viewport of `size`, with `inset` pixels around it.
    pub fn fit(&mut self, bounds: Rect, size: Size, inset: f64, max_zoom: f64) {
        if bounds.width() <= 0.0 && bounds.height() <= 0.0 {
            return;
        }
        let available = Size::new(
            (size.width - inset * 2.0).max(1.0),
            (size.height - inset * 2.0).max(1.0),
        );
        let zoom = (available.width / bounds.width().max(1.0))
            .min(available.height / bounds.height().max(1.0))
            .clamp(MIN_ZOOM, max_zoom);
        self.zoom = zoom;
        self.origin = bounds.center() - (size / zoom).to_vec2() / 2.0;
    }
}
