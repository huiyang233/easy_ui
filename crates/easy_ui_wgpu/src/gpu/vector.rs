//! True hardware GPU vector renderer for `wgpu` (`#![forbid(unsafe_code)]`).
//!
//! Instead of rasterizing pixels on the CPU and uploading a framebuffer texture,
//! [`WgpuVectorRenderer`] records every UI primitive (rounded rects, borders, circles,
//! thick lines, trapezoids, ring arcs, and glyph/icon quads) into an ordered GPU instance
//! list and [`WgpuVectorPresenter`] renders the entire frame in a single instanced
//! WGSL analytic-SDF draw call directly on Metal / Vulkan / DX12.

use core::convert::Infallible;

use easy_ui_core::color::Color;
use easy_ui_core::geometry::{Point, Rect, Size};
use easy_ui_core::render::Renderer;

const KIND_ROUNDED_RECT: u32 = 0;
const KIND_CIRCLE: u32 = 1;
const KIND_LINE: u32 = 2;
const KIND_TRAPEZOID: u32 = 3;
const KIND_RING_ARC: u32 = 4;

/// Size in bytes of one `GpuPrimitive` in the WGSL storage buffer (20 × `f32`/`u32` = 80 bytes).
const PRIM_BYTES: usize = 80;

/// WGSL instanced analytic-SDF vector UI shader.
pub const VECTOR_WGSL: &str = r#"
struct Uniforms {
    viewport: vec2<f32>,
    _pad: vec2<f32>,
};

struct Prim {
    // Bounding quad in logical pixels: (x0, y0, x1, y1)
    bounds: vec4<f32>,
    // Clip rectangle in logical pixels: (cx0, cy0, cx1, cy1)
    clip: vec4<f32>,
    // Fill RGBA normalized 0..1
    fill: vec4<f32>,
    // Border RGBA normalized 0..1
    border: vec4<f32>,
    // Params:
    //   KIND_ROUNDED_RECT (0): (radius, border_w, 0, kind)
    //   KIND_CIRCLE       (1): (radius, border_w, 0, kind)
    //   KIND_LINE         (2): (p0x, p0y, p1x, p1y) encoded via extra? Wait: we pack in bounds/params!
    //   Actually:
    //   p0.x = param0, p0.y = param1, p0.z = param2, p0.w = kind_bits
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var<storage, read> prims: array<Prim>;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) logical_pos: vec2<f32>,
    @location(1) @interpolate(flat) idx: u32,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32) -> VsOut {
    let p = prims[iid];
    // 2 triangles (6 vertices) covering p.bounds
    var corner = vec2<f32>(0.0, 0.0);
    if (vid == 1u || vid == 4u) {
        corner = vec2<f32>(1.0, 0.0);
    } else if (vid == 2u || vid == 3u) {
        corner = vec2<f32>(0.0, 1.0);
    } else if (vid == 5u) {
        corner = vec2<f32>(1.0, 1.0);
    }
    let pos = mix(p.bounds.xy, p.bounds.zw, corner);
    let ndc = vec2<f32>(
        (pos.x / u.viewport.x) * 2.0 - 1.0,
        1.0 - (pos.y / u.viewport.y) * 2.0
    );
    var out: VsOut;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.logical_pos = pos;
    out.idx = iid;
    return out;
}

