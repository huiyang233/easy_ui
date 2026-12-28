//! Integration tests for `easy_ui_i18n` in explicit mode (`t!(locale, key)`).

#![cfg(not(feature = "global"))]
#![forbid(unsafe_code)]

mod strings {
    easy_ui_i18n::i18n!("tests/fixtures/locales.toml");
}

use strings::{Locale, TextKey, t};

#[test]
fn explicit_mode_translates_all_locales() {
    assert_eq!(Locale::COUNT, 4);
    assert_eq!(Locale::DEFAULT, Locale::En);
    assert_eq!(Locale::ALL, &[Locale::En, Locale::Zh, Locale::Ja, Locale::Ko]);

    assert_eq!(Locale::En.code(), "en");
    assert_eq!(Locale::Zh.native_name(), "简体中文");
    assert_eq!(Locale::Ja.native_name(), "日本語");
    assert_eq!(Locale::Ko.native_name(), "한국어");

    assert_eq!(t!(Locale::En, settings), "Settings");
    assert_eq!(t!(Locale::Zh, settings), "设置");
    assert_eq!(t!(Locale::Ja, settings), "設定");
    assert_eq!(t!(Locale::Ko, settings), "설정");

    // Nested table `[wifi.title]` -> `wifi_title` / `TextKey::WifiTitle`
    assert_eq!(t!(Locale::Zh, wifi_title), "无线网络");
    assert_eq!(t!(Locale::Ko, TextKey::WifiTitle), "와이파이");

    // Missing `ja`/`ko` falls back to `meta.default` ("en")
    assert_eq!(t!(Locale::Ja, fallback_only), "Default Text");
    assert_eq!(t!(Locale::Ko, fallback_only), "Default Text");
    assert_eq!(t!(Locale::Zh, fallback_only), "默认文本");
}

#[test]
fn locale_roundtrip_and_cycle() {
    assert_eq!(Locale::from_u8(Locale::Ja as u8), Locale::Ja);
    assert_eq!(Locale::from_u8(99), Locale::DEFAULT);
    assert_eq!(Locale::from_code("ko"), Some(Locale::Ko));
    assert_eq!(Locale::from_code("unknown"), None);
    assert_eq!(Locale::Ko.next(), Locale::En);
}
