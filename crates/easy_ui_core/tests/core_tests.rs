//! Integration and unit tests for all components in `easy_ui_core`:
//! covers all built-in widgets, unified color conversions, tuple `children`, layout, style inheritance, themes, scrolling, input gestures, routing, and custom widgets.

#![forbid(unsafe_code)]

use core::convert::Infallible;

use easy_ui_core::impl_styled;
use easy_ui_core::prelude::*;

/// In-memory mock renderer for headless verification of drawing, blending, and clipping behavior.
struct MockRenderer {
    size: Size,
    pixel_draws: usize,
    blend_draws: usize,
    rect_fills: usize,
    last_bg: Option<Color>,
}

impl MockRenderer {
    fn new(width: u32, height: u32) -> Self {
        Self {
            size: Size::new(width, height),
            pixel_draws: 0,
            blend_draws: 0,
            rect_fills: 0,
            last_bg: None,
        }
    }
}

impl Renderer for MockRenderer {
    type Error = Infallible;

    fn viewport(&self) -> Size {
        self.size
    }

    fn draw_pixel(&mut self, _pos: Point, _color: Color) -> Result<(), Self::Error> {
        self.pixel_draws = self.pixel_draws.saturating_add(1);
        Ok(())
    }

    fn blend_pixel(&mut self, _pos: Point, _color: Color, alpha: u8) -> Result<(), Self::Error> {
        if alpha > 0 {
            self.blend_draws = self.blend_draws.saturating_add(1);
            self.pixel_draws = self.pixel_draws.saturating_add(1);
        }
        Ok(())
    }

    fn fill_rect(&mut self, _rect: Rect, color: Color) -> Result<(), Self::Error> {
        self.rect_fills = self.rect_fills.saturating_add(1);
        self.last_bg = Some(color);
        Ok(())
    }
}

/// Example: custom progress bar widget reusing box-model rendering and `impl_styled!` (no color generics needed).
struct CustomMeter<F> {
    percent_fn: F,
    style: Style,
}

impl<F> CustomMeter<F> {
    const fn new(percent_fn: F) -> Self {
        Self {
            percent_fn,
            style: Style::new()
                .height(Length::Px(12))
                .bg_token(ColorToken::Surface)
                .border(1, ColorValue::Token(ColorToken::Border))
                .radius(4),
        }
    }
}

impl_styled!(CustomMeter<F>, style);

impl<State, Msg, F> Widget<State, Msg> for CustomMeter<F>
where
    F: Fn(&State) -> u8,
{
    fn widget_style(&self) -> &Style {
        &self.style
    }

    fn measure(&self, _state: &State, available: Size, _ctx: &LayoutCtx<'_>) -> Size {
        Size::new(
            self.style.width.resolve(available.width).unwrap_or(available.width),
            self.style.height.resolve(available.height).unwrap_or(12),
        )
    }

    fn render<R: Renderer>(
        &mut self,
        state: &State,
        rect: Rect,
        ctx: &mut RenderCtx<'_, '_, R>,
    ) -> Result<(), R::Error> {
        let content = render_box(ctx.renderer, rect, &self.style, ctx.theme)?;
        let pct = (self.percent_fn)(state).min(100);
        let fill_w = ((u64::from(content.size.width) * u64::from(pct)) / 100) as u32;
        if fill_w > 0 {
            ctx.renderer.fill_rect(
                Rect::new(content.left(), content.top(), fill_w, content.size.height),
                ctx.theme.color(ColorToken::Primary),
            )?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TestMsg {
    ClickAction,
    SelectItem(usize),
}

struct TestState<'a> {
    items: &'a [&'a str],
    progress: u8,
}

impl<'a> TestState<'a> {
    fn items(&self) -> &[&'a str] {
        self.items
    }
}

fn str_identity<'a>(item: &'a &str) -> &'a str {
    item
}

#[test]
fn test_unified_color_conversions_and_blending() {
    let c = Color::rgb(37, 99, 235);
    assert_eq!(Color::from_u32_rgb(c.to_u32_rgb()), c);

    // RGB565 round-trip error is within 5/6/5-bit quantization bounds
    let c565 = c.to_rgb565();
    let back = Color::from_rgb565(c565);
    assert!(c.r.abs_diff(back.r) <= 8);
    assert!(c.g.abs_diff(back.g) <= 4);
    assert!(c.b.abs_diff(back.b) <= 8);

    // Mono luminance threshold
    assert_eq!(Color::WHITE.to_mono(), Mono::On);
    assert_eq!(Color::BLACK.to_mono(), Mono::Off);

    // Translucent blending
    let blended = Color::blend(Color::BLACK, Color::WHITE, 128);
    assert!(blended.r > 120 && blended.r < 135);
}

#[test]
fn test_encoder_navigation_theme_and_dynamic_list() {
    let list_data = ["WiFi-1", "WiFi-2", "WiFi-3", "WiFi-4", "WiFi-5"];
    let mut state = TestState {
        items: &list_data,
        progress: 60,
    };

    let root = Column::new()
        .padding(Edges::all(8))
        .gap(Px(6))
        .cross_align(CrossAlign::Stretch)
        .children((
            Label::new("Title").font(FontId::MEDIUM),
            CustomMeter::new(|s: &TestState| s.progress).width(Length::Fill),
            Button::new("Action").on_click(TestMsg::ClickAction),
            ListView::new(TestState::items, str_identity)
                .height(Length::Px(80))
                .item_height(Px(24))
                .overflow(Overflow::Auto(Axis::Vertical))
                .on_select(TestMsg::SelectItem),
        ));

    let mut app = App::new(root, Theme::light());
    let mut renderer = MockRenderer::new(240, 240);
    let mapper = DefaultInputMapper;

    assert!(app.render(&state, &mut renderer).is_ok());
    assert!(renderer.rect_fills > 0);
    assert!(renderer.pixel_draws > 0);
    assert!(!app.is_dirty());

    // Initial focus is on Action button (slot 0); pressing encoder confirms and triggers ClickAction
    let msg = app.handle_raw_input(
        &mut state,
        RawInput::Encoder {
            delta: 0,
            pressed: true,
        },
        &mapper,
    );
    assert_eq!(msg, Some(TestMsg::ClickAction));

    // Rotate encoder down two steps -> focus moves to 2nd item in ListView (index 1)
    assert_eq!(
        app.handle_raw_input(
            &mut state,
            RawInput::Encoder {
                delta: 1,
                pressed: false,
            },
            &mapper,
        ),
        None
    );
    assert_eq!(
        app.handle_raw_input(
            &mut state,
            RawInput::Encoder {
                delta: 1,
                pressed: false,
            },
            &mapper,
        ),
        None
    );
    let select_msg = app.handle_raw_input(
        &mut state,
        RawInput::Encoder {
            delta: 0,
            pressed: true,
        },
        &mapper,
    );
    assert_eq!(select_msg, Some(TestMsg::SelectItem(1)));

    // Trigger focus slide animation and verify tick progression
    assert!(app.render(&state, &mut renderer).is_ok());
    assert!(app.tick(40));

    // Switching to dark theme automatically marks dirty
    app.set_theme(Theme::dark());
    assert!(app.is_dirty());
    assert!(app.render(&state, &mut renderer).is_ok());
}

#[test]
fn test_mono_oled_theme_and_overflow_hidden() {
    let mut state = TestState {
        items: &["A", "B", "C", "D"],
        progress: 100,
    };

    let root = Column::new()
        .overflow(Overflow::Hidden)
        .children((
            Label::new("OLED 128x64"),
            ListView::new(TestState::items, str_identity)
                .height(Length::Px(40))
                .scrollable(false)
                .on_select(TestMsg::SelectItem),
        ));

    let mut app = App::new(root, Theme::mono());
    let mut renderer = MockRenderer::new(128, 64);
    assert!(app.render(&state, &mut renderer).is_ok());

    // When scrolling is disabled, wheel events do not cause scroll changes
    let mapper = DefaultInputMapper;
    let _ = app.handle_raw_input(&mut state, RawInput::Wheel { delta_y: 40 }, &mapper);
    assert!(!app.tick(50));
}

#[test]
fn test_style_inheritance_and_animation_lerp() {
    let root_inherited = InheritedStyle::root();
    let parent_style = Style::new()
        .text_color(ColorValue::Token(ColorToken::Primary))
        .font(FontId::MEDIUM);
    let child_style = Style::new();

    let mid = root_inherited.inherit(&parent_style);
    let leaf = mid.inherit(&child_style);
    assert_eq!(leaf.text_color, ColorValue::Token(ColorToken::Primary));
    assert_eq!(leaf.font, FontId::MEDIUM);

    let mut anim = Animated::new(0i32, 100, Easing::EaseOutCubic);
    anim.animate_to(100);
    assert!(anim.tick(50));
    assert!(anim.current() > 50);
    assert!(anim.tick(60));
    assert_eq!(anim.current(), 100);
    assert!(!anim.is_active());
}

#[test]
fn test_gesture_recognizer_drag_swipe_long_press_and_focus_ring_none() {
    use easy_ui_core::input::GestureRecognizer;

    let mut gr = GestureRecognizer::default();

    // 1. Long press and repeat
    let b1 = gr.on_touch(Point::new(10, 10), TouchState::Down);
    assert_eq!(
        b1.iter().next(),
        Some(UiEvent::Pointer(PointerEvent::PressDown(Point::new(10, 10))))
    );
    assert_eq!(gr.tick(200).iter().next(), None);
    assert_eq!(
        gr.tick(350).iter().next(),
        Some(UiEvent::Pointer(PointerEvent::LongPress(Point::new(10, 10))))
    );
    assert_eq!(
        gr.tick(120).iter().next(),
        Some(UiEvent::Pointer(PointerEvent::LongPressRepeat(Point::new(
            10, 10
        ))))
    );
    let _ = gr.on_touch(Point::new(10, 10), TouchState::Up);

    // 2. Drag events (DragStart / DragMove / DragEnd) and Swipe
    let _ = gr.on_touch(Point::new(20, 20), TouchState::Down);
    let b_move = gr.on_touch(Point::new(20, 70), TouchState::Move);
    let mut iter = b_move.iter();
    assert_eq!(
        iter.next(),
        Some(UiEvent::Pointer(PointerEvent::DragStart {
            start: Point::new(20, 20),
            current: Point::new(20, 70),
        }))
    );
    assert_eq!(
        iter.next(),
        Some(UiEvent::Pointer(PointerEvent::DragMove {
            start: Point::new(20, 20),
            current: Point::new(20, 70),
            delta: Point::new(0, 50),
        }))
    );
    let b_up = gr.on_touch(Point::new(20, 80), TouchState::Up);
    let events: [Option<UiEvent>; 3] = {
        let mut arr = [None; 3];
        for (i, e) in b_up.iter().enumerate() {
            if let Some(slot) = arr.get_mut(i) {
                *slot = Some(e);
            }
        }
        arr
    };
    assert_eq!(
        events[1],
        Some(UiEvent::Pointer(PointerEvent::DragEnd {
            start: Point::new(20, 20),
            end: Point::new(20, 80),
            total_delta: Point::new(0, 60),
        }))
    );
    assert_eq!(
        events[2],
        Some(UiEvent::Pointer(PointerEvent::Swipe {
            direction: SwipeDirection::Down,
            start: Point::new(20, 20),
            end: Point::new(20, 80),
        }))
    );

    // 3. Disable global FocusRing and draw anti-aliased circle
    let state = TestState {
        items: &["One"],
        progress: 50,
    };
    let root = Column::new().child(Button::new("OK").on_click(TestMsg::ClickAction));
    let mut app = App::new(root, Theme::light());
    app.set_focus_ring(FocusRingStyle::None);
    assert_eq!(app.focus_ring(), FocusRingStyle::None);

    let mut renderer = MockRenderer::new(120, 120);
    assert!(app.render(&state, &mut renderer).is_ok());
    assert!(
        renderer
            .draw_circle(Point::new(60, 60), 12, Some(Color::WHITE), None)
            .is_ok()
    );
}

