//! `wgpu` GPU rendering pipelines:
//! - [`WgpuVectorRenderer`] + [`WgpuVectorPresenter`]: true hardware WGSL SDF instanced vector renderer
//! - [`WgpuCanvasRenderer`] + [`WgpuPresenter`]: incremental RGBA8 texture upload presenter

pub mod vector;

use core::convert::Infallible;

use easy_ui_core::color::Color;
use easy_ui_core::geometry::{Point, Rect, Size};
use easy_ui_core::render::Renderer;

/// Fullscreen texture composite WGSL shader (single triangle covering the viewport with zero vertex buffer overhead).
pub const BLIT_WGSL: &str = r#"
struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var out: VsOut;
    let x = f32((idx << 1u) & 2u);
    let y = f32(idx & 2u);
    out.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y);
    return out;
}

@group(0) @binding(0) var ui_tex: texture_2d<f32>;
@group(0) @binding(1) var ui_sampler: sampler;

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(ui_tex, ui_sampler, in.uv);
}
"#;

/// RGBA8 render canvas for `wgpu` (implements `easy_ui_core::Renderer` and tracks per-frame dirty rects for partial GPU upload).
pub struct WgpuCanvasRenderer {
    rgba: Vec<u8>,
    size: Size,
    dirty_rect: Rect,
}

impl WgpuCanvasRenderer {
    /// Creates an RGBA8 GPU staging canvas with the specified pixel dimensions.
    #[must_use]
    pub fn new(width: u32, height: u32) -> Self {
        let len = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        Self {
            rgba: vec![0; len],
            size: Size::new(width, height),
            dirty_rect: Rect::new(0, 0, width, height),
        }
    }

    /// Resizes the canvas and marks the entire viewport dirty.
    pub fn resize(&mut self, width: u32, height: u32) {
        if self.size.width == width && self.size.height == height {
            return;
        }
        let len = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        self.rgba.resize(len, 0);
        self.size = Size::new(width, height);
        self.dirty_rect = Rect::new(0, 0, width, height);
    }

    /// Returns the raw RGBA8 byte slice (`width * height * 4`).
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.rgba
    }

    /// Returns the minimal dirty-rect bounding box modified in the current frame.
    #[must_use]
    pub const fn dirty_rect(&self) -> Rect {
        self.dirty_rect
    }

    /// Clears the current frame's dirty-rect record (typically called after uploading the GPU texture).
    pub fn clear_dirty(&mut self) {
        self.dirty_rect = Rect::ZERO;
    }
}

impl Renderer for WgpuCanvasRenderer {
    type Error = Infallible;

    fn viewport(&self) -> Size {
        self.size
    }

    fn draw_pixel(&mut self, pos: Point, color: Color) -> Result<(), Self::Error> {
        if pos.x < 0 || pos.y < 0 {
            return Ok(());
        }
        let x = pos.x as u32;
        let y = pos.y as u32;
        if x >= self.size.width || y >= self.size.height {
            return Ok(());
        }
        let base = ((y as usize)
            .saturating_mul(self.size.width as usize)
            .saturating_add(x as usize))
            .saturating_mul(4);
        let next = [color.r, color.g, color.b, 255];
        if let Some(dst) = self.rgba.get_mut(base..base.saturating_add(4))
            && dst != next
        {
            dst.copy_from_slice(&next);
            self.dirty_rect = self.dirty_rect.union(Rect::new(pos.x, pos.y, 1, 1));
        }
        Ok(())
    }

