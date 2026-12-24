//! Built-in widget library and extensible `Widget` trait (users can implement `Widget` to build custom components).

mod bottom_nav;
mod button;
mod canvas;
mod carousel;
mod chart;
mod checkbox;
mod children;
mod divider;
mod flex;
mod grid;
mod image;
mod keyboard;
mod label;
mod list_view;
mod modal;
mod progress_bar;
mod radio;
mod ring_gauge;
mod roller;
mod select;
mod slider;
mod spin_box;
mod spinner;
mod stack;
mod switch;
mod tabs;
mod text_input;
mod toast;
pub(crate) mod traits;

pub use bottom_nav::{
    BottomNav, BottomNavEntry, BottomNavItem, BottomNavList, BottomNavView, EmptyNavPages,
};
pub use button::{Button, FocusOverrideSlot, NoFocusOverride};
pub use canvas::{Canvas, CanvasPaint, CanvasPainter};
pub use carousel::{Carousel, CarouselItems};
pub use chart::{Chart, Sparkline};
pub use checkbox::Checkbox;
pub use children::{
    CachedFlexLayout, ChildList, ChildPair, ChildSizeCache, CompactLayoutCache, EmptyChildren,
    EmptyLayoutCache, FlexCacheSlot, SizeCacheStorage,
};
pub use divider::Divider;
pub use flex::{Column, Container, Flex, Row};
pub use grid::Grid;
pub use image::{DynamicImage, Image, ImageData, ImageFit, ImageFormat};
pub use keyboard::{
    InputMode, KeyAction, KeyboardLabels, TextKbPage, VirtualKey, VirtualKeyboard,
};
pub use label::{
    DynamicLabel, DynamicMarqueeLabel, FormatLabel, Label, MarqueeLabel, MarqueeSlot,
    MarqueeState, NoMarquee, TextOverflow,
};
pub use list_view::{CustomListView, ListItemPaint, ListView};
pub use modal::{Modal, ModalBody, ModalBodySlot, NoModalBody};
pub use progress_bar::ProgressBar;
pub use radio::Radio;
pub use ring_gauge::RingGauge;
pub use roller::Roller;
pub use select::Select;
pub use slider::Slider;
pub use spin_box::SpinBox;
pub use spinner::Spinner;
pub use stack::Stack;
pub use switch::Switch;
pub use tabs::{EmptyTabs, TabEntry, TabList, TabView, Tabs};
pub use text_input::{TextBuf, TextInput};
pub use toast::{ToastItem, ToastLevel, ToastManager, ToastOverlay, ToastPolicy};
pub use traits::{FocusExt, Widget, WithFocusId};