#[test]
fn test_euf_zero_copy_font_parse_and_lookup() {
    use easy_ui_core::render::EUF_MAGIC;

    let mut bytes = [0u8; 12 + 18 + 2];
    bytes[0..4].copy_from_slice(EUF_MAGIC);
    bytes[4..6].copy_from_slice(&16u16.to_le_bytes());
    bytes[6..10].copy_from_slice(&1u32.to_le_bytes());
    bytes[12..16].copy_from_slice(&('中' as u32).to_le_bytes());
    bytes[16..18].copy_from_slice(&2u16.to_le_bytes());
    bytes[18..20].copy_from_slice(&2u16.to_le_bytes());
    bytes[20..22].copy_from_slice(&16u16.to_le_bytes());
    bytes[22..24].copy_from_slice(&0i16.to_le_bytes());
    bytes[24..26].copy_from_slice(&1i16.to_le_bytes());
    bytes[26..30].copy_from_slice(&0u32.to_le_bytes());
    bytes[30] = 0xF8;
    bytes[31] = 0x40;

    let font = EufFont::parse(&bytes);
    assert!(font.is_ok());
    if let Ok(f) = font {
        assert_eq!(f.line_height(), 16);
        assert_eq!(f.glyph_count(), 1);
        assert_eq!(f.advance_x(FontId::SMALL, '中'), Some(16));
        assert_eq!(f.advance_x(FontId::SMALL, 'A'), None);
        if let Some(g) = f.glyph('中') {
            assert_eq!(g.alpha_at(0, 0), 255);
            assert_eq!(g.alpha_at(1, 0), 136);
            assert_eq!(g.alpha_at(0, 1), 68);
            assert_eq!(g.alpha_at(1, 1), 0);
        }
    }
}

#[test]
fn test_overlay_color_and_canvas_drawing_apis() {
    struct TestPainter;
    impl CanvasPaint<TestState<'_>> for TestPainter {
        fn paint<R: Renderer>(
            &self,
            _state: &TestState<'_>,
            p: &mut CanvasPainter<'_, R>,
        ) -> Result<(), R::Error> {
            p.clear(Color::rgba(255, 255, 255, 200))?;
            p.draw_line(Point::new(0, 0), Point::new(40, 20), 2, Color::rgb(255, 0, 0))?;
            p.draw_circle(Point::new(20, 20), 8, Some(Color::rgb(0, 255, 0)), None)?;
            p.draw_polyline(
                &[Point::new(2, 2), Point::new(10, 12), Point::new(20, 6)],
                2,
                Color::rgb(0, 0, 255),
            )?;
            p.draw_text(Point::new(4, 4), "Hi", FontId::SMALL, Color::rgba(0, 0, 0, 180))?;
            Ok(())
        }
    }

    let theme = Theme::light();
    let overlay = ColorValue::overlay(Color::WHITE, 128);
    let blended = overlay.resolve_over(Color::BLACK, &theme);
    assert!(blended.r > 120 && blended.r < 135);

    let state = TestState {
        items: &[],
        progress: 0,
    };
    let root = Column::new()
        .padding(Edges::all(10))
        .child(Canvas::<TestState<'_>, TestMsg, _>::new(TestPainter).height(Length::Px(60)));
    let mut app = App::new(root, theme);
    let mut renderer = MockRenderer::new(120, 100);
    assert!(app.render(&state, &mut renderer).is_ok());
    assert!(renderer.pixel_draws > 0);
}

#[test]
fn test_form_widgets_edit_mode_floating_select_and_modal() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum FormMsg {
        Switch(bool),
        Slide(i32),
        Check(bool),
        Radio(u8),
        Select(usize),
        Confirm,
        Cancel,
    }

    struct FormState {
        on: bool,
        val: i32,
        checked: bool,
        radio: u8,
        sel: usize,
        modal: bool,
    }

    let mut state = FormState {
        on: false,
        val: 50,
        checked: true,
        radio: 1,
        sel: 0,
        modal: false,
    };

    const OPTS: &[&str] = &["A", "B", "C"];
    let page = Column::new().children((
        Switch::new(|s: &FormState| s.on).label("S").on_toggle(FormMsg::Switch),
        Slider::new(|s: &FormState| s.val, 0, 100).step(10).on_change(FormMsg::Slide),
        Checkbox::new("C", |s: &FormState| s.checked).on_toggle(FormMsg::Check),
        Radio::new("R1", 1u8, |s: &FormState| s.radio).on_select(FormMsg::Radio),
        Select::new(OPTS, |s: &FormState| s.sel).on_change(FormMsg::Select),
    ));

    let root = Modal::new(page, |s: &FormState| s.modal)
        .on_confirm(FormMsg::Confirm)
        .on_cancel(FormMsg::Cancel);

    let mut app = App::new(root, Theme::light());
    let mut renderer = MockRenderer::new(320, 400);
    let mapper = DefaultInputMapper;

    assert!(app.render(&state, &mut renderer).is_ok());

    let enc_confirm = RawInput::Encoder {
        delta: 0,
        pressed: true,
    };
    let enc_next = RawInput::Encoder {
        delta: 1,
        pressed: false,
    };

    // 1. Switch toggles directly on single Confirm press
    assert_eq!(
        app.handle_raw_input(&mut state, enc_confirm, &mapper),
        Some(FormMsg::Switch(true))
    );
    state.on = true;

    // 2. Slider edit mode
    assert_eq!(app.handle_raw_input(&mut state, enc_next, &mapper), None);
    assert_eq!(app.handle_raw_input(&mut state, enc_confirm, &mapper), None);
    assert_eq!(
        app.handle_raw_input(&mut state, enc_next, &mapper),
        Some(FormMsg::Slide(60))
    );
    state.val = 60;
    assert_eq!(app.handle_raw_input(&mut state, enc_confirm, &mapper), None);

    // 3. Checkbox (slot 2), Radio (slot 3), and Select (slot 4)
    assert_eq!(app.handle_raw_input(&mut state, enc_next, &mapper), None);
    assert_eq!(
        app.handle_raw_input(&mut state, enc_confirm, &mapper),
        Some(FormMsg::Check(false))
    );
    assert_eq!(app.handle_raw_input(&mut state, enc_next, &mapper), None);
    assert_eq!(
        app.handle_raw_input(&mut state, enc_confirm, &mapper),
        Some(FormMsg::Radio(1))
    );
    assert_eq!(app.handle_raw_input(&mut state, enc_next, &mapper), None);
    assert_eq!(app.handle_raw_input(&mut state, enc_confirm, &mapper), None);
    assert!(app.render(&state, &mut renderer).is_ok());
    assert_eq!(app.handle_raw_input(&mut state, enc_next, &mapper), None);
    assert_eq!(
        app.handle_raw_input(&mut state, enc_confirm, &mapper),
        Some(FormMsg::Select(1))
    );

    // 4. Press Back to trigger Cancel after Modal opens
    state.modal = true;
    assert!(app.render(&state, &mut renderer).is_ok());
    let msg = app.handle_raw_input(
        &mut state,
        RawInput::Key {
            code: DefaultKey::Back,
            state: KeyState::Down,
        },
        &mapper,
    );
    assert_eq!(msg, Some(FormMsg::Cancel));
}

#[test]
fn test_multipage_router_navstack_and_perf_overlay() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Page {
        Home,
        Debug,
    }

    struct MultiState {
        nav: NavStack<Page, 4>,
        enabled: bool,
        clicked_second: bool,
    }

    let mut state = MultiState {
        nav: NavStack::new(Page::Home),
        enabled: false,
        clicked_second: false,
    };

    let home = Column::new().children((
        Button::<MultiState, ()>::new("First"),
        Button::<MultiState, ()>::new("Go Debug").on_click_state(|s: &mut MultiState| {
            s.clicked_second = true;
            let _ = s.nav.push(Page::Debug);
        }),
    ));
    let debug = Column::new().child(
        Checkbox::<MultiState, ()>::new("Enable", |s| s.enabled)
            .on_toggle_state(|s, v| s.enabled = v),
    );

    let router = Router::with_depth(|s: &MultiState| s.nav.snapshot())
        .page(Page::Home, home)
        .page(Page::Debug, debug);

    let mut app = App::new(router, Theme::light());
    app.set_perf_overlay(PerfOverlayConfig::all());
    app.set_system_metrics(15, 42);

    let mut renderer = MockRenderer::new(240, 200);
    let mapper = DefaultInputMapper;
    let enc_next = RawInput::Encoder {
        delta: 1,
        pressed: false,
    };
    let enc_confirm = RawInput::Encoder {
        delta: 0,
        pressed: true,
    };

    assert!(app.render(&state, &mut renderer).is_ok());
    let _ = app.handle_raw_input(&mut state, enc_next, &mapper);
    assert!(app.render(&state, &mut renderer).is_ok());

    let _ = app.handle_raw_input(&mut state, enc_confirm, &mapper);
    assert_eq!(state.nav.current(), Page::Debug);
    assert!(state.nav.can_pop());
    assert!(app.render(&state, &mut renderer).is_ok());

    let _ = app.handle_raw_input(&mut state, enc_confirm, &mapper);
    assert!(state.enabled);

    state.clicked_second = false;
    assert!(state.nav.pop());
    assert!(app.render(&state, &mut renderer).is_ok());
    let _ = app.handle_raw_input(&mut state, enc_confirm, &mapper);
    assert!(state.clicked_second);
    assert_eq!(state.nav.current(), Page::Debug);

    #[cfg(feature = "perf-overlay")]
    {
        use easy_ui_core::app::format_perf_line;
        let stats = PerfStats {
            fps: 60,
            cpu_percent: 15,
            mem_percent: 42,
        };
        let mut buf = [0u8; 40];
        assert_eq!(
            format_perf_line(PerfOverlayConfig::only_fps(), stats, &mut buf),
            "FPS:60"
        );
        assert_eq!(
            format_perf_line(PerfOverlayConfig::only_cpu(), stats, &mut buf),
            "CPU:15%"
        );
        assert_eq!(
            format_perf_line(PerfOverlayConfig::only_mem(), stats, &mut buf),
            "MEM:42%"
        );
        assert_eq!(
            format_perf_line(PerfOverlayConfig::all(), stats, &mut buf),
            "FPS:60 CPU:15% MEM:42%"
        );
    }
}

