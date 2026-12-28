//! True Hardware GPU (`wgpu` Metal / Vulkan / DX12) Desktop Simulator for `ra6m3-deskhub`.
//!
//! Renders the EXACT same `src/ui/`, `src/state.rs`, and `src/storage.rs` directly on your
//! desktop GPU via `easy_ui::prelude::{WgpuVectorRenderer, WgpuVectorPresenter}` (single
//! instanced WGSL analytic-SDF draw call, zero CPU pixel rasterization, Retina-crisp edges,
//! hardware VSync!).
//!
//! Run on Mac:
//!   `cargo run --bin deskhub_desktop --target aarch64-apple-darwin`
//!
//! Controls:
//! - Mouse left-button click & drag: 1:1 GT911 capacitive touchscreen emulation
//! - `E` key: simulate unplugging / plugging the Ethernet cable

use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use easy_ui::prelude::*;
use ra6m3_deskhub::i18n::{Locale, TextKey};
use ra6m3_deskhub::state::{DeskHubState, NotifyKind, Page, WifiApInfo};
use ra6m3_deskhub::storage::{parse_ipv4, DeskHubConfig, IpMode, NetMode, RECORD_SIZE};
use ra6m3_deskhub::ui::font::DeskHubFont;
use ra6m3_deskhub::ui::{build_root, Msg};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

const LCD_W: u32 = 480;
const LCD_H: u32 = 272;
const SCALE: u32 = 1;
const CONFIG_FILE: &str = ".deskhub_desktop_flash.bin";

fn load_desktop_config() -> DeskHubConfig {
    if let Ok(bytes) = fs::read(CONFIG_FILE) {
        if bytes.len() == RECORD_SIZE {
            let mut arr = [0u8; RECORD_SIZE];
            arr.copy_from_slice(&bytes);
            if let Some(cfg) = DeskHubConfig::decode(&arr) {
                return cfg;
            }
        }
    }
    DeskHubConfig::default_config()
}

fn save_desktop_config(cfg: &DeskHubConfig) {
    let _ = fs::write(CONFIG_FILE, cfg.encode());
}

fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_766_836_800)
}

fn seed_mock_wifi_aps(s: &mut DeskHubState) {
    let mock: [(&str, i8); 5] = [
        ("openwrt2", -54),
        ("CMCC-D9Ns", -66),
        ("Office-2.4G", -71),
        ("HomeLab_IoT", -79),
        ("Guest-WiFi", -86),
    ];
    s.wifi_ap_count = 0;
    for (ssid, rssi) in mock {
        let mut ap = WifiApInfo::empty();
        let b = ssid.as_bytes();
        let n = b.len().min(32);
        ap.ssid[..n].copy_from_slice(&b[..n]);
        ap.ssid_len = n as u8;
        ap.rssi = rssi;
        s.wifi_aps[s.wifi_ap_count] = ap;
        s.wifi_ap_count += 1;
    }
    s.wifi_scanning = false;
}

struct GpuState {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    presenter: WgpuVectorPresenter,
    renderer: WgpuVectorRenderer,
}

impl GpuState {
    fn new(window: Arc<Window>) -> Self {
        let instance = wgpu::Instance::default();
        let surface = instance
            .create_surface(window.clone())
            .expect("create wgpu surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .expect("find hardware GPU adapter");

        let info = adapter.get_info();
        println!(
            "[WGPU] Hardware GPU active: {} ({:?})",
            info.name, info.backend
        );

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("deskhub_wgpu_device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))
        .expect("request wgpu device");

        let caps = surface.get_capabilities(&adapter);
        // Prefer linear UNORM format so sRGB Color::rgb() values match the HMI-Board LCD 1:1
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);

        let sz = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: sz.width.max(1),
            height: sz.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let presenter = WgpuVectorPresenter::new(&device, format);
        let renderer = WgpuVectorRenderer::new(LCD_W, LCD_H);

        Self {
            window,
            surface,
            device,
            queue,
            config,
            presenter,
            renderer,
        }
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
        }
    }
}

struct DesktopSim<Root> {
    gpu: Option<GpuState>,
    app: App<Root, DeskHubFont>,
    state: DeskHubState,
    mapper: DefaultInputMapper,
    cursor_pos: Point,
    mouse_down: bool,
    last_frame: Instant,
    boot_time: Instant,
}

