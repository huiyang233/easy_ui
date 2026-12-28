//! Integration tests for `easy_ui_i18n` in global atomic mode (`set_locale` + `t!(key)`).

#![cfg(feature = "global")]
#![forbid(unsafe_code)]

mod strings {
    easy_ui_i18n::i18n!("tests/fixtures/locales.toml");
}

use strings::{Locale, TextKey, current_locale, set_locale, t};

#[test]
fn global_mode_switches_locale_atomically() {
    assert_eq!(current_locale(), Locale::En);
    assert_eq!(t!(settings), "Settings");
    assert_eq!(t!(wifi_title), "Wi-Fi");

    set_locale(Locale::Zh);
    assert_eq!(current_locale(), Locale::Zh);
    assert_eq!(t!(settings), "设置");
    assert_eq!(t!(wifi_title), "无线网络");

    set_locale(Locale::Ja);
    assert_eq!(t!(settings), "設定");
    assert_eq!(t!(fallback_only), "Default Text");

    set_locale(Locale::Ko);
    assert_eq!(t!(TextKey::WifiTitle), "와이파이");

    set_locale(Locale::DEFAULT);
    assert_eq!(current_locale(), Locale::En);
}