#[test]
fn test_text_input_and_virtual_keyboard_with_vector_icons() {
    let mut tb = TextBuf::<4>::new();
    assert!(tb.push_char('1'));
    assert!(tb.push_char('2'));
    assert!(tb.push_char('3'));
    assert!(tb.push_char('4'));
    assert!(!tb.push_char('5'));
    assert_eq!(tb.as_str(), "1234");
    assert!(tb.pop_char());
    assert_eq!(tb.as_str(), "123");

    struct KbState {
        pin: TextBuf<8>,
        name: TextBuf<16>,
        submitted: bool,
    }
    let mut state = KbState {
        pin: TextBuf::new(),
        name: TextBuf::new(),
        submitted: false,
    };

    let root = Column::new().children((
        TextInput::<KbState, (), 8>::new(|s| &s.pin, |s| &mut s.pin)
            .mode(InputMode::Numeric)
            .on_submit_state(|s| s.submitted = true),
        TextInput::<KbState, (), 16>::new(|s| &s.name, |s| &mut s.name)
            .mode(InputMode::Text)
            .password(true),
    ));

    let mut app = App::new(root, Theme::light());
    let mut renderer = MockRenderer::new(320, 400);
    let mapper = DefaultInputMapper;
    let confirm = RawInput::Encoder {
        delta: 0,
        pressed: true,
    };
    let next = RawInput::Encoder {
        delta: 1,
        pressed: false,
    };

    // 1. Numeric keypad input + backspace rendering (including vector backspace icon)
    assert!(app.render(&state, &mut renderer).is_ok());
    let _ = app.handle_raw_input(&mut state, confirm, &mapper);
    assert!(app.render(&state, &mut renderer).is_ok());
    let _ = app.handle_raw_input(&mut state, confirm, &mapper);
    let _ = app.handle_raw_input(&mut state, next, &mapper);
    let _ = app.handle_raw_input(&mut state, confirm, &mapper);
    assert_eq!(state.pin.as_str(), "12");

    // Press Back to close numeric keypad and switch to full keyboard input (renders vector Shift + Backspace icons)
    let _ = app.handle_raw_input(
        &mut state,
        RawInput::Key {
            code: DefaultKey::Back,
            state: KeyState::Down,
        },
        &mapper,
    );
    let _ = app.handle_raw_input(&mut state, next, &mapper);
    let _ = app.handle_raw_input(&mut state, confirm, &mapper);
    assert!(app.render(&state, &mut renderer).is_ok());
    assert!(renderer.blend_draws + renderer.pixel_draws + renderer.rect_fills > 0);
}

#[test]
fn test_container_divider_and_image_all_formats() {
    let rgba_pixels: [u8; 16] = [
        255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 255, 255, 0, 0,
    ];
    let rgb565_pixels: [u8; 8] = [0xF8, 0x00, 0x07, 0xE0, 0x00, 0x1F, 0xFF, 0xFF];
    let mono_pixels: [u8; 2] = [0b1010_0000, 0b0101_0000];

    let state = ();
    let root = Column::new().gap(Px(4)).children((
        Container::empty()
            .size(Px(40), Px(16))
            .bg(ColorToken::Primary)
            .radius(4),
        Container::new(Label::new("Wrapped"))
            .padding(Edges::all(4))
            .bg(ColorToken::Surface),
        Divider::horizontal().thickness(2).color(ColorToken::Primary),
        Row::new().height(Length::Px(24)).children((
            Image::new(ImageData::from_rgba8(2, 2, &rgba_pixels))
                .size(Px(20), Px(20))
                .fit(ImageFit::Fill)
                .radius(4),
            Divider::vertical().thickness(1),
            Image::new(ImageData::from_rgb565(2, 2, &rgb565_pixels))
                .size(Px(20), Px(20))
                .fit(ImageFit::Contain),
            Image::new(ImageData::from_mono(4, 2, &mono_pixels))
                .size(Px(20), Px(20))
                .fit(ImageFit::Original)
                .tint(ColorToken::Primary),
        )),
    ));

    let mut app: App<_, BuiltinFont> = App::new(root, Theme::light());
    let mut renderer = MockRenderer::new(200, 160);
    assert!(app.render::<(), (), _>(&state, &mut renderer).is_ok());
    assert!(renderer.pixel_draws > 0);
    assert!(renderer.rect_fills > 0);
}

#[test]
fn test_progress_bar_and_ring_gauge_animation() {
    struct GaugeState {
        val: u32,
    }
    let mut state = GaugeState { val: 25 };

    let root = Column::new().gap(Px(8)).children((
        ProgressBar::new(|s: &GaugeState| s.val, 100)
            .show_percent(true)
            .bar_color(ColorToken::Primary),
        RingGauge::new(|s: &GaugeState| s.val, 100)
            .size(Px(64), Px(64))
            .thickness(6)
            .label("电量")
            .show_percent(true),
    ));

    let mut app: App<_, BuiltinFont> = App::new(root, Theme::dark());
    let mut renderer = MockRenderer::new(160, 140);
    assert!(app.render::<GaugeState, (), _>(&state, &mut renderer).is_ok());
    assert!(renderer.blend_draws + renderer.pixel_draws + renderer.rect_fills > 0);

    // Update target value and verify smooth interpolation animation runs
    state.val = 90;
    app.mark_dirty();
    assert!(app.render::<GaugeState, (), _>(&state, &mut renderer).is_ok());
    assert!(app.tick::<GaugeState, ()>(50));
    assert!(app.tick::<GaugeState, ()>(250));
    assert!(!app.tick::<GaugeState, ()>(50));
}

#[test]
fn test_tabs_touch_and_encoder_switching() {
    struct TabState {
        idx: usize,
    }
    let mut state = TabState { idx: 0 };
    const LABELS: &[&str] = &["总览", "网络", "日志"];

    let root = Column::new().child(
        Tabs::<TabState, ()>::new(LABELS, |s| s.idx).on_change_state(|s, i| s.idx = i),
    );

    let mut app = App::new(root, Theme::light());
    let mut renderer = MockRenderer::new(300, 80);
    let mapper = DefaultInputMapper;
    assert!(app.render(&state, &mut renderer).is_ok());

    // Encoder: confirm to enter edit mode -> step to tab 1 -> step to tab 2 -> confirm to exit
    let confirm = RawInput::Encoder {
        delta: 0,
        pressed: true,
    };
    let next = RawInput::Encoder {
        delta: 1,
        pressed: false,
    };
    let _ = app.handle_raw_input(&mut state, confirm, &mapper);
    let _ = app.handle_raw_input(&mut state, next, &mapper);
    assert_eq!(state.idx, 1);
    let _ = app.handle_raw_input(&mut state, next, &mapper);
    assert_eq!(state.idx, 2);
    let _ = app.handle_raw_input(&mut state, confirm, &mapper);

    // Touch tap directly on the 1st tab region
    let _ = app.handle_raw_input(
        &mut state,
        RawInput::Touch {
            pos: Point::new(40, 14),
            state: TouchState::Down,
        },
        &mapper,
    );
    let _ = app.handle_raw_input(
        &mut state,
        RawInput::Touch {
            pos: Point::new(40, 14),
            state: TouchState::Up,
        },
        &mapper,
    );
    assert_eq!(state.idx, 0);
}

#[test]
fn test_custom_list_view_arbitrary_item_paint_and_selection() {
    #[derive(Clone, Copy)]
    struct SensorItem {
        name: &'static str,
        level: u8,
    }
    struct ListState {
        sensors: [SensorItem; 3],
        selected: Option<usize>,
    }
    struct SensorRowPainter;
    impl ListItemPaint<SensorItem> for SensorRowPainter {
        fn paint_item<R: Renderer>(
            &self,
            item: &SensorItem,
            _index: usize,
            focused: bool,
            p: &mut CanvasPainter<'_, R>,
        ) -> Result<(), R::Error> {
            let sz = p.size();
            let bg = if focused {
                p.theme().color(ColorToken::Primary)
            } else {
                p.theme().color(ColorToken::Background)
            };
            p.draw_rounded_rect(Rect::from_origin_size(Point::ZERO, sz), 4, Some(bg), None)?;
            p.draw_circle(
                Point::new(12, (sz.height / 2) as i32),
                4,
                Some(Color::rgb(34, 197, 94)),
                None,
            )?;
            p.draw_text(
                Point::new(24, 6),
                item.name,
                FontId::SMALL,
                p.theme().color(ColorToken::Text),
            )?;
            let bar_w = u32::from(item.level).min(50);
            p.fill_rect(Rect::new(120, 12, bar_w, 6), p.theme().color(ColorToken::Primary))
        }
    }

    let mut state = ListState {
        sensors: [
            SensorItem {
                name: "Temp",
                level: 40,
            },
            SensorItem {
                name: "Humid",
                level: 25,
            },
            SensorItem {
                name: "CO2",
                level: 50,
            },
        ],
        selected: None,
    };

    let root = Column::new().child(
        CustomListView::<ListState, SensorItem, (), _>::new(
            |s| &s.sensors,
            SensorRowPainter,
        )
        .height(Length::Px(120))
        .item_height(Px(32))
        .on_select_state(|s, idx| s.selected = Some(idx)),
    );

    let mut app = App::new(root, Theme::light());
    let mut renderer = MockRenderer::new(220, 140);
    let mapper = DefaultInputMapper;
    assert!(app.render(&state, &mut renderer).is_ok());

    // Encoder selects 2nd item downward and confirms
    let _ = app.handle_raw_input(
        &mut state,
        RawInput::Encoder {
            delta: 1,
            pressed: false,
        },
        &mapper,
    );
    let _ = app.handle_raw_input(
        &mut state,
        RawInput::Encoder {
            delta: 0,
            pressed: true,
        },
        &mapper,
    );
    assert_eq!(state.selected, Some(1));
}

