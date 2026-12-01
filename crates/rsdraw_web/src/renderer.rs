// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A Vello Hybrid presenter for WebGPU and WebGL2 canvas surfaces.

use std::sync::Arc;

use imaging_vello_hybrid::{VelloHybridRenderer, VelloHybridSceneSink};
use rsdraw_core::editor::rasterize;
use rsdraw_core::imaging::record::{Glyph, Scene, replay};
use rsdraw_core::imaging::{
    BlurredRoundedRect, ClipRef, Composite, FillRef, GlyphRunRef, GroupRef, PaintSink, StrokeRef,
};
use rsdraw_core::kurbo::{Affine, Point, Rect, Size};
use rsdraw_core::peniko::{Blob, ImageAlphaType, ImageBrush, ImageData, ImageFormat};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use crate::WebApp;

#[wasm_bindgen(
    inline_js = "export function notifyLoss(generation) { queueMicrotask(() => window.dispatchEvent(new CustomEvent('rsdraw-device-lost', {detail: generation}))); }"
)]
extern "C" {
    #[wasm_bindgen(js_name = notifyLoss)]
    fn notify_loss(generation: u32);
}

/// The browser host can replace this surface without replacing the editor.
#[wasm_bindgen]
pub struct GpuPresenter {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    hybrid: VelloHybridRenderer,
    native: vello_hybrid::Scene,
    shadows: Vec<(BlurredRoundedRect, ImageBrush)>,
}

#[wasm_bindgen]
impl GpuPresenter {
    /// Initialize just the requested backend so the host can report and retry it.
    pub async fn open(
        canvas: HtmlCanvasElement,
        backend: &str,
        generation: u32,
    ) -> Result<GpuPresenter, JsError> {
        let backends = match backend {
            "webgpu" => wgpu::Backends::BROWSER_WEBGPU,
            "webgl2" => wgpu::Backends::GL,
            _ => return Err(JsError::new("Expected webgpu or webgl2")),
        };
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends,
            ..Default::default()
        });
        let surface = instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await?;
        let mut config = surface
            .get_default_config(&adapter, 1, 1)
            .ok_or_else(|| JsError::new("No compatible canvas configuration"))?;
        // Imaging's hybrid pipelines target non-sRGB RGBA8.
        config.format = wgpu::TextureFormat::Rgba8Unorm;
        if !surface
            .get_capabilities(&adapter)
            .formats
            .contains(&config.format)
        {
            return Err(JsError::new("This canvas does not expose an RGBA8 surface"));
        }
        let available = adapter.limits();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("rsdraw canvas"),
                required_limits: wgpu::Limits {
                    max_texture_dimension_2d: available.max_texture_dimension_2d,
                    max_buffer_size: available.max_buffer_size,
                    ..wgpu::Limits::downlevel_webgl2_defaults()
                },
                ..Default::default()
            })
            .await?;
        if backends == wgpu::Backends::BROWSER_WEBGPU {
            device.set_device_lost_callback(move |_, _| notify_loss(generation));
        }
        let hybrid = VelloHybridRenderer::new(device.clone(), queue);
        surface.configure(&device, &config);
        Ok(Self {
            surface,
            config,
            device,
            hybrid,
            native: vello_hybrid::Scene::new(1, 1),
            shadows: Vec::new(),
        })
    }

    #[wasm_bindgen(getter, js_name = maxDimension)]
    pub fn max_dimension(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d.min(16_384)
    }

    /// Record the common editor scene and draw it directly to a surface texture.
    pub fn paint(
        &mut self,
        app: &mut WebApp,
        width: u32,
        height: u32,
        dpr: f64,
    ) -> Result<(), JsError> {
        if width.min(height) == 0
            || width.max(height) > self.max_dimension()
            || !dpr.is_finite()
            || dpr <= 0.0
        {
            return Err(JsError::new(
                "Invalid canvas dimensions or pixel ratio for this device",
            ));
        }
        if (width, height) != (self.config.width, self.config.height) {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
            self.native = vello_hybrid::Scene::new(width as u16, height as u16);
        } else {
            self.native.reset();
        }
        let frame = self.surface.get_current_texture()?;
        let scene = app.scene(dpr);
        let mut sink = VelloHybridSceneSink::with_renderer(&mut self.native, &mut self.hybrid);
        replay(
            &scene,
            &mut ShadowSink {
                sink: &mut sink,
                shadows: &mut self.shadows,
            },
        );
        sink.finish()?;
        let view = frame.texture.create_view(&Default::default());
        self.hybrid
            .render_to_texture_view(&self.native, &view, width, height)?;
        frame.present();
        Ok(())
    }
}

/// Vello Hybrid 0.0.7 handles the editor's drawing primitives except blurred
/// rounded rectangles. Only their small shadow images need CPU rasterization.
struct ShadowSink<'a, 'scene> {
    sink: &'a mut VelloHybridSceneSink<'scene>,
    shadows: &'a mut Vec<(BlurredRoundedRect, ImageBrush)>,
}

impl PaintSink for ShadowSink<'_, '_> {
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
        // A long pages menu can exceed the hybrid image atlas. Limit the shadow
        // texture alone and leave all menu text and geometry at full resolution.
        let scale = (1024.0 / size.width.max(size.height)).min(1.0);
        let position = draw.transform
            * Affine::translate((origin.x - pad, origin.y - pad))
            * Affine::scale(1.0 / scale);
        // Ignore placement when caching. All notes can reuse the same shadow as the
        // user pans, zooms, rotates, or changes the eraser opacity.
        let local = BlurredRoundedRect {
            transform: Affine::scale(scale),
            rect: Rect::from_origin_size(Point::new(pad, pad), draw.rect.size()),
            composite: Composite::default(),
            ..draw
        };
        let i = self
            .shadows
            .iter()
            .position(|(key, _)| *key == local)
            .unwrap_or_else(|| {
                let mut shadow = Scene::new();
                shadow.blurred_rounded_rect(local);
                let pixels = rasterize(
                    &mut shadow,
                    (size.width * scale).ceil() as u32,
                    (size.height * scale).ceil() as u32,
                );
                let (width, height) = pixels.dimensions();
                let image = ImageBrush::new(ImageData {
                    data: Blob::new(Arc::new(pixels.into_raw())),
                    format: ImageFormat::Rgba8,
                    alpha_type: ImageAlphaType::Alpha,
                    width,
                    height,
                });
                // The toolbar and typical page use only a few distinct shadow sizes.
                if self.shadows.len() == 32 {
                    self.shadows.remove(0);
                }
                self.shadows.push((local, image));
                self.shadows.len() - 1
            });
        let brush = &self.shadows[i].1;
        let size = Size::new(f64::from(brush.image.width), f64::from(brush.image.height));
        self.sink.fill(
            FillRef::new(size.to_rect(), brush.as_ref())
                .transform(position)
                .composite(draw.composite),
        );
    }
}
