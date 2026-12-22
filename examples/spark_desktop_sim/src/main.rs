//! 1:1 Desktop simulator for the exact STM32F407 Spark V1 240x240 UI (`examples/stm32f407_spark/src/ui.rs`).
//!
//! Run on desktop for instant iteration before flashing to STM32F407:
//!   `cargo run -p easy_ui_spark_sim`
//!
//! Keyboard controls match Spark V1's 4 physical buttons 1:1:
//! - `Left`  -> `KEY_LEFT`  (`PC0`, Prev / Adjust -1)
//! - `Right` -> `KEY_RIGHT` (`PC4`, Next / Adjust +1)
//! - `Up` / `Enter` / `Space` -> `KEY_UP` (`PC5`, Confirm / Toggle edit)
//! - `Down` / `Esc` -> `KEY_DOWN` (`PC1`, Back / Exit edit)
//!
//! Also supports mouse click, drag, and scroll wheel.

#![forbid(unsafe_code)]

#[path = "../../stm32f407_spark/src/ui.rs"]
mod ui;

use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};

use easy_ui_core::prelude::*;
use easy_ui_image::image;
use easy_ui_soft::Rgb32Framebuffer;
use softbuffer::{Context, Surface};
use ui::{DashboardState, Msg, SCREEN_HEIGHT, SCREEN_WIDTH, SparkFont, build_root};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

const WIFI_ICON: ImageData<'static> = image!(
    "../stm32f407_spark/assets/wifi.svg",
    format = alpha8,
    size = (16, 16)
);

struct SimRunner<Root> {
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    app: App<Root, SparkFont>,
    state: DashboardState,
    mapper: DefaultInputMapper,
    cursor_pos: Point,
    mouse_down: bool,
    last_tick: Instant,
    last_telemetry: Instant,
    seq: u32,
}

impl<Root: Widget<DashboardState, Msg>> SimRunner<Root> {
    fn handle_msg(&mut self, msg: Msg) {
        match msg {
            Msg::ToggleTheme => {
                self.state.dark_mode = !self.state.dark_mode;
                if self.state.dark_mode {
                    self.app.set_theme(Theme::dark());
                } else {
                    self.app.set_theme(Theme::light());
                }
            }
            Msg::ToggleLang => {
                self.state.zh_cn = !self.state.zh_cn;
                self.state.toasts.info(if self.state.zh_cn {
                    "已切换：简体中文"
                } else {
                    "Switched: English"
                });
                self.app.mark_dirty();
            }
            Msg::TriggerAsyncSync => {
                self.push_telemetry(true);
            }
        }
    }

    fn push_telemetry(&mut self, manual: bool) {
        self.seq = self.seq.wrapping_add(1);
        let cpu = 25 + ((self.seq * 13) % 65);
        let temp = 42 + ((self.seq * 7) % 40);
        let bat = 95u32.saturating_sub((self.seq * 3) % 45);
        self.state.cpu_pct = cpu;
        self.state.temp_pct = temp;
        self.state.battery_pct = bat;
        self.state.push_cpu_sample(cpu);
        if manual {
            self.state.toasts.success(if self.state.zh_cn {
                "异步同步完成！"
            } else {
                "Async sync OK!"
            });
        }
        self.app.mark_dirty();
    }

    fn render_frame(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let Some(surface) = self.surface.as_mut() else {
            return;
        };
        let size = window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        if surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut buffer) = surface.buffer_mut() else {
            return;
        };
        let mut renderer = Rgb32Framebuffer::new(&mut buffer, w.get(), h.get());
        let Ok(_) = self.app.render_dirty(&self.state, &mut renderer);
        let _ = buffer.present();
    }
}