#[test]
fn test_toast_policies_dedup_expiration_and_click_through() {
    // 1. Replace policy + deduplication resets countdown
    let mut mgr = ToastManager::<4>::new(ToastPolicy::Replace);
    mgr.push("Saved", ToastLevel::Success, 1000);
    assert_eq!(mgr.len(), 1);
    assert!(mgr.tick(500));
    mgr.push("Saved", ToastLevel::Success, 1000); // Deduplicates same text & level and resets countdown
    assert_eq!(mgr.len(), 1);
    assert_eq!(mgr.get(0).map(|i| i.remaining_ms), Some(1000));
    mgr.push("New", ToastLevel::Warning, 800); // Replace overwrites the previous entry
    assert_eq!(mgr.len(), 1);
    assert_eq!(mgr.get(0).map(|i| i.text.as_str()), Some("New"));

    // 2. Queue policy: displays 1 at a time; shows the second after the first expires
    let mut q = ToastManager::<3>::new(ToastPolicy::Queue);
    q.push("First", ToastLevel::Info, 500);
    q.push("Second", ToastLevel::Error, 500);
    assert_eq!(q.len(), 2);
    assert_eq!(q.visible_count(), 1);
    assert!(q.tick(500));
    assert_eq!(q.len(), 1);
    assert_eq!(q.get(0).map(|i| i.text.as_str()), Some("Second"));
    assert!(q.tick(500));
    assert!(q.is_empty());

    // 3. Stack(2) policy + evict oldest entry at capacity
    let mut st = ToastManager::<3>::new(ToastPolicy::Stack(2));
    st.info("A");
    st.success("B");
    st.warning("C");
    st.error("D"); // Capacity 3, evicts "A"
    assert_eq!(st.len(), 3);
    assert_eq!(st.visible_count(), 2);
    assert_eq!(st.get(0).map(|i| i.text.as_str()), Some("B"));

    // 4. ToastOverlay rendering and click-through (does not block underlying button clicks)
    struct ToastState {
        toasts: ToastManager<4>,
        clicked: bool,
    }
    let mut state = ToastState {
        toasts: ToastManager::new(ToastPolicy::Stack(2)),
        clicked: false,
    };
    state.toasts.success("Connected");

    let content = Column::new().child(
        Button::<ToastState, ()>::new("ClickMe").on_click_state(|s| s.clicked = true),
    );
    let root = ToastOverlay::new(content, |s: &ToastState| &s.toasts);
    let mut app = App::new(root, Theme::light());
    let mut renderer = MockRenderer::new(240, 160);
    let mapper = DefaultInputMapper;

    assert!(app.render(&state, &mut renderer).is_ok());
    assert!(renderer.pixel_draws > 0);
    // Even while Toast is visible, pressing confirm passes straight through to the underlying Button
    let _ = app.handle_raw_input(
        &mut state,
        RawInput::Encoder {
            delta: 0,
            pressed: true,
        },
        &mapper,
    );
    assert!(state.clicked);
}

#[test]
fn test_length_ext_and_slider_drag_does_not_scroll_outer_column() {
    // 1. Verify 16.px() / 16.to_px() / 50.pct() / 50.to_pct() unit extensions
    assert_eq!(16u16.px(), Px(16));
    assert_eq!(16i32.to_px(), Px(16));
    assert_eq!((-5i32).to_px(), Px(0));
    assert_eq!(50u8.pct(), Percent(50));
    assert_eq!(150u32.to_pct(), Percent(100));

    // 2. Verify diagonal dragging of Slider inside a scrollable Column updates only Slider value without triggering outer scroll
    struct DragState {
        val: i32,
    }
    let mut state = DragState { val: 50 };

    let root = Column::new()
        .overflow(Overflow::Auto(Axis::Vertical))
        .gap(8.px())
        .children((
            Slider::<DragState, ()>::new(|s| s.val, 0, 100)
                .height(30.px())
                .on_change_state(|s, v| s.val = v),
            Container::empty().height(300.to_px()),
        ));

    let mut app = App::new(root, Theme::light());
    let mut renderer = MockRenderer::new(200, 120);
    let mapper = DefaultInputMapper;
    assert!(app.render(&state, &mut renderer).is_ok());

    // Press inside Slider and drag diagonally down-right (dx=+40, dy=+35)
    let _ = app.handle_raw_input(
        &mut state,
        RawInput::Touch {
            pos: Point::new(100, 15),
            state: TouchState::Down,
        },
        &mapper,
    );
    let _ = app.handle_raw_input(
        &mut state,
        RawInput::Touch {
            pos: Point::new(140, 50),
            state: TouchState::Move,
        },
        &mapper,
    );
    let _ = app.handle_raw_input(
        &mut state,
        RawInput::Touch {
            pos: Point::new(140, 50),
            state: TouchState::Up,
        },
        &mapper,
    );

    assert!(state.val > 65);
    // Outer Column was not dragged and should produce no scroll inertia/bounce animation
    assert!(!app.tick(30));
}

#[test]
fn test_clipped_renderer_opacity_stack_and_generic_carousel() {
    use easy_ui_core::render::ClippedRenderer;

    // 1. Verify ClippedRenderer container-level opacity stack multiplication and zero-overhead fast path
    let mut inner = MockRenderer::new(100, 100);
    let mut clipped = ClippedRenderer::<_, 8>::new(&mut inner);
    assert_eq!(clipped.current_opacity(), 255);
    assert!(clipped.push_opacity(128));
    assert_eq!(clipped.current_opacity(), 128);
    assert!(clipped.push_opacity(128));
    assert_eq!(clipped.current_opacity(), 64);
    assert!(
        clipped
            .fill_rect(Rect::new(0, 0, 4, 4), Color::WHITE)
            .is_ok()
    );
    clipped.pop_opacity();
    assert_eq!(clipped.current_opacity(), 128);
    clipped.pop_opacity();
    assert_eq!(clipped.current_opacity(), 255);
    assert_eq!(inner.blend_draws, 16);

    // 2. Verify generic Carousel container (with real Button/Label/RingGauge children, magnetic snapping, and center-card interaction)
    struct CState {
        active: usize,
        clicked: bool,
    }
    let mut state = CState {
        active: 0,
        clicked: false,
    };

    let root = Column::new().child(
        Carousel::<CState, (), _>::new()
            .height(200.px())
            .card_size(120.px(), 140.px())
            .on_change_state(|s, idx| s.active = idx)
            .children((
                Column::new().bg(ColorToken::Surface).child(
                    Button::<CState, ()>::new("Card0").on_click_state(|s| s.clicked = true),
                ),
                Column::new()
                    .bg(ColorToken::Surface)
                    .child(Label::new("Card1")),
                Column::new()
                    .bg(ColorToken::Surface)
                    .child(Label::new("Card2")),
            )),
    );

    let mut app = App::new(root, Theme::dark());
    let mut renderer = MockRenderer::new(360, 220);
    let mapper = DefaultInputMapper;

    assert!(app.render(&state, &mut renderer).is_ok());
    // Side cards trigger translucent blended drawing via push_opacity
    assert!(renderer.blend_draws + renderer.pixel_draws + renderer.rect_fills > 0);

    // Clicking the Button inside the centered card triggers the real child callback
    let _ = app.handle_raw_input(
        &mut state,
        RawInput::Touch {
            pos: Point::new(180, 40),
            state: TouchState::Down,
        },
        &mapper,
    );
    let _ = app.handle_raw_input(
        &mut state,
        RawInput::Touch {
            pos: Point::new(180, 40),
            state: TouchState::Up,
        },
        &mapper,
    );
    assert!(state.clicked);

    // Scroll wheel switches to card 2 and advances snap animation
    let _ = app.handle_raw_input(&mut state, RawInput::Wheel { delta_y: 1 }, &mapper);
    assert_eq!(state.active, 1);
    assert!(app.tick(50));
    assert!(app.tick(300));
    assert!(!app.tick(50));
}

#[test]
fn test_text_overflow_wrap_ellipsis_and_marquee() {
    let fonts = BuiltinFont;
    let theme = Theme::light();
    let ctx = LayoutCtx {
        theme: &theme,
        inherited: InheritedStyle::root(),
        fonts: &fonts,
    };

    // 1. Multi-line auto-wrap: 20 ASCII chars (160px) in 64px width should wrap into multiple lines with height > single-line 8px
    let wrap_label = Label::new("Hello World EasyUI 2026").wrap().line_spacing(2);
    let sz = <Label<'_> as Widget<(), ()>>::measure(&wrap_label, &(), Size::new(64, 200), &ctx);
    assert!(sz.width <= 64);
    assert!(sz.height >= 26); // At least 3 lines * 8 + 2 * 2

    // 2. Ellipsis truncation & Marquee scrolling rendering and tick advancement
    let state = ();
    let root = Column::new().gap(4.px()).children((
        Label::new("A very long title that needs ellipsis truncation")
            .width(80.px())
            .ellipsis(),
        Label::new("This is a scrolling marquee message for small screens")
            .width(60.px())
            .marquee()
            .marquee_speed(50),
        wrap_label.width(64.px()),
    ));

    let mut app = App::new(root, theme);
    let mut renderer = MockRenderer::new(120, 120);
    assert!(app.render::<(), (), _>(&state, &mut renderer).is_ok());
    assert!(renderer.pixel_draws > 0);

    // Marquee pauses on the initial frame (800ms); after the pause period, tick returns true and begins smooth scrolling
    assert!(!app.tick::<(), ()>(400));
    assert!(!app.tick::<(), ()>(400));
    assert!(app.tick::<(), ()>(40));
}

