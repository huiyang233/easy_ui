//! `easy_ui_core` — zero-dependency, `no_std`, zero-`unsafe`, zero-panic, zero-copy embedded UI core.

#![no_std]
#![forbid(unsafe_code)]

pub mod anim;
pub mod app;
pub mod color;
pub mod error;
pub mod geometry;
pub mod input;
pub mod layout;
pub mod nav;
pub mod render;
pub mod style;
pub mod theme;
pub mod widget;

/// Prelude re-exporting commonly used types.
pub mod prelude {
    pub use crate::anim::{Animatable, Animated, Easing};
    pub use crate::app::{App, OverlayCorner, PerfOverlayConfig, PerfStats};
    pub use crate::color::{Color, Mono, Rgb565};
    pub use crate::error::{AssetError, BufferError, UiError};
    pub use crate::geometry::{Edges, Length, LengthExt, Percent, Point, Px, Rect, Size};
    pub use crate::input::{
        DefaultInputMapper, DefaultKey, EventResult, FocusId, FocusManager, FocusRingStyle,
        GestureConfig, InputMapper, KeyState, NavEvent, PointerEvent, RawInput, SwipeDirection,
        TouchCalibration, TouchState, UiEvent,
    };
    pub use crate::layout::{
        EditNavAction, EventCtx, FlexDirection, LayoutCtx, NoScroll, RenderCtx, ScrollSlot,
        ScrollState,
    };
    pub use crate::nav::{LazyRouter, NavStack, PageTransition, Router};
    pub use crate::render::{
        BuiltinFont, DirtyRectsIter, DirtyRegion, EufFont, EufFontFamily, EufFontTable,
        FontProvider, GrayscaleFont, GrayscaleGlyph, Renderer, RotatedRenderer, Rotation,
        TextMeasurer, render_box,
    };
    pub use crate::style::{
        Anchor, Axis, Background, Border, BorderSides, ContainerStyled, CrossAlign, FontId,
        GradientDir, InheritedStyle, LayoutStyle, MainAlign, Overflow, Position, ScrollStyled,
        StateStyles, Style, StyleRef, Styled, TextAlign, Visibility, VisualOverride,
    };
    pub use crate::theme::{ColorToken, ColorValue, Theme};
    pub use crate::widget::{
        BottomNav, BottomNavItem, BottomNavView, Button, Canvas, CanvasPaint, CanvasPainter,
        Carousel, CarouselItems, Chart, Checkbox, Column, Container, CustomListView, Divider,
        DynamicImage, DynamicLabel, DynamicMarqueeLabel, Flex, FocusExt, FormatLabel, Grid, Image,
        ImageData, ImageFit, ImageFormat, InputMode, KeyAction, KeyboardLabels, Label,
        ListItemPaint, ListView, MarqueeLabel, Modal, ModalBody, ModalBodySlot, NoModalBody,
        ProgressBar, Radio, RingGauge, Roller, Row, Select, Slider, Sparkline, SpinBox, Spinner,
        Stack, Switch, TabView, Tabs, TextBuf, TextInput, TextOverflow, ToastItem, ToastLevel,
        ToastManager, ToastOverlay, ToastPolicy, VirtualKeyboard, Widget, WithFocusId,
    };
}