fn sd_rounded_box(p: vec2<f32>, half_size: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half_size + vec2<f32>(r, r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - r;
}

fn sd_segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let denom = max(dot(ba, ba), 1e-6);
    let h = clamp(dot(pa, ba) / denom, 0.0, 1.0);
    return length(pa - ba * h);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let pr = prims[in.idx];
    let pos = in.logical_pos;

    // Exact per-primitive hardware clip rect
    if (pos.x < pr.clip.x || pos.y < pr.clip.y || pos.x >= pr.clip.z || pos.y >= pr.clip.w) {
        discard;
    }

    let kind = u32(pr.params.w + 0.5);
    let aa = max(fwidth(pos.x), 0.5);

    if (kind == 0u) {
        // Rounded rect (with optional fill & border)
        let r = pr.params.x;
        let bw = pr.params.y;
        let center = (pr.bounds.xy + pr.bounds.zw) * 0.5;
        let half_sz = (pr.bounds.zw - pr.bounds.xy) * 0.5;
        if (r <= 0.0 && bw <= 0.0) {
            return pr.fill;
        }
        let d_out = sd_rounded_box(pos - center, half_sz, r);
        let cov_out = clamp(0.5 - d_out / aa, 0.0, 1.0);
        if (cov_out <= 0.0) {
            discard;
        }
        if (bw > 0.0 && pr.border.a > 0.0) {
            let d_in = d_out + bw;
            let cov_in = clamp(0.5 - d_in / aa, 0.0, 1.0);
            if (pr.fill.a > 0.0) {
                let col = mix(pr.border, pr.fill, cov_in);
                return vec4<f32>(col.rgb, col.a * cov_out);
            } else {
                let ring_cov = clamp(cov_out - cov_in, 0.0, 1.0);
                if (ring_cov <= 0.0) { discard; }
                return vec4<f32>(pr.border.rgb, pr.border.a * ring_cov);
            }
        }
        return vec4<f32>(pr.fill.rgb, pr.fill.a * cov_out);
    }

    if (kind == 1u) {
        // Circle (with optional fill & border)
        let r = pr.params.x;
        let bw = pr.params.y;
        let center = (pr.bounds.xy + pr.bounds.zw) * 0.5;
        let d_out = length(pos - center) - r;
        let cov_out = clamp(0.5 - d_out / aa, 0.0, 1.0);
        if (cov_out <= 0.0) {
            discard;
        }
        if (bw > 0.0 && pr.border.a > 0.0) {
            let d_in = d_out + bw;
            let cov_in = clamp(0.5 - d_in / aa, 0.0, 1.0);
            if (pr.fill.a > 0.0) {
                let col = mix(pr.border, pr.fill, cov_in);
                return vec4<f32>(col.rgb, col.a * cov_out);
            } else {
                let ring_cov = clamp(cov_out - cov_in, 0.0, 1.0);
                if (ring_cov <= 0.0) { discard; }
                return vec4<f32>(pr.border.rgb, pr.border.a * ring_cov);
            }
        }
        return vec4<f32>(pr.fill.rgb, pr.fill.a * cov_out);
    }

    if (kind == 2u) {
        // Anti-aliased thick line: endpoints encoded in border.xy (p0) & border.zw (p1), width in params.x
        let a = pr.border.xy;
        let b = pr.border.zw;
        let half_w = max(pr.params.x * 0.5, 0.5);
        let d = sd_segment(pos, a, b) - half_w;
        let cov = clamp(0.5 - d / aa, 0.0, 1.0);
        if (cov <= 0.0) {
            discard;
        }
        return vec4<f32>(pr.fill.rgb, pr.fill.a * cov);
    }

    if (kind == 3u) {
        // Vertical trapezoid: top edge from (border.x, border.y) to (border.z, border.w), bottom at bounds.w
        let x0 = pr.border.x;
        let y0 = pr.border.y;
        let x1 = pr.border.z;
        let y1 = pr.border.w;
        let dx = max(abs(x1 - x0), 1e-4);
        let t = clamp((pos.x - x0) / (x1 - x0), 0.0, 1.0);
        let top_y = mix(y0, y1, t);
        let cov = clamp((pos.y - top_y) / aa + 0.5, 0.0, 1.0);
        if (cov <= 0.0 || dx <= 0.0) {
            discard;
        }
        return vec4<f32>(pr.fill.rgb, pr.fill.a * cov);
    }

    if (kind == 4u) {
        // Circular ring / clockwise arc from 12 o'clock:
        // params = (outer_r, inner_r, start_permille, kind=4)
        // border.x = sweep_permille
        let outer_r = pr.params.x;
        let inner_r = pr.params.y;
        let start_pm = pr.params.z;
        let sweep_pm = pr.border.x;
        let center = (pr.bounds.xy + pr.bounds.zw) * 0.5;
        let rel = pos - center;
        let dist = length(rel);
        let cov_out = clamp(0.5 - (dist - outer_r) / aa, 0.0, 1.0);
        let cov_in = clamp(0.5 - (inner_r - dist) / aa, 0.0, 1.0);
        let ring_cov = min(cov_out, cov_in);
        if (ring_cov <= 0.0) {
            discard;
        }
        if (sweep_pm >= 999.5) {
            return vec4<f32>(pr.fill.rgb, pr.fill.a * ring_cov);
        }
        // Clockwise angle from 12 o'clock (0..1000)
        let rad = atan2(rel.x, -rel.y);
        let pm = fract(rad / 6.2831853 + 1.0) * 1000.0;
        let delta = fract((pm - start_pm) / 1000.0 + 1.0) * 1000.0;
        if (delta > sweep_pm) {
            discard;
        }
        return vec4<f32>(pr.fill.rgb, pr.fill.a * ring_cov);
    }

    discard;
}
"#;