#[test]
fn test_dirty_region_merging_and_app_render_dirty() {
    // 1. Verify DirtyRegion overlap merging and viewport clipping
    let mut dr = DirtyRegion::<4>::new();
    assert!(!dr.is_dirty());
    dr.mark_rect(Rect::new(10, 10, 20, 20));
    dr.mark_rect(Rect::new(25, 15, 20, 20)); // Intersects the first rect; should merge automatically
    assert_eq!(dr.resolve(Size::new(200, 200)).len(), 1);
    assert_eq!(dr.as_slice().first().copied(), Some(Rect::new(10, 10, 35, 25)));

    // Disjoint non-adjacent regions remain separate
    dr.mark_rect(Rect::new(100, 100, 30, 20));
    assert_eq!(dr.resolve(Size::new(200, 200)).len(), 2);
    assert_eq!(
        dr.bounding_box(Size::new(200, 200)),
        Rect::new(10, 10, 120, 110)
    );

    // 2. Verify App::render_dirty partial redraw and clean-frame skip
    let state = ();
    let root = Column::new().children((Label::new("Dirty Rect Test"),));
    let mut app = App::new(root, Theme::light());
    let mut renderer = MockRenderer::new(200, 100);

    // Initial frame marks full screen dirty
    let first = app.render_dirty::<(), (), _>(&state, &mut renderer);
    assert!(first.is_ok());
    assert!(!app.is_dirty());

    // Skips rendering when clean, zero draw calls
    let prev_fills = renderer.rect_fills;
    let empty = app.render_dirty::<(), (), _>(&state, &mut renderer);
    assert!(matches!(empty, Ok(r) if !r.is_dirty()));
    assert_eq!(renderer.rect_fills, prev_fills);

    // Marks only a local 30x20 region dirty; render_dirty redraws only that region and returns it
    app.invalidate_rect(Rect::new(10, 10, 30, 20));
    let Ok(flushed) = app.render_dirty::<(), (), _>(&state, &mut renderer);
    assert_eq!(
        flushed.bounding_box(Size::new(200, 100)),
        Rect::new(10, 10, 30, 20)
    );
}

#[test]
fn test_lazy_router_define_pages_focus_restore_and_ram_reuse() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum LazyRoute {
        Home,
        Sub,
    }

    struct LazyState {
        nav: NavStack<LazyRoute, 4>,
        toggled: bool,
        entered_sub: bool,
    }

    type HomePage = Flex<(Button<'static, LazyState, ()>, Button<'static, LazyState, ()>)>;
    type SubPage = Flex<(Checkbox<'static, LazyState, ()>,)>;

    easy_ui_core::define_pages!(ActiveLazyPage<LazyState, ()> {
        Home(HomePage),
        Sub(SubPage),
    });

    // Verify enum size equals max(single page) rather than their sum (at least less than the sum of both pages)
    assert!(
        core::mem::size_of::<ActiveLazyPage>()
            < core::mem::size_of::<HomePage>() + core::mem::size_of::<SubPage>()
    );

    fn build_page(route: LazyRoute) -> ActiveLazyPage {
        match route {
            LazyRoute::Home => ActiveLazyPage::Home(Column::new().children((
                Button::new("Dummy"),
                Button::new("GoSub").on_click_state(|s: &mut LazyState| {
                    s.entered_sub = true;
                    let _ = s.nav.push(LazyRoute::Sub);
                }),
            ))),
            LazyRoute::Sub => ActiveLazyPage::Sub(Column::new().children((
                Checkbox::new("Flag", |s: &LazyState| s.toggled)
                    .on_toggle_state(|s, v| s.toggled = v),
            ))),
        }
    }

    let mut state = LazyState {
        nav: NavStack::new(LazyRoute::Home),
        toggled: false,
        entered_sub: false,
    };

    let router = LazyRouter::<LazyState, LazyRoute, ActiveLazyPage, 4>::new(
        |s| s.nav.snapshot(),
        build_page,
    );
    let mut app = App::new(router, Theme::light());
    let mut renderer = MockRenderer::new(200, 140);
    let mapper = DefaultInputMapper;

    let enc_next = RawInput::Encoder {
        delta: 1,
        pressed: false,
    };
    let enc_confirm = RawInput::Encoder {
        delta: 0,
        pressed: true,
    };

    // 1. Render home page and move focus to the 2nd button (slot 1)
    assert!(app.render(&state, &mut renderer).is_ok());
    let _ = app.handle_raw_input(&mut state, enc_next, &mapper);
    assert!(app.render(&state, &mut renderer).is_ok());

    // 2. Push sub page -> rebuild sub page and reset focus to 0 -> confirm Checkbox to mutate AppState
    let _ = app.handle_raw_input(&mut state, enc_confirm, &mapper);
    assert_eq!(state.nav.current(), LazyRoute::Sub);
    assert!(app.render(&state, &mut renderer).is_ok());
    let _ = app.handle_raw_input(&mut state, enc_confirm, &mapper);
    assert!(state.toggled);

    // 3. Pop back to home page -> focus restores to slot 1 and AppState data remains intact
    state.entered_sub = false;
    assert!(state.nav.pop());
    assert!(app.render(&state, &mut renderer).is_ok());
    let _ = app.handle_raw_input(&mut state, enc_confirm, &mapper);
    assert!(state.entered_sub);
    assert!(state.toggled);
}

#[test]
fn test_draw_circle_four_quadrant_symmetry() {
    struct QuadrantRecorder {
        cx: i32,
        cy: i32,
        tl: u32,
        tr: u32,
        bl: u32,
        br: u32,
    }

    impl QuadrantRecorder {
        fn record(&mut self, p: Point) {
            match (p.x < self.cx, p.y < self.cy) {
                (true, true) => self.tl += 1,
                (false, true) => self.tr += 1,
                (true, false) => self.bl += 1,
                (false, false) => self.br += 1,
            }
        }
    }

    impl Renderer for QuadrantRecorder {
        type Error = core::convert::Infallible;

        fn viewport(&self) -> Size {
            Size::new(64, 64)
        }

        fn fill_rect(&mut self, rect: Rect, _color: Color) -> Result<(), Self::Error> {
            for y in rect.top()..rect.bottom() {
                for x in rect.left()..rect.right() {
                    self.record(Point::new(x, y));
                }
            }
            Ok(())
        }

        fn draw_pixel(&mut self, point: Point, _color: Color) -> Result<(), Self::Error> {
            self.record(point);
            Ok(())
        }

        fn blend_pixel(
            &mut self,
            point: Point,
            _color: Color,
            alpha: u8,
        ) -> Result<(), Self::Error> {
            if alpha > 0 {
                self.record(point);
            }
            Ok(())
        }
    }

    let mut rec = QuadrantRecorder {
        cx: 32,
        cy: 32,
        tl: 0,
        tr: 0,
        bl: 0,
        br: 0,
    };
    let Ok(()) = rec.draw_circle(Point::new(32, 32), 10, Some(Color::WHITE), None);

    assert!(rec.tl > 50);
    assert_eq!(rec.tl, rec.tr);
    assert_eq!(rec.tl, rec.bl);
    assert_eq!(rec.tl, rec.br);
}

#[test]
fn test_nested_router_does_not_steal_focus_from_parent_tabs() {
    struct TabRouterState {
        tab: usize,
        header_clicked: bool,
    }
    let mut state = TabRouterState {
        tab: 0,
        header_clicked: false,
    };

    let tabs_labels: &[&str] = &["Tab0", "Tab1"];
    let router = Router::with_depth(|s: &TabRouterState| (s.tab, 1))
        .page(0, Button::<TabRouterState, ()>::new("Page0Btn"))
        .page(1, Button::<TabRouterState, ()>::new("Page1Btn"));

    // Slot 0 = Header Button, Slot 1 = Tabs, Slot 2 = Router active page button
    let root = Column::new().children((
        Button::<TabRouterState, ()>::new("Theme")
            .on_click_state(|s| s.header_clicked = true),
        Tabs::new(tabs_labels, |s: &TabRouterState| s.tab)
            .on_change_state(|s, idx| s.tab = idx),
        router,
    ));

    let mut app = App::new(root, Theme::dark());
    let mut renderer = MockRenderer::new(240, 160);
    let mapper = DefaultInputMapper;

    let enc_next = RawInput::Encoder {
        delta: 1,
        pressed: false,
    };
    let enc_confirm = RawInput::Encoder {
        delta: 0,
        pressed: true,
    };

    // Initial render -> focus starts at slot 0 ("Theme")
    assert!(app.render(&state, &mut renderer).is_ok());

    // Move focus to slot 1 ("Tabs"), enter edit mode, switch to Tab1
    let _ = app.handle_raw_input(&mut state, enc_next, &mapper);
    let _ = app.handle_raw_input(&mut state, enc_confirm, &mapper); // enter Tabs edit
    let _ = app.handle_raw_input(&mut state, enc_next, &mapper); // switch to Tab1
    assert_eq!(state.tab, 1);

    // Render after route switch: Router MUST NOT steal focus back to slot 0 ("Theme")
    assert!(app.render(&state, &mut renderer).is_ok());

    // Confirm again should exit Tabs edit mode, NOT click "Theme" button!
    let _ = app.handle_raw_input(&mut state, enc_confirm, &mapper);
    assert!(!state.header_clicked);
}

#[test]
fn test_tabs_edit_adjust_does_not_leak_to_carousel_and_tab_view_works() {
    struct State {
        tab: usize,
        carousel_idx: usize,
        tab1_clicked: bool,
    }
    let mut state = State {
        tab: 0,
        carousel_idx: 0,
        tab1_clicked: false,
    };

    // 1. TabView with Carousel on tab 1: rotating encoder while editing TabView bar
    // must switch tabs cleanly WITHOUT triggering Carousel adjustment!
    let root = TabView::<State, ()>::new(|s| s.tab)
        .on_change_state(|s, idx| s.tab = idx)
        .tab("Overview", Label::new("Overview Content"))
        .tab(
            "Modes",
            Carousel::<State, (), _>::new()
                .height(140.px())
                .on_change_state(|s, idx| s.carousel_idx = idx)
                .children((
                    Button::<State, ()>::new("Card0").on_click_state(|s| s.tab1_clicked = true),
                    Label::new("Card1"),
                    Label::new("Card2"),
                )),
        );

    let mut app = App::new(root, Theme::dark());
    let mut renderer = MockRenderer::new(320, 220);
    let mapper = DefaultInputMapper;

    let enc_next = RawInput::Encoder {
        delta: 1,
        pressed: false,
    };
    let enc_confirm = RawInput::Encoder {
        delta: 0,
        pressed: true,
    };

    assert!(app.render(&state, &mut renderer).is_ok());

    // Focus is on TabView bar (slot 0); enter edit mode and rotate to switch to tab 1 ("Modes")
    let _ = app.handle_raw_input(&mut state, enc_confirm, &mapper);
    let _ = app.handle_raw_input(&mut state, enc_next, &mapper);
    assert_eq!(state.tab, 1);
    // Carousel inside tab 1 MUST still be at index 0 (no event leakage!)
    assert_eq!(state.carousel_idx, 0);

    // Rotate again while still editing TabView bar -> wraps back to tab 0, Carousel stays 0
    let _ = app.handle_raw_input(&mut state, enc_next, &mapper);
    assert_eq!(state.tab, 0);
    assert_eq!(state.carousel_idx, 0);
}