    fn blend_pixel(&mut self, pos: Point, color: Color, alpha: u8) -> Result<(), Self::Error> {
        if alpha == 0 || pos.x < 0 || pos.y < 0 {
            return Ok(());
        }
        if alpha == 255 {
            return self.draw_pixel(pos, color);
        }
        let x = pos.x as u32;
        let y = pos.y as u32;
        if x >= self.size.width || y >= self.size.height {
            return Ok(());
        }
        let base = ((y as usize)
            .saturating_mul(self.size.width as usize)
            .saturating_add(x as usize))
            .saturating_mul(4);
        if let Some(dst) = self.rgba.get_mut(base..base.saturating_add(4))
            && let (Some(&r), Some(&g), Some(&b)) = (dst.first(), dst.get(1), dst.get(2))
        {
            let mixed = Color::blend(Color::rgb(r, g, b), color, alpha);
            let next = [mixed.r, mixed.g, mixed.b, 255];
            if dst != next {
                dst.copy_from_slice(&next);
                self.dirty_rect = self.dirty_rect.union(Rect::new(pos.x, pos.y, 1, 1));
            }
        }
        Ok(())
    }

    fn fill_rect(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        let bounds = Rect::new(0, 0, self.size.width, self.size.height);
        let clipped = rect.intersect(bounds);
        if clipped.is_empty() {
            return Ok(());
        }
        let px = [color.r, color.g, color.b, 255];
        let stride = (self.size.width as usize).saturating_mul(4);
        let x0 = (clipped.left() as usize).saturating_mul(4);
        let x1 = (clipped.right() as usize).saturating_mul(4);
        for y in clipped.top()..clipped.bottom() {
            let row_start = (y as usize).saturating_mul(stride);
            let start = row_start.saturating_add(x0);
            let end = row_start.saturating_add(x1);
            if let Some(row) = self.rgba.get_mut(start..end) {
                row.as_chunks_mut::<4>().0.fill(px);
            }
        }
        self.dirty_rect = self.dirty_rect.union(clipped);
        Ok(())
    }
}

/// `wgpu` GPU presenter: incrementally uploads dirty rects from [`WgpuCanvasRenderer`] to a GPU texture and draws to the target view via a WGSL render pipeline.
pub struct WgpuPresenter {
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    pipeline: wgpu::RenderPipeline,
    size: Size,
}

impl WgpuPresenter {
    /// Creates the `wgpu` texture and fullscreen render pipeline.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> Self {
        let width = width.max(1);
        let height = height.max(1);

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("easy_ui_wgpu_surface_tex"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let tex_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("easy_ui_wgpu_sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("easy_ui_wgpu_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("easy_ui_wgpu_bg"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&tex_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("easy_ui_wgpu_blit_shader"),
            source: wgpu::ShaderSource::Wgsl(BLIT_WGSL.into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("easy_ui_wgpu_pl"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("easy_ui_wgpu_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        Self {
            texture,
            bind_group,
            pipeline,
            size: Size::new(width, height),
        }
    }

    /// Uploads only the dirty rows from the canvas to the GPU texture (returns whether an upload was performed).
    pub fn upload_dirty(&self, queue: &wgpu::Queue, canvas: &mut WgpuCanvasRenderer) -> bool {
        let dirty = canvas
            .dirty_rect()
            .intersect(Rect::new(0, 0, self.size.width, self.size.height));
        if dirty.is_empty() {
            return false;
        }
        let bytes_per_row = self.size.width.saturating_mul(4);
        let y0 = dirty.top().max(0) as u32;
        let rows = dirty.size.height;
        let start_byte = (y0 as usize).saturating_mul(bytes_per_row as usize);
        let end_byte = start_byte.saturating_add((rows as usize).saturating_mul(bytes_per_row as usize));

        if let Some(slice) = canvas.as_bytes().get(start_byte..end_byte) {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: 0, y: y0, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                slice,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(rows),
                },
                wgpu::Extent3d {
                    width: self.size.width,
                    height: rows,
                    depth_or_array_layers: 1,
                },
            );
        }
        canvas.clear_dirty();
        true
    }

    /// Draws the GPU texture onto the target render view (`SurfaceTexture` or offscreen texture).
    pub fn encode_pass(&self, encoder: &mut wgpu::CommandEncoder, target_view: &wgpu::TextureView) {
        let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("easy_ui_wgpu_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        rpass.set_pipeline(&self.pipeline);
        rpass.set_bind_group(0, &self.bind_group, &[]);
        rpass.draw(0..3, 0..1);
    }
}
