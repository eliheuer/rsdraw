// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A Vello Hybrid presenter for WebGPU and WebGL2 canvas surfaces.

use imaging_vello_hybrid::{VelloHybridRenderer, VelloHybridSceneSink};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use crate::WebApp;
use crate::shadows::ShadowCache;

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
    shadows: ShadowCache,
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
            shadows: ShadowCache::default(),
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
        self.shadows.replay_hybrid(&scene, &mut sink);
        sink.finish()?;
        let view = frame.texture.create_view(&Default::default());
        self.hybrid
            .render_to_texture_view(&self.native, &view, width, height)?;
        frame.present();
        Ok(())
    }
}