#[test]
fn test_bottom_nav_standalone_and_bottom_nav_view() {
    struct NavState {
        tab: usize,
        home_clicks: u32,
    }
    let mut state = NavState {
        tab: 0,
        home_clicks: 0,
    };

    // 1. All-in-one BottomNavView with icon + badge + touch & encoder navigation
    const ICON_DATA: [u8; 16] = [255; 16];
    const ICON: ImageData<'static> = ImageData::from_alpha8(4, 4, &ICON_DATA);

    let root = BottomNavView::<NavState, ()>::new(|s| s.tab)
        .on_change_state(|s, idx| s.tab = idx)
        .item(
            "Home",
            Some(ICON),
            Button::<NavState, ()>::new("Action").on_click_state(|s| s.home_clicks += 1),
        )
        .entry(
            BottomNavItem::new("Alerts").icon(ICON).badge(true),
            Label::new("Alerts Page"),
        )
        .item("Settings", None, Label::new("Settings Page"));

    let mut app = App::new(root, Theme::light());
    let mut renderer = MockRenderer::new(300, 240);
    let mapper = DefaultInputMapper;
    assert!(app.render(&state, &mut renderer).is_ok());

    // Click the 2nd item ("Alerts") in the bottom bar (bottom ~50px, middle x=150)
    let _ = app.handle_raw_input(
        &mut state,
        RawInput::Touch {
            pos: Point::new(150, 220),
            state: TouchState::Down,
        },
        &mapper,
    );
    let _ = app.handle_raw_input(
        &mut state,
        RawInput::Touch {
            pos: Point::new(150, 220),
            state: TouchState::Up,
        },
        &mapper,
    );
    assert_eq!(state.tab, 1);

    // 2. Standalone BottomNav (decoupled mode for pairing with Router / LazyRouter)
    const ITEMS: &[BottomNavItem<'static>] = &[
        BottomNavItem::new("Home").icon(ICON),
        BottomNavItem::new("Profile").badge(true),
    ];
    let mut standalone_tab = 0usize;
    let bar = BottomNav::<usize, ()>::new(ITEMS, |s| *s).on_change_state(|s, idx| *s = idx);
    let mut app2 = App::new(bar, Theme::dark());
    let mut renderer2 = MockRenderer::new(240, 56);
    assert!(app2.render(&standalone_tab, &mut renderer2).is_ok());

    // Encoder: confirm enters edit mode, +1 switches to "Profile" (1)
    let _ = app2.handle_raw_input(
        &mut standalone_tab,
        RawInput::Encoder {
            delta: 0,
            pressed: true,
        },
        &mapper,
    );
    let _ = app2.handle_raw_input(
        &mut standalone_tab,
        RawInput::Encoder {
            delta: 1,
            pressed: false,
        },
        &mapper,
    );
    assert_eq!(standalone_tab, 1);
}

#[test]
fn test_tab_view_flex_grow_enables_vertical_scroll_into_view() {
    struct ScrollState {
        tab: usize,
    }
    let mut state = ScrollState { tab: 0 };

    let content = Column::new()
        .overflow(Overflow::Auto(Axis::Vertical))
        .gap(8.px())
        .children((
            Button::<ScrollState, ()>::new("TopBtn").height(80.px()),
            Button::<ScrollState, ()>::new("MidBtn").height(80.px()),
            Button::<ScrollState, ()>::new("BottomBtn").height(80.px()),
        ));

    let root = Column::new()
        .padding(Edges::all(6))
        .gap(6.px())
        .cross_align(CrossAlign::Stretch)
        .children((
            Label::new("Header").height(20.px()),
            TabView::new(|s: &ScrollState| s.tab)
                .height(0.px())
                .flex_grow(1)
                .tab("Home", content),
        ));

    let mut app = App::new(root, Theme::dark());
    let mut renderer = MockRenderer::new(240, 200);
    let mapper = DefaultInputMapper;

    // Render initial frame (viewport for content is ~140px < 256px total -> scrollable)
    assert!(app.render(&state, &mut renderer).is_ok());

    // Move focus: slot 0 (TabView bar) -> slot 1 (TopBtn) -> slot 2 (MidBtn) -> slot 3 (BottomBtn)
    let next = RawInput::Encoder {
        delta: 1,
        pressed: false,
    };
    let _ = app.handle_raw_input(&mut state, next, &mapper);
    let _ = app.handle_raw_input(&mut state, next, &mapper);
    let _ = app.handle_raw_input(&mut state, next, &mapper);

    // Rendering with focus on BottomBtn must trigger smooth scroll-into-view animation!
    assert!(app.render(&state, &mut renderer).is_ok());
    assert!(app.tick(16));
}

#[test]
fn test_chart_sparkline_spinner_and_page_transition() {
    struct DashState {
        samples: [i32; 6],
        nav: NavStack<u8, 4>,
    }
    let mut state = DashState {
        samples: [10, 35, 22, 60, 48, 85],
        nav: NavStack::new(0),
    };

    let page0 = Column::new().gap(4.px()).children((
        Chart::new(|s: &DashState| &s.samples)
            .range(0, 100)
            .show_dots(true)
            .height(60.px()),
        Sparkline::new(|s: &DashState| &s.samples).height(24.px()),
        Spinner::new().size(24.px(), 24.px()),
    ));
    let page1 = Label::new("Page 1");

    let router = Router::with_depth(|s: &DashState| s.nav.snapshot())
        .transition(PageTransition::SlideHorizontal)
        .page(0, page0)
        .page(1, page1);

    let mut app = App::new(router, Theme::dark());
    let mut renderer = MockRenderer::new(200, 160);

    assert!(app.render::<DashState, (), _>(&state, &mut renderer).is_ok());
    assert!(renderer.blend_draws + renderer.pixel_draws + renderer.rect_fills > 0);
    // Spinner ticks continuously
    assert!(app.tick::<DashState, ()>(16));

    // Push route 1 -> triggers SlideHorizontal page transition animation
    assert!(state.nav.push(1));
    assert!(app.render::<DashState, (), _>(&state, &mut renderer).is_ok());
    assert!(app.tick::<DashState, ()>(30));
    assert!(app.tick::<DashState, ()>(300));
}

#[test]
fn test_carousel_direct_nav_hides_focus_ring_and_settings_reaches_all_debug_controls() {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Page {
        Home,
        Launcher,
        Settings,
    }
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Msg {
        EnterLauncher,
        OpenApp(usize),
        Updated,
    }
    struct LauncherTestState {
        page: Page,
        brightness: i32,
        debug_enabled: bool,
        corner: usize,
        fps: bool,
        cpu: bool,
        mem: bool,
        dark: bool,
    }
    impl LauncherTestState {
        fn route(&self) -> (Page, usize) {
            match self.page {
                Page::Home => (Page::Home, 0),
                Page::Launcher => (Page::Launcher, 1),
                Page::Settings => (Page::Settings, 2),
            }
        }
    }

    const CORNERS: &[&str] = &["TopLeft", "TopRight", "BottomLeft", "BottomRight"];

    let home = Column::new().children((Button::new("Enter").on_click(Msg::EnterLauncher),));
    let launcher = Carousel::new()
        .height(176.px())
        .direct_nav(true)
        .on_activate(Msg::OpenApp)
        .children((Label::new("Wi-Fi"), Label::new("Settings"), Label::new("Album")));
    let settings = Column::new()
        .overflow(Overflow::Auto(Axis::Vertical))
        .gap(6.px())
        .children((
            Label::new("Brightness"),
            Slider::new(|s: &LauncherTestState| s.brightness, 10, 100)
                .step(5)
                .on_change_state(|s, v| s.brightness = v),
            Label::new("Debug"),
            Switch::new(|s: &LauncherTestState| s.debug_enabled)
                .label("Enable Debug")
                .on_toggle_state(|s, v| s.debug_enabled = v)
                .on_toggle(|_| Msg::Updated),
            Select::new(CORNERS, |s: &LauncherTestState| s.corner)
                .on_change_state(|s, i| s.corner = i),
            Switch::new(|s: &LauncherTestState| s.fps)
                .label("FPS")
                .on_toggle_state(|s, v| s.fps = v),
            Switch::new(|s: &LauncherTestState| s.cpu)
                .label("CPU")
                .on_toggle_state(|s, v| s.cpu = v),
            Switch::new(|s: &LauncherTestState| s.mem)
                .label("MEM")
                .on_toggle_state(|s, v| s.mem = v),
            Switch::new(|s: &LauncherTestState| s.dark)
                .label("Dark")
                .on_toggle_state(|s, v| s.dark = v),
        ));

    let router = Router::with_depth(LauncherTestState::route)
        .page(Page::Home, home)
        .page(Page::Launcher, launcher)
        .page(Page::Settings, settings);

    let mut state = LauncherTestState {
        page: Page::Home,
        brightness: 80,
        debug_enabled: true,
        corner: 3,
        fps: true,
        cpu: true,
        mem: true,
        dark: true,
    };
    let mut app = App::new(router, Theme::dark());
    let mut renderer = MockRenderer::new(240, 216);

    // 1. Home page: Confirm enters Launcher
    assert!(app.render(&state, &mut renderer).is_ok());
    assert_eq!(
        app.handle_event(&mut state, UiEvent::Nav(NavEvent::Confirm)),
        Some(Msg::EnterLauncher)
    );
    state.page = Page::Launcher;

    // 2. Launcher page (direct_nav Carousel): focus ring disappears completely,
    //    Next slides directly to Settings (idx 1), Confirm opens Settings without edit mode!
    assert!(app.render(&state, &mut renderer).is_ok());
    assert_eq!(app.handle_event(&mut state, UiEvent::Nav(NavEvent::Next)), None);
    let _ = app.tick::<LauncherTestState, Msg>(300);
    assert_eq!(
        app.handle_event(&mut state, UiEvent::Nav(NavEvent::Confirm)),
        Some(Msg::OpenApp(1))
    );
    state.page = Page::Settings;

    // 3. Settings page: focus cleanly visits Slider (0) -> Enable Debug (1) -> Corner (2) -> FPS (3) -> CPU (4) -> MEM (5) -> Dark (6)
    assert!(app.render(&state, &mut renderer).is_ok());
    // Step from Slider (0) to Enable Debug (1) and toggle it
    app.handle_event(&mut state, UiEvent::Nav(NavEvent::Next));
    assert_eq!(
        app.handle_event(&mut state, UiEvent::Nav(NavEvent::Confirm)),
        Some(Msg::Updated)
    );
    assert!(!state.debug_enabled);

    // Step past Corner (2) to FPS (3), CPU (4), MEM (5), Dark (6) and toggle each
    app.handle_event(&mut state, UiEvent::Nav(NavEvent::Next)); // 2: Corner
    app.handle_event(&mut state, UiEvent::Nav(NavEvent::Next)); // 3: FPS
    app.handle_event(&mut state, UiEvent::Nav(NavEvent::Confirm));
    assert!(!state.fps);

    app.handle_event(&mut state, UiEvent::Nav(NavEvent::Next)); // 4: CPU
    app.handle_event(&mut state, UiEvent::Nav(NavEvent::Confirm));
    assert!(!state.cpu);

    app.handle_event(&mut state, UiEvent::Nav(NavEvent::Next)); // 5: MEM
    app.handle_event(&mut state, UiEvent::Nav(NavEvent::Confirm));
    assert!(!state.mem);

    app.handle_event(&mut state, UiEvent::Nav(NavEvent::Next)); // 6: Dark
    app.handle_event(&mut state, UiEvent::Nav(NavEvent::Confirm));
    assert!(!state.dark);
}

