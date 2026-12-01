// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A Vello Hybrid presenter for WebGPU and WebGL2 canvas surfaces.

use imaging_vello_hybrid::{VelloHybridRenderer, VelloHybridSceneSink};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use crate::shadows::ShadowCache;
use crate::{
    WebApp,
    pan_cache::{self, BORDER, PanCache},
};
use rsdraw_core::{
    camera::Camera,
    imaging::{Painter, record::Scene},
    kurbo::{Affine, Size, Vec2},
};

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
    pan: Option<PanCache>,
    previous: Option<(Camera, f64)>,
    queue: wgpu::Queue,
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
        let hybrid = VelloHybridRenderer::new(device.clone(), queue.clone());
        surface.configure(&device, &config);
        Ok(Self {
            surface,
            config,
            device,
            hybrid,
            native: vello_hybrid::Scene::new(1, 1),
            shadows: ShadowCache::default(),
            pan: None,
            previous: None,
            queue,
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
            self.pan = None;
            self.previous = None;
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
            self.native = vello_hybrid::Scene::new(width as u16, height as u16);
        } else {
            self.native.reset();
        }
        let frame = self.surface.get_current_texture()?;
        let view = frame.texture.create_view(&Default::default());
        let editor = &app.app.editor;
        let camera = editor.camera();
        let moved = self
            .previous
            .replace((camera, dpr))
            .is_some_and(|(old, scale)| {
                old.zoom == camera.zoom && old.origin != camera.origin && scale == dpr
            });
        let stable = editor.editing.is_none() && editor.erasing.is_empty();
        let valid = stable
            && self
                .pan
                .as_ref()
                .is_some_and(|cache| cache.valid(editor, dpr));
        let mut offset = valid.then(|| self.pan.as_ref().unwrap().displacement(camera));
        let outside = offset.is_none_or(|d| d.iter().any(|x| x.abs() > f64::from(BORDER)));
        if outside {
            offset = None;
            if moved && stable && pan_cache::worthwhile(editor, width, height, self.max_dimension())
            {
                let cache = self.pan.get_or_insert_with(|| {
                    PanCache::new(&self.device, width, height, self.config.format, editor, dpr)
                });
                let mut padded = camera;
                padded.origin -= Vec2::new(1.0, 1.0) * (f64::from(BORDER) / (dpr * camera.zoom));
                let (w, h) = (width + 2 * BORDER, height + 2 * BORDER);
                let mut page = Scene::new();
                app.app.editor.paint_page(
                    &mut Painter::new(&mut page),
                    padded,
                    Size::new(f64::from(w) / dpr, f64::from(h) / dpr),
                );
                let mut native = vello_hybrid::Scene::new(w as u16, h as u16);
                let page = WebApp::scale_scene(page, dpr);
                render(
                    &mut self.hybrid,
                    &mut self.shadows,
                    &mut native,
                    None,
                    &page,
                    &cache.page,
                    w,
                    h,
                )?;
                cache.remember(&app.app.editor, dpr, page);
                offset = Some([0.0, 0.0]);
            } else if !valid {
                self.pan = None;
            }
        }
        if let Some((cache, delta)) = self
            .pan
            .as_ref()
            .zip(offset)
            .filter(|(cache, d)| integral(*d) || cache.geometry.is_some())
        {
            let mut overlay = Scene::new();
            let mut painter = Painter::new(&mut overlay);
            app.app.editor.paint_overlays(&mut painter);
            app.app.paint_chrome(&mut painter);
            let mut prefix = None;
            let target = if integral(delta) {
                &cache.overlays
            } else {
                let translate = Affine::translate((
                    -f64::from(BORDER) - delta[0],
                    -f64::from(BORDER) - delta[1],
                ));
                prefix = cache.geometry.as_ref().map(|scene| (scene, translate));
                &view
            };
            render(
                &mut self.hybrid,
                &mut self.shadows,
                &mut self.native,
                prefix,
                &WebApp::scale_scene(overlay, dpr),
                target,
                width,
                height,
            )?;
            if integral(delta) {
                cache.composite(&self.device, &self.queue, &view, delta);
            }
        } else {
            render(
                &mut self.hybrid,
                &mut self.shadows,
                &mut self.native,
                None,
                &app.scene(dpr),
                &view,
                width,
                height,
            )?;
        }
        frame.present();
        Ok(())
    }
}

fn integral(offset: [f64; 2]) -> bool {
    offset.iter().all(|v| (v - v.round()).abs() < 1e-6)
}

fn render(
    hybrid: &mut VelloHybridRenderer,
    shadows: &mut ShadowCache,
    native: &mut vello_hybrid::Scene,
    prefix: Option<(&Scene, Affine)>,
    scene: &Scene,
    view: &wgpu::TextureView,
    width: u32,
    height: u32,
) -> Result<(), JsError> {
    let mut sink = VelloHybridSceneSink::with_renderer(native, hybrid);
    if let Some((page, transform)) = prefix {
        shadows.replay_hybrid(page, &mut sink, transform);
    }
    shadows.replay_hybrid(scene, &mut sink, Affine::IDENTITY);
    sink.finish()?;
    hybrid.render_to_texture_view(native, view, width, height)?;
    Ok(())
}