impl<Root: Widget<DeskHubState, Msg>> DesktopSim<Root> {
    fn new(root: Root) -> Self {
        let cfg = load_desktop_config();
        let init_dark = cfg.dark_mode;
        let mut state = DeskHubState::new();
        state.apply_loaded_config(cfg);
        state.unix_secs = current_unix_secs();
        state.ntp_synced = true;
        state.wifi_hw_ready = true;
        state.eth_link_up = true;
        state.eth_link_100m = true;
        if state.is_eth_enabled() {
            state.has_ip = true;
            state.ip = if state.is_static_ip() {
                state.cfg.static_ip
            } else {
                [192, 168, 6, 246]
            };
        } else if state.is_wifi_enabled() {
            seed_mock_wifi_aps(&mut state);
        }

        let mut app = App::with_fonts(
            root,
            if init_dark { Theme::dark() } else { Theme::light() },
            DeskHubFont::load(),
        );
        app.set_focus_ring(FocusRingStyle::None);
        app.set_perf_overlay(PerfOverlayConfig::only_fps().corner(OverlayCorner::BottomRight));

        Self {
            gpu: None,
            app,
            state,
            mapper: DefaultInputMapper,
            cursor_pos: Point::new(0, 0),
            mouse_down: false,
            last_frame: Instant::now(),
            boot_time: Instant::now(),
        }
    }

