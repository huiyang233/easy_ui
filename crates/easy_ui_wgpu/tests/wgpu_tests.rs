//! `easy_ui_wgpu` integration tests: verify RGBA8 dirty-rect rendering plus real headless `wgpu` shader pipeline and offscreen rendering.

#![forbid(unsafe_code)]

use easy_ui_core::prelude::*;
use easy_ui_wgpu::{WgpuCanvasRenderer, WgpuPresenter};

#[test]
fn test_wgpu_canvas_renderer_dirty_tracking_and_headless_gpu_pipeline() {
    let state = ();
    let root = Column::new().padding(Edges::all(8)).gap(6.px()).children((
        Label::new("Easy UI on wgpu GPU").ellipsis(),
        Button::<(), ()>::new("GPU"),
        ProgressBar::new(|_: &()| 60, 100).show_percent(true),
    ));

    let mut app = App::new(root, Theme::dark());
    let mut canvas = WgpuCanvasRenderer::new(160, 120);
    assert!(app.render(&state, &mut canvas).is_ok());
    assert!(!canvas.dirty_rect().is_empty());
    assert!(canvas.as_bytes().iter().any(|&b| b != 0));

    // Attempt to request a real GPU adapter to verify the headless offscreen render pipeline (including WGSL compilation and incremental texture upload)
    let instance = wgpu::Instance::default();
    let adapter_opt = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: None,
        force_fallback_adapter: false,
    }));

    if let Some(adapter) = adapter_opt
        && let Ok((device, queue)) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))
    {
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let presenter = WgpuPresenter::new(&device, format, 160, 120);
        assert!(presenter.upload_dirty(&queue, &mut canvas));
        assert!(canvas.dirty_rect().is_empty());

        let out_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("headless_out"),
            size: wgpu::Extent3d {
                width: 160,
                height: 120,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = out_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        presenter.encode_pass(&mut encoder, &view);
        queue.submit(Some(encoder.finish()));
        device.poll(wgpu::Maintain::Wait);
    }
}
