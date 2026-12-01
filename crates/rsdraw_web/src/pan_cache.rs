// Copyright 2026 the rsdraw Authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Retain the rasterized document plane while the camera translates. UI and
//! selection are rendered separately, so they stay in screen space.

use rsdraw_core::{
    Editor,
    camera::Camera,
    imaging::record::{Command, Draw, Geometry, Scene},
    peniko::Brush,
    shape::Shape,
    style::Theme,
};
use std::sync::{Arc, Weak};

pub(crate) const BORDER: u32 = 64;
const MAX_TEXTURE_PIXELS: u64 = 12 * 1024 * 1024; // Both RGBA8 targets together.

pub(crate) fn worthwhile(editor: &Editor, w: u32, h: u32, limit: u32) -> bool {
    editor.visible_ink_points() >= 8192
        && editor.current_page().shapes.len() <= 65_536
        && w + 2 * BORDER <= limit
        && h + 2 * BORDER <= limit
        && u64::from(w + 2 * BORDER) * u64::from(h + 2 * BORDER) + u64::from(w) * u64::from(h)
            <= MAX_TEXTURE_PIXELS
}

pub(crate) struct PanCache {
    pub(crate) page: wgpu::TextureView,
    pub(crate) overlays: wgpu::TextureView,
    pub(crate) geometry: Option<Scene>,
    pipeline: wgpu::RenderPipeline,
    bindings: wgpu::BindGroup,
    offset: wgpu::Buffer,
    camera: Camera,
    dpr: f64,
    theme: Theme,
    grid: bool,
    shapes: Vec<Weak<Shape>>,
}

impl PanCache {
    pub(crate) fn new(
        device: &wgpu::Device,
        w: u32,
        h: u32,
        format: wgpu::TextureFormat,
        editor: &Editor,
        dpr: f64,
    ) -> Self {
        let texture = |width, height| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("pan cache"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let page = texture(w + 2 * BORDER, h + 2 * BORDER);
        let overlays = texture(w, h);
        let offset = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pan offset"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("composite document and editor"),
            source: wgpu::ShaderSource::Wgsl(include_str!("pan.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("composite document and editor"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pan textures"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&page),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&overlays),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: offset.as_entire_binding(),
                },
            ],
        });
        Self {
            page,
            overlays,
            offset,
            pipeline,
            bindings,
            geometry: None,
            camera: editor.camera(),
            dpr,
            theme: editor.theme.clone(),
            grid: editor.show_grid,
            shapes: vec![],
        }
    }

    pub(crate) fn remember(&mut self, editor: &Editor, dpr: f64, page: Scene) {
        // Fractional device-pixel translations need fresh coverage. Retain
        // ordinary ink geometry for replay, bounded separately from GPU memory.
        self.geometry = retain_geometry(&page).then_some(page);
        self.camera = editor.camera();
        self.dpr = dpr;
        self.theme = editor.theme.clone();
        self.grid = editor.show_grid;
        self.shapes.clear();
        self.shapes
            .extend(editor.current_page().shapes.iter().map(Arc::downgrade));
    }

    pub(crate) fn valid(&self, editor: &Editor, dpr: f64) -> bool {
        let shapes = &editor.current_page().shapes;
        self.dpr == dpr
            && self.camera.zoom == editor.camera().zoom
            && self.grid == editor.show_grid
            && self.theme == editor.theme
            && self.shapes.len() == shapes.len()
            && self
                .shapes
                .iter()
                .zip(shapes)
                .all(|(weak, shape)| weak.as_ptr() == Arc::as_ptr(shape))
    }

    pub(crate) fn displacement(&self, camera: Camera) -> [f64; 2] {
        let delta = (camera.origin - self.camera.origin) * (camera.zoom * self.dpr);
        [delta.x, delta.y]
    }

    pub(crate) fn composite(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        out: &wgpu::TextureView,
        delta: [f64; 2],
    ) {
        let mut bytes = [0u8; 16];
        for (i, d) in delta.iter().enumerate() {
            bytes[4 * i..4 * i + 4]
                .copy_from_slice(&(BORDER as i32 + d.round() as i32).to_le_bytes());
        }
        queue.write_buffer(&self.offset, 0, &bytes);
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("composite pan"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: out,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bindings, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        // Vello blends into its target. Leave the reusable transparent plane
        // empty for the next overlay draw, in the same submission as the blit.
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("clear overlays"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.overlays,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        queue.submit([encoder.finish()]);
    }
}

fn retain_geometry(scene: &Scene) -> bool {
    if scene.commands().len() > 8192 {
        return false;
    }
    let mut elements = 0;
    for command in scene.commands() {
        let Command::Draw(id) = command else {
            return false;
        };
        match scene.draw_op(*id) {
            Draw::Fill {
                shape,
                brush: Brush::Solid(_),
                ..
            }
            | Draw::Stroke {
                shape,
                brush: Brush::Solid(_),
                ..
            } => {
                if let Geometry::Path(path) = shape {
                    elements += path.elements().len();
                }
            }
            _ => return false,
        }
        if elements > 200_000 {
            return false;
        }
    }
    true
}