#[test]
fn test_render_band_preserves_focus_cursor_across_culled_upper_widgets() {
    use core::cell::RefCell;
    use std::rc::Rc;

    struct ProbeWidget {
        seen_slots: Rc<RefCell<Vec<usize>>>,
        style: Style,
    }
    impl ProbeWidget {
        fn new(seen_slots: Rc<RefCell<Vec<usize>>>) -> Self {
            Self {
                seen_slots,
                style: Style::new(),
            }
        }
    }
    impl Styled for ProbeWidget {
        fn style_mut(&mut self) -> &mut Style {
            &mut self.style
        }
        fn style_ref(&self) -> &Style {
            &self.style
        }
    }
    impl Widget<(), ()> for ProbeWidget {
        fn widget_style(&self) -> &Style {
            &self.style
        }
        fn measure(&self, _state: &(), _available: Size, _ctx: &LayoutCtx<'_>) -> Size {
            Size::new(200, 120)
        }
        fn focus_count(&self, _state: &()) -> usize {
            2
        }
        fn render<R: Renderer>(
            &mut self,
            _state: &(),
            rect: Rect,
            ctx: &mut RenderCtx<'_, '_, R>,
        ) -> Result<(), R::Error> {
            self.seen_slots.borrow_mut().push(ctx.focus_cursor);
            let _ = ctx.next_focus_slot(rect);
            let _ = ctx.next_focus_slot(rect);
            Ok(())
        }
    }

    let seen = Rc::new(RefCell::new(Vec::new()));
    // Top row has 3 focusable widgets (slots 0, 1, 2) at y=0..30; ProbeWidget starts below at y=60..180
    let top_row = Row::new().height(30.px()).children((
        Button::new("A"),
        Button::new("B"),
        Button::new("C"),
    ));
    let spacer = Label::new("spacer").height(30.px());
    let probe = ProbeWidget::new(Rc::clone(&seen));
    let root = Column::new().children((top_row, spacer, probe));

    let mut app = App::new(root, Theme::dark());
    let mut renderer = MockRenderer::new(240, 240);

    // Render 8 horizontal bands of 30px (simulating STM32F407 Ping-Pong DMA strips)
    for band in 0..8u32 {
        let y = (band * 30) as i32;
        let band_rect = Rect::new(0, y, 240, 30);
        assert!(app.render_band(&(), &mut renderer, band_rect, band == 7).is_ok());
    }

    // On EVERY band where ProbeWidget rendered (band 0 + bands intersecting y=60..180),
    // its starting `focus_cursor` MUST be 3 (never 0 when `top_row` is culled!).
    let slots = seen.borrow();
    assert!(slots.len() >= 4, "expected probe to render on multiple bands, got {:?}", *slots);
    assert!(
        slots.iter().all(|&s| s == 3),
        "expected all band focus_cursors == 3, got {:?}",
        *slots
    );
}


#[test]
fn test_style_size_budget_and_flash_static_style_ref() {
    use core::mem::size_of;

    // Hard RAM footprint redlines for embedded targets
    assert!(
        size_of::<Style>() <= 64,
        "Style grew beyond 64 bytes: {}",
        size_of::<Style>()
    );
    assert!(
        size_of::<LayoutStyle>() <= 8,
        "LayoutStyle grew beyond 8 bytes: {}",
        size_of::<LayoutStyle>()
    );
    assert!(
        size_of::<InheritedStyle>() <= 16,
        "InheritedStyle grew beyond 16 bytes: {}",
        size_of::<InheritedStyle>()
    );

    // Flash-resident &'static Style must be significantly smaller than inline Style
    assert!(size_of::<Label<'static, &'static Style>>() < size_of::<Label<'static>>());
    assert!(
        size_of::<Button<'static, (), (), &'static Style>>() < size_of::<Button<'static, (), ()>>()
    );

    const STATIC_LABEL_STYLE: Style = Style::new()
        .bg_token(ColorToken::SurfaceAlt)
        .text_color(ColorValue::Token(ColorToken::Success))
        .padding(Edges::all(4));
    const STATIC_BTN_STYLE: Style = Style::new()
        .bg_token(ColorToken::Primary)
        .text_color(ColorValue::Token(ColorToken::OnPrimary))
        .radius(6)
        .padding(Edges::xy(10, 6));
    const BTN_STATES: StateStyles = StateStyles::new()
        .focused(VisualOverride::new().bg(ColorValue::Token(ColorToken::Warning)))
        .pressed(VisualOverride::new().bg(ColorValue::Token(ColorToken::Danger)))
        .disabled(VisualOverride::new().bg(ColorValue::Token(ColorToken::SurfaceAlt)));

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Msg {
        Clicked,
    }

    let ui = Column::new()
        .gap(4.px())
        .children((
            Label::new_static("StaticLabel", &STATIC_LABEL_STYLE),
            Button::new_static("StaticBtn", &STATIC_BTN_STYLE)
                .state_styles(&BTN_STATES)
                .on_click(Msg::Clicked),
        ));

    let mut state = ();
    let mut app = App::new(ui, Theme::dark());
    let mut renderer = MockRenderer::new(160, 80);
    assert!(app.render(&state, &mut renderer).is_ok());
    assert_eq!(
        app.handle_event(&mut state, UiEvent::Nav(NavEvent::Confirm)),
        Some(Msg::Clicked)
    );
}

#[test]
fn test_semantic_tokens_style_merge_gradient_and_border_sides() {
    let light = Theme::light();
    let dark = Theme::dark();
    let mono = Theme::mono();

    // Verify new semantic tokens resolve distinctly on color themes and cleanly on mono
    assert_ne!(light.color(ColorToken::Success), light.color(ColorToken::Danger));
    assert_ne!(dark.color(ColorToken::Warning), dark.color(ColorToken::SurfaceAlt));
    assert_eq!(mono.color(ColorToken::Success), Color::WHITE);

    // Style::merge composes const presets without clobbering unset fields
    const BASE: Style = Style::new()
        .bg_token(ColorToken::Surface)
        .radius(8)
        .padding(Edges::all(6));
    const OVERRIDE: Style = Style::new()
        .border_bottom(2, ColorValue::Token(ColorToken::Danger))
        .text_align(TextAlign::End);
    const MERGED: Style = BASE.merge(OVERRIDE);

    assert_eq!(MERGED.bg, Some(Background::Solid(ColorValue::Token(ColorToken::Surface))));
    assert_eq!(MERGED.radius, 8);
    assert_eq!(MERGED.padding, Edges::all(6));
    assert_eq!(
        MERGED.border,
        Some(Border::with_sides(2, ColorValue::Token(ColorToken::Danger), BorderSides::BOTTOM))
    );
    assert_eq!(MERGED.text_align, Some(TextAlign::End));

    // Render vertical gradient rounded rect and single-side bottom border
    let ui = Column::new()
        .width(Length::Fill)
        .height(Length::Fill)
        .gap(4.px())
        .children((
            Container::empty()
                .size(80.px(), 30.px())
                .radius(6)
                .bg_gradient(
                    Color::rgb(0, 0, 0),
                    Color::rgb(255, 255, 255),
                    GradientDir::Vertical,
                ),
            Container::empty()
                .size(80.px(), 20.px())
                .border_bottom(2, ColorToken::Danger),
        ));
    struct PixelCanvas {
        w: u32,
        h: u32,
        pixels: Vec<Color>,
    }
    impl PixelCanvas {
        fn new(w: u32, h: u32) -> Self {
            Self {
                w,
                h,
                pixels: vec![Color::BLACK; (w as usize).saturating_mul(h as usize)],
            }
        }
        fn pixel_at(&self, x: u32, y: u32) -> Color {
            self.pixels
                .get((y as usize).saturating_mul(self.w as usize).saturating_add(x as usize))
                .copied()
                .unwrap_or(Color::BLACK)
        }
    }
    impl Renderer for PixelCanvas {
        type Error = Infallible;
        fn viewport(&self) -> Size {
            Size::new(self.w, self.h)
        }
        fn draw_pixel(&mut self, pos: Point, color: Color) -> Result<(), Self::Error> {
            if pos.x >= 0 && pos.y >= 0 && (pos.x as u32) < self.w && (pos.y as u32) < self.h {
                let idx = (pos.y as usize)
                    .saturating_mul(self.w as usize)
                    .saturating_add(pos.x as usize);
                if let Some(p) = self.pixels.get_mut(idx) {
                    *p = color;
                }
            }
            Ok(())
        }
        fn fill_rect(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
            let vis = rect.intersect(Rect::new(0, 0, self.w, self.h));
            for y in vis.top()..vis.bottom() {
                for x in vis.left()..vis.right() {
                    let _ = self.draw_pixel(Point::new(x, y), color);
                }
            }
            Ok(())
        }
    }

    let mut app = App::new(ui, Theme::dark());
    let mut renderer = PixelCanvas::new(100, 80);
    assert!(app.render::<(), (), _>(&(), &mut renderer).is_ok());

    // Gradient top pixel should be darker than gradient bottom pixel
    let top_px = renderer.pixel_at(40, 2);
    let bot_px = renderer.pixel_at(40, 27);
    assert!(bot_px.r > top_px.r);

    // Bottom border should draw at y=52..54 (30 + 4 + 18..20) and NOT at top edge y=34
    let danger = Theme::dark().color(ColorToken::Danger);
    assert_eq!(renderer.pixel_at(40, 52), danger);
    assert_ne!(renderer.pixel_at(40, 34), danger);
}

#[test]
fn test_visibility_anchor_text_align_and_flex_extensions() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Msg {
        A,
        B,
        C,
    }

    // 1. Visibility::Hidden keeps layout slot, Visibility::Gone collapses layout slot; both skip focus
    let ui_vis = Column::new().children((
        Button::new("VisibleA").height(20.px()).on_click(Msg::A),
        Button::new("HiddenB")
            .height(20.px())
            .visibility(Visibility::Hidden)
            .on_click(Msg::B),
        Button::new("GoneC")
            .height(20.px())
            .visibility(Visibility::Gone)
            .on_click(Msg::C),
    ));
    let theme = Theme::dark();
    let fonts = BuiltinFont;
    let lctx = LayoutCtx {
        theme: &theme,
        inherited: InheritedStyle::root(),
        fonts: &fonts,
    };
    let measured = ui_vis.measure(&(), Size::new(120, 120), &lctx);
    // 20 (VisibleA) + 20 (HiddenB) + 0 (GoneC) = 40
    assert_eq!(measured.height, 40);
    assert_eq!(ui_vis.focus_count(&()), 1);

    // 2. Anchored absolute positioning (BottomRight + offset) + TextAlign::End + SpaceEvenly + align_self
    let ui_layout = Column::new()
        .width(Length::Fill)
        .height(Length::Fill)
        .main_align(MainAlign::SpaceEvenly)
        .cross_align(CrossAlign::Start)
        .children((
            Label::new("Right")
                .width(100.px())
                .height(16.px())
                .text_align(TextAlign::End),
            Container::empty()
                .size(20.px(), 10.px())
                .bg(ColorToken::Success)
                .align_self(CrossAlign::End),
            Container::empty()
                .size(10.px(), 10.px())
                .bg(ColorToken::Warning)
                .absolute_anchored(Anchor::BottomRight, -2, -2),
        ));
    struct LayoutCanvas {
        w: u32,
        h: u32,
        pixels: Vec<Color>,
    }
    impl LayoutCanvas {
        fn new(w: u32, h: u32) -> Self {
            Self {
                w,
                h,
                pixels: vec![Color::BLACK; (w as usize).saturating_mul(h as usize)],
            }
        }
        fn pixel_at(&self, x: u32, y: u32) -> Color {
            self.pixels
                .get((y as usize).saturating_mul(self.w as usize).saturating_add(x as usize))
                .copied()
                .unwrap_or(Color::BLACK)
        }
    }
    impl Renderer for LayoutCanvas {
        type Error = Infallible;
        fn viewport(&self) -> Size {
            Size::new(self.w, self.h)
        }
        fn draw_pixel(&mut self, pos: Point, color: Color) -> Result<(), Self::Error> {
            if pos.x >= 0 && pos.y >= 0 && (pos.x as u32) < self.w && (pos.y as u32) < self.h {
                let idx = (pos.y as usize)
                    .saturating_mul(self.w as usize)
                    .saturating_add(pos.x as usize);
                if let Some(p) = self.pixels.get_mut(idx) {
                    *p = color;
                }
            }
            Ok(())
        }
        fn fill_rect(&mut self, rect: Rect, color: Color) -> Result<(), Self::Error> {
            let vis = rect.intersect(Rect::new(0, 0, self.w, self.h));
            for y in vis.top()..vis.bottom() {
                for x in vis.left()..vis.right() {
                    let _ = self.draw_pixel(Point::new(x, y), color);
                }
            }
            Ok(())
        }
    }

    let mut app = App::new(ui_layout, Theme::dark());
    let mut renderer = LayoutCanvas::new(100, 60);
    assert!(app.render::<(), (), _>(&(), &mut renderer).is_ok());

    // BottomRight anchored 10x10 box with (-2, -2) offset sits at (88..98, 48..58)
    let warn = Theme::dark().color(ColorToken::Warning);
    assert_eq!(renderer.pixel_at(92, 52), warn);
    // align_self(CrossAlign::End) places 20x10 green box at x = 80..100
    let ok_col = Theme::dark().color(ColorToken::Success);
    let mut found_right_green = false;
    for y in 0..60 {
        if renderer.pixel_at(90, y) == ok_col {
            found_right_green = true;
            break;
        }
    }
    assert!(found_right_green);
}