    fn handle_msg(&mut self, msg: Msg) {
        let s = &mut self.state;
        match msg {
            Msg::Go(page) => {
                s.wifi_modal_open = false;
                s.page = page;
            }
            Msg::Back => {
                if s.wifi_modal_open {
                    s.wifi_modal_open = false;
                } else if let Some(parent) = s.page.parent() {
                    s.page = parent;
                }
            }
            Msg::ActivateLauncher(idx) => {
                s.wifi_modal_open = false;
                s.page = match idx {
                    0 => Page::SettingsList,
                    1 => Page::About,
                    _ => Page::Home,
                };
            }
            Msg::OpenSetting(idx) => {
                s.wifi_modal_open = false;
                s.page = match idx {
                    0 => Page::SettingsEthernet,
                    1 => Page::SettingsWifi,
                    2 => Page::SettingsBrightness,
                    3 => Page::SettingsTheme,
                    4 => Page::SettingsLanguage,
                    _ => Page::SettingsNtp,
                };
            }
            Msg::SetEthEnabled(on) => {
                s.cfg.net_mode = if on { NetMode::Ethernet } else { NetMode::Off };
                s.wifi_connected = false;
                s.has_ip = on && s.eth_link_up;
                s.ip = if s.has_ip {
                    if s.is_static_ip() { s.cfg.static_ip } else { [192, 168, 6, 246] }
                } else {
                    [0; 4]
                };
                s.config_dirty = true;
                s.push_toast(
                    NotifyKind::Info,
                    if on { "Ethernet Enabled" } else { "Ethernet Disabled" },
                );
            }
            Msg::SetEthIpMode(idx) => {
                s.cfg.eth_ip_mode = if idx == 1 { IpMode::Static } else { IpMode::Dhcp };
                s.config_dirty = true;
                s.push_toast(
                    NotifyKind::Info,
                    if idx == 1 { "Mode: Static IP" } else { "Mode: DHCP" },
                );
            }
            Msg::ApplyStaticIp => {
                match (
                    parse_ipv4(s.static_ip_buf.as_str()),
                    parse_ipv4(s.static_gw_buf.as_str()),
                ) {
                    (Some(ip), Some(gw)) => {
                        s.cfg.static_ip = ip;
                        s.cfg.static_gw = gw;
                        s.cfg.eth_ip_mode = IpMode::Static;
                        if s.is_eth_enabled() && s.eth_link_up {
                            s.ip = ip;
                            s.has_ip = true;
                        }
                        s.config_dirty = true;
                        s.push_toast(NotifyKind::Success, "Static IP Saved");
                    }
                    _ => s.push_toast(NotifyKind::Error, "Invalid IPv4 Format"),
                }
            }
            Msg::SetWifiEnabled(on) => {
                s.cfg.net_mode = if on { NetMode::Wifi } else { NetMode::Off };
                s.wifi_modal_open = false;
                if on {
                    seed_mock_wifi_aps(s);
                    s.push_toast(NotifyKind::Info, "WiFi Enabled (Eth Off)");
                } else {
                    s.wifi_connected = false;
                    s.has_ip = false;
                    s.wifi_ap_count = 0;
                    s.push_toast(NotifyKind::Info, "WiFi Disabled");
                }
                s.config_dirty = true;
            }
            Msg::RefreshWifi => {
                if !s.is_wifi_enabled() {
                    s.push_toast(NotifyKind::Warning, "Enable WiFi First");
                } else {
                    seed_mock_wifi_aps(s);
                    s.push_toast(NotifyKind::Success, "WiFi Scan Done (5 APs)");
                }
            }
            Msg::SelectWifiAp(idx) => {
                if idx < s.wifi_ap_count {
                    let ap = s.wifi_aps[idx].clone();
                    let tapped = ap.ssid_str();
                    if tapped == s.cfg.wifi_ssid_str() && s.cfg.wifi_pass_len > 0 {
                        s.wifi_connected = true;
                        s.wifi_rssi = ap.rssi;
                        s.has_ip = true;
                        s.ip = [192, 168, 6, 188];
                        s.push_toast(NotifyKind::Success, "Reconnected Saved WiFi!");
                    } else {
                        s.set_pending_wifi_ssid(tapped);
                        s.wifi_pass_buf.clear();
                        s.wifi_modal_open = true;
                    }
                }
            }
            Msg::CancelWifiModal => {
                s.wifi_modal_open = false;
            }
            Msg::ConfirmWifiJoin => {
                let ssid_len = s.pending_wifi_ssid_len;
                let ssid_arr = s.pending_wifi_ssid;
                let ssid = core::str::from_utf8(&ssid_arr[..(ssid_len as usize).min(32)]).unwrap_or("");
                let pass_buf = s.wifi_pass_buf;
                s.wifi_modal_open = false;
                if pass_buf.as_str().len() < 8 {
                    s.wifi_connected = false;
                    s.push_toast(NotifyKind::Error, "Wrong Password / Auth Failed");
                } else {
                    s.cfg.set_wifi_credentials(ssid, pass_buf.as_str());
                    s.wifi_connected = true;
                    s.wifi_rssi = -54;
                    s.has_ip = true;
                    s.ip = [192, 168, 6, 188];
                    s.config_dirty = true;
                    s.push_toast(NotifyKind::Success, "WiFi Online: 192.168.6.188");
                }
            }
            Msg::SetBacklight(val) => {
                s.cfg.backlight_pct = val.clamp(15, 100) as u8;
                s.config_dirty = true;
            }
            Msg::SetTheme(dark) => {
                s.cfg.dark_mode = dark;
                s.theme_dirty = true;
                s.config_dirty = true;
                s.push_toast(
                    NotifyKind::Success,
                    if dark { "Theme: Dark (Saved)" } else { "Theme: Light (Saved)" },
                );
            }
            Msg::SetLocale(idx) => {
                let loc = Locale::from_u8(idx as u8);
                s.cfg.locale = loc as u8;
                s.config_dirty = true;
                s.push_toast(NotifyKind::Success, TextKey::LangSavedToast.translate(loc));
            }
            Msg::TriggerNtpSync => {
                if s.has_ip {
                    s.unix_secs = current_unix_secs();
                    s.ntp_synced = true;
                    s.push_toast(NotifyKind::Success, "NTP Time Synced!");
                } else {
                    s.push_toast(NotifyKind::Warning, "Network Offline");
                }
            }
        }
    }

    fn toggle_mock_cable(&mut self) {
        let s = &mut self.state;
        s.eth_link_up = !s.eth_link_up;
        if s.is_eth_enabled() {
            if s.eth_link_up {
                s.has_ip = true;
                s.ip = if s.is_static_ip() { s.cfg.static_ip } else { [192, 168, 6, 246] };
                s.push_toast(NotifyKind::Success, "Online: 192.168.6.246");
            } else {
                s.has_ip = false;
                s.ip = [0; 4];
                s.push_toast(NotifyKind::Error, "Ethernet Unplugged");
            }
        }
    }