impl<Root: Widget<DashboardState, Msg>> ApplicationHandler for SimRunner<Root> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("STM32F407 Spark V1 (240x240 1:1 Sim)")
            .with_inner_size(PhysicalSize::new(SCREEN_WIDTH, SCREEN_HEIGHT))
            .with_resizable(false);

        let Ok(win) = event_loop.create_window(attrs) else {
            event_loop.exit();
            return;
        };
        let win = Rc::new(win);
        let Ok(ctx) = Context::new(Rc::clone(&win)) else {
            event_loop.exit();
            return;
        };
        let Ok(surface) = Surface::new(&ctx, Rc::clone(&win)) else {
            event_loop.exit();
            return;
        };
        win.request_redraw();
        self.window = Some(win);
        self.surface = Some(surface);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_pos = Point::new(position.x as i32, position.y as i32);
                if self.mouse_down
                    && let Some(msg) = self.app.handle_raw_input(
                        &mut self.state,
                        RawInput::Touch {
                            pos: self.cursor_pos,
                            state: TouchState::Move,
                        },
                        &self.mapper,
                    )
                {
                    self.handle_msg(msg);
                }
            }
            WindowEvent::MouseInput {
                state: btn_state,
                button: MouseButton::Left,
                ..
            } => {
                let touch_state = match btn_state {
                    ElementState::Pressed => {
                        self.mouse_down = true;
                        TouchState::Down
                    }
                    ElementState::Released => {
                        self.mouse_down = false;
                        TouchState::Up
                    }
                };
                if let Some(msg) = self.app.handle_raw_input(
                    &mut self.state,
                    RawInput::Touch {
                        pos: self.cursor_pos,
                        state: touch_state,
                    },
                    &self.mapper,
                ) {
                    self.handle_msg(msg);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -(y * 24.0) as i32,
                    MouseScrollDelta::PixelDelta(p) => -(p.y as i32),
                };
                if dy != 0
                    && let Some(msg) = self.app.handle_raw_input(
                        &mut self.state,
                        RawInput::Wheel { delta_y: dy },
                        &self.mapper,
                    )
                {
                    self.handle_msg(msg);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state != ElementState::Pressed || event.repeat {
                    return;
                }
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                let raw = match code {
                    KeyCode::ArrowLeft => Some(RawInput::Encoder {
                        delta: -1,
                        pressed: false,
                    }),
                    KeyCode::ArrowRight | KeyCode::Tab => Some(RawInput::Encoder {
                        delta: 1,
                        pressed: false,
                    }),
                    KeyCode::ArrowUp | KeyCode::Enter | KeyCode::Space => Some(RawInput::Encoder {
                        delta: 0,
                        pressed: true,
                    }),
                    KeyCode::ArrowDown | KeyCode::Escape => Some(RawInput::Key {
                        code: DefaultKey::Back,
                        state: KeyState::Down,
                    }),
                    _ => None,
                };
                if let Some(r) = raw
                    && let Some(msg) = self.app.handle_raw_input(&mut self.state, r, &self.mapper)
                {
                    self.handle_msg(msg);
                }
            }
            WindowEvent::RedrawRequested => self.render_frame(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let dt_ms = now.duration_since(self.last_tick).as_millis().min(100) as u32;
        if dt_ms >= 16 {
            self.last_tick = now;
            if self.state.active_tab == 3 {
                self.state.step_bench();
                self.app.mark_dirty();
            }
            if self.state.wifi_enabled && now.duration_since(self.last_telemetry) >= Duration::from_secs(2) {
                self.last_telemetry = now;
                self.push_telemetry(false);
            }
            if let Some(msg) = self.app.tick_gestures(&mut self.state, dt_ms) {
                self.handle_msg(msg);
            }
            let _ = self.app.tick(dt_ms);
            if self.state.toasts.tick(dt_ms) {
                self.app.mark_dirty();
            }
        }
        if self.app.is_dirty()
            && let Some(win) = self.window.as_ref()
        {
            win.request_redraw();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(now + Duration::from_millis(16)));
    }
}

fn main() {
    let Ok(event_loop) = EventLoop::new() else {
        eprintln!("Failed to create winit event loop");
        return;
    };

    let mut app = App::with_fonts(build_root(WIFI_ICON), Theme::dark(), SparkFont::load());
    app.set_perf_overlay(PerfOverlayConfig::only_fps().corner(OverlayCorner::BottomRight));

    let now = Instant::now();
    let mut runner = SimRunner {
        window: None,
        surface: None,
        app,
        state: DashboardState::new(),
        mapper: DefaultInputMapper,
        cursor_pos: Point::ZERO,
        mouse_down: false,
        last_tick: now,
        last_telemetry: now,
        seq: 0,
    };

    if let Err(err) = event_loop.run_app(&mut runner) {
        eprintln!("Event loop error: {err}");
    }
}