#[test]
fn test_batch_static_style_across_widgets_shrinks_ram() {
    use core::mem::{size_of, size_of_val};

    const S: Style = Style::new()
        .bg_token(ColorToken::Surface)
        .padding(Edges::all(4))
        .radius(6);

    assert!(size_of_val(&Column::new().static_style(&S)) < size_of_val(&Column::new()));
    assert!(size_of::<Switch<'static, (), (), &'static Style>>() < size_of::<Switch<'static, (), ()>>());
    assert!(size_of::<Slider<(), (), &'static Style>>() < size_of::<Slider<(), ()>>());
    assert!(size_of::<ProgressBar<(), &'static Style>>() < size_of::<ProgressBar<()>>());
    assert!(size_of::<RingGauge<'static, (), &'static Style>>() < size_of::<RingGauge<'static, ()>>());
    assert!(size_of::<Divider<&'static Style>>() < size_of::<Divider>());
    assert!(size_of::<Spinner<&'static Style>>() < size_of::<Spinner>());

    struct MiniState {
        on: bool,
        val: i32,
        pct: u32,
    }
    let state = MiniState {
        on: true,
        val: 50,
        pct: 75,
    };

    let inline_tree = Column::new().gap(4.px()).children((
        Label::new("A"),
        Switch::<MiniState, ()>::new(|s: &MiniState| s.on),
        Slider::<MiniState, ()>::new(|s: &MiniState| s.val, 0, 100),
        ProgressBar::new(|s: &MiniState| s.pct, 100),
        Divider::horizontal(),
    ));
    let static_tree = Column::new().static_style(&S).gap(4.px()).children((
        Label::new("A").static_style(&S),
        Switch::new(|s: &MiniState| s.on).static_style(&S),
        Slider::new(|s: &MiniState| s.val, 0, 100).static_style(&S),
        ProgressBar::new(|s: &MiniState| s.pct, 100).static_style(&S),
        Divider::horizontal().static_style(&S),
    ));

    // Entire static-styled subtree must use significantly less RAM than inline-styled subtree
    assert!(size_of_val(&static_tree) + 200 < size_of_val(&inline_tree));

    let mut app = App::new(static_tree, Theme::dark());
    let mut renderer = MockRenderer::new(200, 120);
    assert!(app.render::<MiniState, (), _>(&state, &mut renderer).is_ok());
}


#[test]
fn test_carousel_infinite_loop_and_global_key_hold_repeat() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Msg {
        Card(usize),
        Btn(usize),
    }

    // 1. Carousel wraps seamlessly 0 -> 1 -> 2 -> 0 and 0 -> 2 when loop_scroll is enabled (default)
    let carousel = Carousel::new()
        .direct_nav(true)
        .on_change(Msg::Card)
        .children((Label::new("Eco"), Label::new("Auto"), Label::new("Turbo")));
    let mut app = App::new(carousel, Theme::dark());
    let mut renderer = MockRenderer::new(320, 200);
    assert!(app.render(&(), &mut renderer).is_ok());

    // Step forward 3 times: 0 -> 1 -> 2 -> 0
    assert_eq!(app.handle_event(&mut (), UiEvent::Nav(NavEvent::Next)), Some(Msg::Card(1)));
    assert_eq!(app.handle_event(&mut (), UiEvent::Nav(NavEvent::Next)), Some(Msg::Card(2)));
    assert_eq!(app.handle_event(&mut (), UiEvent::Nav(NavEvent::Next)), Some(Msg::Card(0)));
    // Step backward from 0 wraps to 2
    assert_eq!(app.handle_event(&mut (), UiEvent::Nav(NavEvent::Prev)), Some(Msg::Card(2)));
    // Settle animation and verify active_index normalized cleanly
    for _ in 0..30 {
        let _ = app.tick::<(), Msg>(16);
    }
    assert!(app.render(&(), &mut renderer).is_ok());

    // 2. Global key-hold auto-repeat moves focus cursor continuously until KeyState::Up
    let ui = Column::new().children((
        Button::new("B0").on_click(Msg::Btn(0)),
        Button::new("B1").on_click(Msg::Btn(1)),
        Button::new("B2").on_click(Msg::Btn(2)),
        Button::new("B3").on_click(Msg::Btn(3)),
    ));
    let mut focus_app = App::new(ui, Theme::dark());
    assert!(focus_app.render(&(), &mut renderer).is_ok());
    assert_eq!(focus_app.handle_event(&mut (), UiEvent::Nav(NavEvent::Confirm)), Some(Msg::Btn(0)));

    // Press and hold Down key: initial press moves 0 -> 1
    let _ = focus_app.handle_raw_input(
        &mut (),
        RawInput::Key {
            code: DefaultKey::Down,
            state: KeyState::Down,
        },
        &DefaultInputMapper,
    );
    assert_eq!(focus_app.handle_event(&mut (), UiEvent::Nav(NavEvent::Confirm)), Some(Msg::Btn(1)));

    // Hold for 360ms (triggers first repeat: 1 -> 2), then 130ms (second repeat: 2 -> 3)
    let _ = focus_app.tick_gestures(&mut (), 360);
    let _ = focus_app.tick_gestures(&mut (), 130);
    assert_eq!(focus_app.handle_event(&mut (), UiEvent::Nav(NavEvent::Confirm)), Some(Msg::Btn(3)));

    // Release key: subsequent ticks must NOT move focus anymore
    let _ = focus_app.handle_raw_input(
        &mut (),
        RawInput::Key {
            code: DefaultKey::Down,
            state: KeyState::Up,
        },
        &DefaultInputMapper,
    );
    let _ = focus_app.tick_gestures(&mut (), 500);
    assert_eq!(focus_app.handle_event(&mut (), UiEvent::Nav(NavEvent::Confirm)), Some(Msg::Btn(3)));
}