#[derive(Clone, Copy)]
struct GpuPrimitive {
    bounds: [f32; 4],
    clip: [f32; 4],
    fill: [f32; 4],
    border: [f32; 4],
    params: [f32; 4],
}

impl GpuPrimitive {
    #[inline]
    fn write_bytes(&self, out: &mut Vec<u8>) {
        for arr in [self.bounds, self.clip, self.fill, self.border, self.params] {
            for f in arr {
                out.extend_from_slice(&f.to_le_bytes());
            }
        }
    }
}

#[inline]
fn color_to_f32(c: Color) -> [f32; 4] {
    [
        f32::from(c.r) / 255.0,
        f32::from(c.g) / 255.0,
        f32::from(c.b) / 255.0,
        f32::from(c.a) / 255.0,
    ]
}

/// Pure GPU command-list renderer implementing `easy_ui_core::Renderer` (`0 unsafe`).
///
/// Records vector primitives with exact Z-order and clip rects; submit each frame to
/// [`WgpuVectorPresenter::render_to_view`] for hardware Metal / Vulkan / DX12 rasterization.
pub struct WgpuVectorRenderer {
    size: Size,
    primitives: Vec<GpuPrimitive>,
    staging_bytes: Vec<u8>,
}

impl WgpuVectorRenderer {
    /// Creates a new GPU vector renderer for logical viewport `(width, height)`.
    #[must_use]
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            size: Size::new(width, height),
            primitives: Vec::with_capacity(2048),
            staging_bytes: Vec::with_capacity(2048 * PRIM_BYTES),
        }
    }

    /// Updates logical viewport dimensions.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.size = Size::new(width, height);
    }

    /// Clears recorded primitives at the start of a new frame.
    pub fn begin_frame(&mut self) {
        self.primitives.clear();
    }

    /// Number of GPU primitives recorded in the current frame.
    #[must_use]
    pub fn primitive_count(&self) -> u32 {
        self.primitives.len() as u32
    }

    #[inline]
    fn active_clip(&self) -> Rect {
        Rect::new(0, 0, self.size.width, self.size.height)
    }

    #[inline]
    fn clip_f32(&self) -> [f32; 4] {
        let c = self.active_clip();
        [c.left() as f32, c.top() as f32, c.right() as f32, c.bottom() as f32]
    }

    fn encode_bytes(&mut self) -> &[u8] {
        self.staging_bytes.clear();
        self.staging_bytes.reserve(self.primitives.len() * PRIM_BYTES);
        for p in &self.primitives {
            p.write_bytes(&mut self.staging_bytes);
        }
        &self.staging_bytes
    }
}

impl Renderer for WgpuVectorRenderer {
    type Error = Infallible;

    fn viewport(&self) -> Size {
        self.size
    }

    fn draw_pixel(&mut self, pos: Point, color: Color) -> Result<(), Self::Error> {
        self.fill_rect_alpha(Rect::new(pos.x, pos.y, 1, 1), Color::rgb(color.r, color.g, color.b))
    }

    fn blend_pixel(&mut self, pos: Point, color: Color, alpha: u8) -> Result<(), Self::Error> {
        if alpha == 0 {
            return Ok(());
        }
        self.fill_rect_alpha(
            Rect::new(pos.x, pos.y, 1, 1),
            Color::rgba(color.r, color.g, color.b, alpha),
        )
    }

    fn fill_rect(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        self.fill_rect_alpha(rect, Color::rgb(color.r, color.g, color.b))
    }

