//! Compile-time SVG-baked anti-aliased `Alpha4` icon assets stored in Flash (0 bytes RAM).
//!
//! Baked automatically from `assets/icons/*.svg` via `easy_ui_image::image!` (`resvg` + `tiny-skia`).

use easy_ui_core::prelude::ImageData;
use easy_ui_image::image;

pub const ICON_ETH_HOLLOW: ImageData<'static> = image!("assets/icons/eth_hollow.svg", format = alpha4, size = (20, 20));
pub const ICON_ETH_SOLID: ImageData<'static> = image!("assets/icons/eth_solid.svg", format = alpha4, size = (20, 20));
pub const ICON_WIFI_0: ImageData<'static> = image!("assets/icons/wifi_0.svg", format = alpha4, size = (20, 20));
pub const ICON_WIFI_1: ImageData<'static> = image!("assets/icons/wifi_1.svg", format = alpha4, size = (20, 20));
pub const ICON_WIFI_2: ImageData<'static> = image!("assets/icons/wifi_2.svg", format = alpha4, size = (20, 20));
pub const ICON_WIFI_3: ImageData<'static> = image!("assets/icons/wifi_3.svg", format = alpha4, size = (20, 20));
pub const ICON_WIFI_4: ImageData<'static> = image!("assets/icons/wifi_4.svg", format = alpha4, size = (20, 20));
pub const ICON_SETTINGS: ImageData<'static> = image!("assets/icons/settings.svg", format = alpha4, size = (48, 48));
pub const ICON_ABOUT: ImageData<'static> = image!("assets/icons/about.svg", format = alpha4, size = (48, 48));
pub const ICON_CLOCK: ImageData<'static> = image!("assets/icons/clock.svg", format = alpha4, size = (48, 48));