    fn render_frame(&mut self) {
        let now = Instant::now();
        let dt_ms = now.duration_since(self.last_frame).as_millis().min(200) as u32;
        self.last_frame = now;

        self.state.unix_secs = current_unix_secs();
        self.state.uptime_secs = now.duration_since(self.boot_time).as_secs() as u32;
        self.state.drain_pending_toast();
        if dt_ms > 0 {
            self.state.toasts.tick(dt_ms);
            self.app.tick(dt_ms);
        }

        if self.state.theme_dirty {
            self.state.theme_dirty = false;
            self.app.set_theme(if self.state.cfg.dark_mode {
                Theme::dark()
            } else {
                Theme::light()
            });
        }
        if self.state.config_dirty {
            self.state.config_dirty = false;
            save_desktop_config(&self.state.cfg);
        }

        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };

        // 1. Record pure GPU vector primitives (zero CPU pixel rasterization!)
        gpu.renderer.begin_frame();
        let Ok(()) = self.app.render(&self.state, &mut gpu.renderer);

        // 2. Submit single instanced WGSL SDF draw call to hardware GPU (Metal/Vulkan/DX12)
        let frame = match gpu.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                gpu.surface.configure(&gpu.device, &gpu.config);
                return;
            }
            Err(_) => return,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("deskhub_gpu_encoder"),
            });
        gpu.presenter.render_to_view(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &view,
            &mut gpu.renderer,
        );
        gpu.queue.submit(core::iter::once(encoder.finish()));
        frame.present();
    }
}

impl<Root: Widget<DeskHubState, Msg>> ApplicationHandler for DesktopSim<Root> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("RA6M3 DeskHub OS — WGPU Hardware GPU (Press 'E' to toggle Ethernet)")
            .with_inner_size(PhysicalSize::new(LCD_W * SCALE, LCD_H * SCALE))
            .with_resizable(true);
        let window = Arc::new(event_loop.create_window(attrs).expect("create window"));
        self.gpu = Some(GpuState::new(window));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(sz) => {
                if let Some(gpu) = self.gpu.as_mut() {
                    gpu.resize(sz.width, sz.height);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(gpu) = self.gpu.as_ref() {
                    let sz = gpu.window.inner_size();
                    if sz.width > 0 && sz.height > 0 {
                        let lx = (position.x * f64::from(LCD_W) / f64::from(sz.width)) as i32;
                        let ly = (position.y * f64::from(LCD_H) / f64::from(sz.height)) as i32;
                        self.cursor_pos = Point::new(
                            lx.clamp(0, LCD_W as i32 - 1),
                            ly.clamp(0, LCD_H as i32 - 1),
                        );
                        if self.mouse_down {
                            if let Some(msg) = self.app.handle_raw_input(
                                &mut self.state,
                                RawInput::Touch {
                                    pos: self.cursor_pos,
                                    state: TouchState::Move,
                                },
                                &self.mapper,
                            ) {
                                self.handle_msg(msg);
                            }
                        }
                    }
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                self.mouse_down = true;
                if let Some(msg) = self.app.handle_raw_input(
                    &mut self.state,
                    RawInput::Touch {
                        pos: self.cursor_pos,
                        state: TouchState::Down,
                    },
                    &self.mapper,
                ) {
                    self.handle_msg(msg);
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                self.mouse_down = false;
                if let Some(msg) = self.app.handle_raw_input(
                    &mut self.state,
                    RawInput::Touch {
                        pos: self.cursor_pos,
                        state: TouchState::Up,
                    },
                    &self.mapper,
                ) {
                    self.handle_msg(msg);
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if let PhysicalKey::Code(KeyCode::KeyE) = event.physical_key {
                    self.toggle_mock_cable();
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_millis(16),
        ));
        if let Some(gpu) = self.gpu.as_ref() {
            gpu.window.request_redraw();
        }
    }
}

fn main() {
    let event_loop = EventLoop::new().expect("event loop");
    let mut sim = DesktopSim::new(build_root());
    let _ = event_loop.run_app(&mut sim);
}
