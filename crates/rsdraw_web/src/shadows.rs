// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reuse the rasterized blur of a panel or sticky note across placements.

use std::sync::Arc;

use rsdraw_core::editor::rasterize;
use rsdraw_core::imaging::record::{Glyph, Scene, replay, replay_transformed};
use rsdraw_core::imaging::{
    BlurredRoundedRect, ClipRef, Composite, FillRef, GlyphRunRef, GroupRef, PaintSink, StrokeRef,
};
use rsdraw_core::kurbo::{Affine, Point, Rect, Size};
use rsdraw_core::peniko::{Blob, ImageAlphaType, ImageBrush, ImageData, ImageFormat};

const MAX_ENTRIES: usize = 32;
// Vello CPU also makes a temporary RGBA pixmap for each image draw in a frame.
// Bound both retained images and those per-frame copies on crowded pages.
const CPU_CACHE_PIXELS: usize = 4 * 1024 * 1024;
const CPU_FRAME_PIXELS: usize = 8 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct ShadowCache {
    entries: Vec<(BlurredRoundedRect, ImageBrush)>,
}

impl ShadowCache {
    pub(crate) fn replay_cpu(&mut self, scene: &Scene, sink: &mut dyn PaintSink) {
        replay(
            scene,
            &mut ShadowSink {
                sink,
                cache: self,
                backend: Backend::Cpu {
                    remaining_pixels: CPU_FRAME_PIXELS,
                },
            },
        );
    }

    pub(crate) fn replay_hybrid(
        &mut self,
        scene: &Scene,
        sink: &mut dyn PaintSink,
        transform: Affine,
    ) {
        replay_transformed(
            scene,
            &mut ShadowSink {
                sink,
                cache: self,
                backend: Backend::Hybrid,
            },
            transform,
        );
    }

    fn image(
        &mut self,
        local: BlurredRoundedRect,
        width: u32,
        height: u32,
        cpu: bool,
    ) -> &ImageBrush {
        if let Some(index) = self.entries.iter().position(|(key, _)| *key == local) {
            return &self.entries[index].1;
        }
        if self.entries.len() == MAX_ENTRIES {
            self.entries.remove(0);
        }
        if cpu {
            let mut total = (width * height) as usize
                + self
                    .entries
                    .iter()
                    .map(|(_, brush)| (brush.image.width * brush.image.height) as usize)
                    .sum::<usize>();
            while total > CPU_CACHE_PIXELS {
                let (_, oldest) = self.entries.remove(0);
                total -= (oldest.image.width * oldest.image.height) as usize;
            }
        }
        let mut shadow = Scene::new();
        shadow.blurred_rounded_rect(local);
        let pixels = rasterize(&mut shadow, width, height);
        let (width, height) = pixels.dimensions();
        // Black shadow pixels are already premultiplied. Vello CPU copies each
        // image brush on submission, so skip multiplying its RGB on every draw.
        let alpha_type = if cpu && local.color.components[..3] == [0.0; 3] {
            ImageAlphaType::AlphaPremultiplied
        } else {
            ImageAlphaType::Alpha
        };
        let image = ImageBrush::new(ImageData {
            data: Blob::new(Arc::new(pixels.into_raw())),
            format: ImageFormat::Rgba8,
            alpha_type,
            width,
            height,
        });
        self.entries.push((local, image));
        &self.entries.last().unwrap().1
    }
}

enum Backend {
    Cpu { remaining_pixels: usize },
    Hybrid,
}

struct ShadowSink<'a> {
    sink: &'a mut dyn PaintSink,
    cache: &'a mut ShadowCache,
    backend: Backend,
}

impl PaintSink for ShadowSink<'_> {
    fn push_clip(&mut self, clip: ClipRef<'_>) {
        self.sink.push_clip(clip);
    }
    fn pop_clip(&mut self) {
        self.sink.pop_clip();
    }
    fn push_group(&mut self, group: GroupRef<'_>) {
        self.sink.push_group(group);
    }
    fn pop_group(&mut self) {
        self.sink.pop_group();
    }
    fn fill(&mut self, draw: FillRef<'_>) {
        self.sink.fill(draw);
    }
    fn stroke(&mut self, draw: StrokeRef<'_>) {
        self.sink.stroke(draw);
    }
    fn glyph_run(&mut self, draw: GlyphRunRef<'_>, glyphs: &mut dyn Iterator<Item = Glyph>) {
        self.sink.glyph_run(draw, glyphs);
    }
    fn blurred_rounded_rect(&mut self, draw: BlurredRoundedRect) {
        let pad = (4.0 * draw.std_dev).ceil();
        let origin = draw.rect.origin();
        let size = draw.rect.size() + Size::new(pad * 2.0, pad * 2.0);
        let max_scale = 1024.0 / size.width.max(size.height);
        let scale = match self.backend {
            Backend::Hybrid => max_scale.min(1.0),
            Backend::Cpu { .. } => {
                let [a, b, ..] = draw.transform.as_coeffs();
                // Sample up to three times per standard deviation, rounded up to
                // a power of two so consecutive zoom ticks reuse the same image.
                let density = a.hypot(b).min(3.0 / draw.std_dev).log2().ceil().exp2();
                if max_scale < density.min(1.0) {
                    // Very tall menus would squeeze a narrow blur into a fraction
                    // of a texel. Vello can rasterize their visible portion directly.
                    self.sink.blurred_rounded_rect(draw);
                    return;
                }
                max_scale.min(density)
            }
        };
        let width = (size.width * scale).ceil() as u32;
        let height = (size.height * scale).ceil() as u32;
        let pixels = width as usize * height as usize;
        if let Backend::Cpu { remaining_pixels } = &mut self.backend {
            // The CPU image sampler supports unit alpha. An enclosing opacity
            // group still applies normally to both the cached shadow and the note.
            if pixels > *remaining_pixels || draw.composite.alpha != 1.0 {
                self.sink.blurred_rounded_rect(draw);
                return;
            }
            *remaining_pixels -= pixels;
        }
        let position = draw.transform
            * Affine::translate((origin.x - pad, origin.y - pad))
            * Affine::scale(1.0 / scale);
        let local = BlurredRoundedRect {
            transform: Affine::scale(scale),
            rect: Rect::from_origin_size(Point::new(pad, pad), draw.rect.size()),
            composite: Composite::default(),
            ..draw
        };
        let brush = self.cache.image(
            local,
            width,
            height,
            matches!(self.backend, Backend::Cpu { .. }),
        );
        let size = Size::new(f64::from(brush.image.width), f64::from(brush.image.height));
        self.sink.fill(
            FillRef::new(size.to_rect(), brush.as_ref())
                .transform(position)
                .composite(draw.composite),
        );
    }
}