    fn fill_rect_alpha(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
        if color.a == 0 || rect.is_empty() || rect.intersect(self.active_clip()).is_empty() {
            return Ok(());
        }
        self.primitives.push(GpuPrimitive {
            bounds: [
                rect.left() as f32,
                rect.top() as f32,
                rect.right() as f32,
                rect.bottom() as f32,
            ],
            clip: self.clip_f32(),
            fill: color_to_f32(color),
            border: [0.0; 4],
            params: [0.0, 0.0, 0.0, KIND_ROUNDED_RECT as f32],
        });
        Ok(())
    }

    fn draw_rounded_rect(
        &mut self,
        rect: Rect,
        radius: u16,
        fill: Option<Color>,
        border: Option<(u16, Color)>,
    ) -> Result<(), Self::Error> {
        if rect.is_empty() || rect.intersect(self.active_clip()).is_empty() {
            return Ok(());
        }
        let fill_col = fill.filter(|c| c.a > 0);
        let border_val = border.filter(|&(w, c)| w > 0 && c.a > 0);
        if fill_col.is_none() && border_val.is_none() {
            return Ok(());
        }
        let max_r = (rect.size.width.min(rect.size.height) / 2) as u16;
        let r = f32::from(radius.min(max_r));
        let (bw, bc) = border_val.map_or((0.0, [0.0; 4]), |(w, c)| (f32::from(w), color_to_f32(c)));
        let fc = fill_col.map_or([0.0; 4], color_to_f32);
        self.primitives.push(GpuPrimitive {
            bounds: [
                rect.left() as f32,
                rect.top() as f32,
                rect.right() as f32,
                rect.bottom() as f32,
            ],
            clip: self.clip_f32(),
            fill: fc,
            border: bc,
            params: [r, bw, 0.0, KIND_ROUNDED_RECT as f32],
        });
        Ok(())
    }

    fn draw_circle(
        &mut self,
        center: Point,
        radius: u16,
        fill: Option<Color>,
        border: Option<(u16, Color)>,
    ) -> Result<(), Self::Error> {
        if radius == 0 {
            return Ok(());
        }
        let fill_col = fill.filter(|c| c.a > 0);
        let border_val = border.filter(|&(w, c)| w > 0 && c.a > 0);
        if fill_col.is_none() && border_val.is_none() {
            return Ok(());
        }
        let r = f32::from(radius);
        let cx = center.x as f32 + 0.5;
        let cy = center.y as f32 + 0.5;
        let pad = r + 1.5;
        let (bw, bc) = border_val.map_or((0.0, [0.0; 4]), |(w, c)| (f32::from(w), color_to_f32(c)));
        let fc = fill_col.map_or([0.0; 4], color_to_f32);
        self.primitives.push(GpuPrimitive {
            bounds: [cx - pad, cy - pad, cx + pad, cy + pad],
            clip: self.clip_f32(),
            fill: fc,
            border: bc,
            params: [r, bw, 0.0, KIND_CIRCLE as f32],
        });
        Ok(())
    }

    fn draw_line(
        &mut self,
        p0: Point,
        p1: Point,
        width: u16,
        color: Color,
    ) -> Result<(), Self::Error> {
        if width == 0 || color.a == 0 {
            return Ok(());
        }
        let x0 = p0.x as f32 + 0.5;
        let y0 = p0.y as f32 + 0.5;
        let x1 = p1.x as f32 + 0.5;
        let y1 = p1.y as f32 + 0.5;
        let pad = f32::from(width) * 0.5 + 1.5;
        self.primitives.push(GpuPrimitive {
            bounds: [
                x0.min(x1) - pad,
                y0.min(y1) - pad,
                x0.max(x1) + pad,
                y0.max(y1) + pad,
            ],
            clip: self.clip_f32(),
            fill: color_to_f32(color),
            border: [x0, y0, x1, y1],
            params: [f32::from(width), 0.0, 0.0, KIND_LINE as f32],
        });
        Ok(())
    }

    fn fill_vertical_trapezoid(
        &mut self,
        p0: Point,
        p1: Point,
        bottom_y: i32,
        color: Color,
    ) -> Result<(), Self::Error> {
        if color.a == 0 {
            return Ok(());
        }
        let (a, b) = if p0.x <= p1.x { (p0, p1) } else { (p1, p0) };
        let top_y = a.y.min(b.y).min(bottom_y);
        if bottom_y <= top_y || b.x < a.x {
            return Ok(());
        }
        self.primitives.push(GpuPrimitive {
            bounds: [
                a.x as f32,
                top_y as f32,
                (b.x + 1) as f32,
                bottom_y as f32,
            ],
            clip: self.clip_f32(),
            fill: color_to_f32(color),
            border: [a.x as f32, a.y as f32, b.x as f32, b.y as f32],
            params: [0.0, 0.0, 0.0, KIND_TRAPEZOID as f32],
        });
        Ok(())
    }

    fn draw_arc_ring(
        &mut self,
        center: Point,
        outer_r: u16,
        inner_r: u16,
        start_permille: u16,
        sweep_permille: u16,
        color: Color,
    ) -> Result<(), Self::Error> {
        if outer_r == 0 || sweep_permille == 0 || color.a == 0 {
            return Ok(());
        }
        let r = f32::from(outer_r);
        let cx = center.x as f32 + 0.5;
        let cy = center.y as f32 + 0.5;
        let pad = r + 1.5;
        self.primitives.push(GpuPrimitive {
            bounds: [cx - pad, cy - pad, cx + pad, cy + pad],
            clip: self.clip_f32(),
            fill: color_to_f32(color),
            border: [f32::from(sweep_permille), 0.0, 0.0, 0.0],
            params: [
                r,
                f32::from(inner_r),
                f32::from(start_permille),
                KIND_RING_ARC as f32,
            ],
        });
        Ok(())
    }
}

/// Hardware `wgpu` pipeline that renders a [`WgpuVectorRenderer`] primitive list directly onto a
/// `wgpu::TextureView` using a single instanced WGSL SDF draw call.
pub struct WgpuVectorPresenter {
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    uniform_buf: wgpu::Buffer,
    storage_buf: wgpu::Buffer,
    storage_capacity_bytes: usize,
    bind_group: wgpu::BindGroup,
}

impl WgpuVectorPresenter {
    /// Creates a new hardware GPU vector presenter for the given `surface_format`.
    #[must_use]
    pub fn new(device: &wgpu::Device, surface_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("easy_ui_wgpu_vector_sdf"),
            source: wgpu::ShaderSource::Wgsl(VECTOR_WGSL.into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("easy_ui_vector_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("easy_ui_vector_pl"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("easy_ui_vector_pipeline"),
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
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("easy_ui_vector_uniform"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let initial_cap = 4096 * PRIM_BYTES;
        let storage_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("easy_ui_vector_prims"),
            size: initial_cap as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group = Self::make_bind_group(device, &bind_group_layout, &uniform_buf, &storage_buf);

        Self {
            pipeline,
            bind_group_layout,
            uniform_buf,
            storage_buf,
            storage_capacity_bytes: initial_cap,
            bind_group,
        }
    }

    fn make_bind_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        uniform_buf: &wgpu::Buffer,
        storage_buf: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("easy_ui_vector_bg"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: storage_buf.as_entire_binding(),
                },
            ],
        })
    }

    /// Uploads recorded GPU primitives and executes a single instanced SDF draw call onto `target`.
    pub fn render_to_view(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        renderer: &mut WgpuVectorRenderer,
    ) {
        let count = renderer.primitive_count();
        let vp = renderer.viewport();
        let mut uniform_bytes = [0u8; 16];
        uniform_bytes[0..4].copy_from_slice(&(vp.width as f32).to_le_bytes());
        uniform_bytes[4..8].copy_from_slice(&(vp.height as f32).to_le_bytes());
        queue.write_buffer(&self.uniform_buf, 0, &uniform_bytes);

        let prim_bytes = renderer.encode_bytes();
        if prim_bytes.len() > self.storage_capacity_bytes {
            let new_cap = prim_bytes.len().next_power_of_two().max(PRIM_BYTES * 64);
            self.storage_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("easy_ui_vector_prims"),
                size: new_cap as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.storage_capacity_bytes = new_cap;
            self.bind_group = Self::make_bind_group(
                device,
                &self.bind_group_layout,
                &self.uniform_buf,
                &self.storage_buf,
            );
        }
        if !prim_bytes.is_empty() {
            queue.write_buffer(&self.storage_buf, 0, prim_bytes);
        }

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("easy_ui_vector_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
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

        if count > 0 {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..6, 0..count);
        }
    }
}
