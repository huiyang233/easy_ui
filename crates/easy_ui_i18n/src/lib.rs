//! `easy_ui_i18n` — Compile-time TOML internationalization proc-macro for Easy UI.
//!
//! Reads a TOML translation file at compile time and generates 100% `#![no_std]`, zero-heap,
//! zero-`unsafe`, zero-panic lookup tables in Flash (`.rodata`):
//! - `Locale` enum (automatically discovered from your TOML file — supports any language)
//! - `TextKey` enum (compile-time checked keys with IDE autocomplete)
//! - `t!` macro in one of two mutually exclusive modes selected via Cargo features:
//!   - `explicit` (default): `t!(locale, key)` — pure function, zero global state
//!   - `global`: `set_locale(Locale::Zh)` + `t!(key)` — backed by `core::sync::atomic::AtomicU8`
//!
//! # Example `locales.toml`
//!
//! ```toml
//! [meta]
//! default = "en"
//! strict = false
//!
//! [meta.names]
//! en = "English"
//! zh = "简体中文"
//! ja = "日本語"
//! ko = "한국어"
//!
//! [settings]
//! en = "Settings"
//! zh = "设置"
//! ja = "設定"
//! ko = "설정"
//!
//! [wifi.title]
//! en = "Wi-Fi"
//! zh = "无线网络"
//! ja = "Wi-Fi"
//! ko = "와이파이"
//! ```

#![forbid(unsafe_code)]

#[cfg(all(feature = "explicit", feature = "global"))]
compile_error!(
    "easy_ui_i18n: features `explicit` and `global` are mutually exclusive; enable only one."
);

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use proc_macro::TokenStream;
use proc_macro2::Span;
use quote::{format_ident, quote};
use syn::{Ident, LitStr, parse_macro_input};
use toml::Value;

/// Generates zero-allocation `Locale`, `TextKey`, and `t!` from a TOML file at compile time.
///
/// The path is resolved relative to `CARGO_MANIFEST_DIR`.
///
/// - With feature `explicit` (or default): generates `t!(locale, key)`.
/// - With feature `global`: generates `set_locale(locale)`, `current_locale()`, and `t!(key)`.
#[proc_macro]
pub fn i18n(input: TokenStream) -> TokenStream {
    let path_lit = parse_macro_input!(input as LitStr);
    match expand_i18n(&path_lit) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

struct ParsedCatalog {
    locales: Vec<LocaleInfo>,
    default_idx: usize,
    entries: Vec<TextEntry>,
}

struct LocaleInfo {
    code: String,
    variant: Ident,
    native_name: String,
}

struct TextEntry {
    key_ident: Ident,
    variant: Ident,
    translations: Vec<String>,
}

fn expand_i18n(path_lit: &LitStr) -> syn::Result<proc_macro2::TokenStream> {
    let span = path_lit.span();
    let abs_path = resolve_manifest_path(&path_lit.value(), span)?;
    let raw = fs::read_to_string(&abs_path).map_err(|e| {
        syn::Error::new(
            span,
            format!("failed to read i18n TOML `{}`: {e}", abs_path.display()),
        )
    })?;

    let table: toml::Table = toml::from_str(&raw).map_err(|e| {
        syn::Error::new(
            span,
            format!("failed to parse i18n TOML `{}`: {e}", abs_path.display()),
        )
    })?;

    let catalog = parse_catalog(&table, span)?;
    let abs_path_str = abs_path.to_string_lossy().into_owned();

    let locale_variants: Vec<&Ident> = catalog.locales.iter().map(|l| &l.variant).collect();
    let locale_indices: Vec<u8> = (0..catalog.locales.len())
        .map(|i| i as u8)
        .collect();
    let locale_codes: Vec<&str> = catalog.locales.iter().map(|l| l.code.as_str()).collect();
    let locale_names: Vec<&str> = catalog
        .locales
        .iter()
        .map(|l| l.native_name.as_str())
        .collect();
    let locale_count = catalog.locales.len();

    let default_variant = catalog
        .locales
        .get(catalog.default_idx)
        .map(|l| &l.variant)
        .ok_or_else(|| syn::Error::new(span, "internal error: missing default locale"))?;

    let next_variants: Vec<&Ident> = (0..locale_count)
        .filter_map(|i| catalog.locales.get((i + 1) % locale_count).map(|l| &l.variant))
        .collect();

    let key_variants: Vec<&Ident> = catalog.entries.iter().map(|e| &e.variant).collect();
    let key_idents: Vec<&Ident> = catalog.entries.iter().map(|e| &e.key_ident).collect();
    let key_indices: Vec<u16> = (0..catalog.entries.len())
        .map(|i| i as u16)
        .collect();
    let key_count = catalog.entries.len();

    let translate_arms: Vec<proc_macro2::TokenStream> = catalog
        .entries
        .iter()
        .map(|entry| {
            let k_var = &entry.variant;
            let locale_arms: Vec<proc_macro2::TokenStream> = catalog
                .locales
                .iter()
                .zip(entry.translations.iter())
                .map(|(loc, text)| {
                    let l_var = &loc.variant;
                    quote! { Locale::#l_var => #text }
                })
                .collect();
            quote! {
                Self::#k_var => match locale {
                    #(#locale_arms,)*
                }
            }
        })
        .collect();

    let locale_key_methods: Vec<proc_macro2::TokenStream> = catalog
        .entries
        .iter()
        .map(|entry| {
            let method_ident = format_ident!("__t_{}", entry.key_ident, span = span);
            let k_var = &entry.variant;
            quote! {
                #[doc(hidden)]
                #[inline]
                #[must_use]
                pub const fn #method_ident(self) -> &'static str {
                    TextKey::#k_var.translate(self)
                }
            }
        })
        .collect();

    let mode_tokens = if cfg!(feature = "global") {
        let t_arms: Vec<proc_macro2::TokenStream> = key_idents
            .iter()
            .zip(key_variants.iter())
            .map(|(ident, variant)| {
                quote! {
                    (#ident) => {
                        TextKey::#variant.translate(current_locale())
                    };
                }
            })
            .collect();

        quote! {
            static __EASY_UI_CURRENT_LOCALE: ::core::sync::atomic::AtomicU8 =
                ::core::sync::atomic::AtomicU8::new(Locale::DEFAULT as u8);

            /// Sets the active global locale used by `t!(key)`.
            #[inline]
            pub fn set_locale(locale: Locale) {
                __EASY_UI_CURRENT_LOCALE.store(
                    locale as u8,
                    ::core::sync::atomic::Ordering::Relaxed,
                );
            }

            /// Returns the active global locale used by `t!(key)`.
            #[inline]
            #[must_use]
            pub fn current_locale() -> Locale {
                Locale::from_u8(
                    __EASY_UI_CURRENT_LOCALE.load(::core::sync::atomic::Ordering::Relaxed),
                )
            }

            /// Looks up a localized string using the active global locale.
            ///
            /// Supports both shorthand key names (`t!(wifi)`) and dynamic `TextKey` values (`t!(key)`).
            #[allow(unused_macros)]
            macro_rules! __easy_ui_i18n_t {
                #(#t_arms)*
                ($key:expr) => {
                    TextKey::translate($key, current_locale())
                };
            }

            #[allow(unused_imports)]
            pub(crate) use __easy_ui_i18n_t as t;
        }
    } else {
        let t_arms: Vec<proc_macro2::TokenStream> = key_idents
            .iter()
            .map(|ident| {
                let method_ident = format_ident!("__t_{}", ident, span = span);
                quote! {
                    ($locale:expr, #ident) => {
                        ($locale).#method_ident()
                    };
                }
            })
            .collect();

        quote! {
            /// Looks up a localized string for an explicit `Locale`.
            ///
            /// Supports both shorthand key names (`t!(locale, wifi)`) and dynamic `TextKey` values (`t!(locale, key)`).
            #[allow(unused_macros)]
            macro_rules! __easy_ui_i18n_t {
                #(#t_arms)*
                ($locale:expr, $key:expr) => {
                    ($key).translate($locale)
                };
            }

            #[allow(unused_imports)]
            pub(crate) use __easy_ui_i18n_t as t;
        }
    };

    Ok(quote! {
        // Track the source TOML file so Cargo automatically rebuilds when translations change.
        const _: &str = include_str!(#abs_path_str);

        /// Auto-generated locale enum from the compile-time TOML translation catalog.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum Locale {
            #(
                /// Locale variant.
                #locale_variants = #locale_indices,
            )*
        }

        impl Locale {
            /// Total number of configured locales.
            pub const COUNT: usize = #locale_count;

            /// Default fallback locale.
            pub const DEFAULT: Self = Self::#default_variant;

            /// All configured locales in declaration order.
            pub const ALL: &'static [Self] = &[#(Self::#locale_variants),*];

            /// Returns the locale code as written in the TOML file (e.g. `"en"`, `"zh"`, `"ja"`).
            #[inline]
            #[must_use]
            pub const fn code(self) -> &'static str {
                match self {
                    #(Self::#locale_variants => #locale_codes,)*
                }
            }

            /// Returns the native display name from `[meta.names]` (falls back to the locale code).
            #[inline]
            #[must_use]
            pub const fn native_name(self) -> &'static str {
                match self {
                    #(Self::#locale_variants => #locale_names,)*
                }
            }

            /// Decodes a persisted `u8` index into a `Locale`, falling back to `Locale::DEFAULT`.
            #[inline]
            #[must_use]
            pub const fn from_u8(value: u8) -> Self {
                match value {
                    #(#locale_indices => Self::#locale_variants,)*
                    _ => Self::DEFAULT,
                }
            }

            /// Looks up a `Locale` by its TOML locale code.
            #[inline]
            #[must_use]
            pub fn from_code(code: &str) -> Option<Self> {
                match code {
                    #(#locale_codes => Some(Self::#locale_variants),)*
                    _ => None,
                }
            }

            /// Cycles to the next locale in `Locale::ALL`.
            #[inline]
            #[must_use]
            pub const fn next(self) -> Self {
                match self {
                    #(Self::#locale_variants => Self::#next_variants,)*
                }
            }

            #(#locale_key_methods)*
        }

        impl Default for Locale {
            #[inline]
            fn default() -> Self {
                Self::DEFAULT
            }
        }

        /// Auto-generated translation key enum from the compile-time TOML catalog.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u16)]
        pub enum TextKey {
            #(
                /// Translation key variant.
                #key_variants = #key_indices,
            )*
        }

        impl TextKey {
            /// Total number of translation keys.
            pub const COUNT: usize = #key_count;

            /// Translates this key into a static `&'static str` for the given `locale`.
            #[inline]
            #[must_use]
            pub const fn translate(self, locale: Locale) -> &'static str {
                match self {
                    #(#translate_arms,)*
                }
            }
        }

        #mode_tokens
    })
}

fn resolve_manifest_path(rel_or_abs: &str, span: Span) -> syn::Result<PathBuf> {
    let candidate = Path::new(rel_or_abs);
    if candidate.is_absolute() {
        return Ok(candidate.to_path_buf());
    }
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").map_err(|_| {
        syn::Error::new(span, "CARGO_MANIFEST_DIR environment variable is not set")
    })?;
    Ok(Path::new(&manifest_dir).join(candidate))
}

fn parse_catalog(table: &toml::Table, span: Span) -> syn::Result<ParsedCatalog> {
    let mut default_code: Option<String> = None;
    let mut strict = false;
    let mut names_map: BTreeMap<String, String> = BTreeMap::new();
    let mut ordered_locales: Vec<String> = Vec::new();
    let mut seen_locales: BTreeSet<String> = BTreeSet::new();

    if let Some(meta_val) = table.get("meta") {
        let meta = meta_val
            .as_table()
            .ok_or_else(|| syn::Error::new(span, "`[meta]` must be a TOML table"))?;
        if let Some(def) = meta.get("default") {
            let def_str = def
                .as_str()
                .ok_or_else(|| syn::Error::new(span, "`meta.default` must be a string"))?;
            default_code = Some(def_str.to_owned());
        }
        if let Some(s) = meta.get("strict") {
            strict = s
                .as_bool()
                .ok_or_else(|| syn::Error::new(span, "`meta.strict` must be a boolean"))?;
        }
        if let Some(names_val) = meta.get("names") {
            let names_tbl = names_val
                .as_table()
                .ok_or_else(|| syn::Error::new(span, "`meta.names` must be a TOML table"))?;
            for (code, val) in names_tbl {
                let display = val.as_str().ok_or_else(|| {
                    syn::Error::new(span, format!("`meta.names.{code}` must be a string"))
                })?;
                names_map.insert(code.clone(), display.to_owned());
                if seen_locales.insert(code.clone()) {
                    ordered_locales.push(code.clone());
                }
            }
        }
    }

    let mut raw_entries: Vec<(String, BTreeMap<String, String>)> = Vec::new();
    for (key, val) in table {
        if key == "meta" {
            continue;
        }
        collect_entries(key, val, &mut raw_entries, span)?;
    }

    if raw_entries.is_empty() {
        return Err(syn::Error::new(
            span,
            "i18n TOML contains no translation entries",
        ));
    }

    for (_, map) in &raw_entries {
        for code in map.keys() {
            if seen_locales.insert(code.clone()) {
                ordered_locales.push(code.clone());
            }
        }
    }

    if ordered_locales.is_empty() {
        return Err(syn::Error::new(span, "i18n TOML contains no locales"));
    }
    if ordered_locales.len() > usize::from(u8::MAX) {
        return Err(syn::Error::new(
            span,
            "i18n TOML supports at most 255 locales",
        ));
    }
    if raw_entries.len() > usize::from(u16::MAX) {
        return Err(syn::Error::new(
            span,
            "i18n TOML supports at most 65535 translation keys",
        ));
    }

    let default_idx = if let Some(ref def) = default_code {
        ordered_locales
            .iter()
            .position(|c| c == def)
            .ok_or_else(|| {
                syn::Error::new(
                    span,
                    format!("`meta.default = \"{def}\"` does not match any locale in the TOML"),
                )
            })?
    } else {
        0
    };

    let mut locales = Vec::with_capacity(ordered_locales.len());
    let mut seen_locale_variants = BTreeSet::new();
    for code in &ordered_locales {
        let variant_name = to_pascal_case(code);
        if variant_name.is_empty() {
            return Err(syn::Error::new(
                span,
                format!("locale code `{code}` cannot be converted to a valid Rust identifier"),
            ));
        }
        if !seen_locale_variants.insert(variant_name.clone()) {
            return Err(syn::Error::new(
                span,
                format!("duplicate locale variant `{variant_name}` derived from `{code}`"),
            ));
        }
        let native_name = names_map
            .get(code)
            .cloned()
            .unwrap_or_else(|| code.clone());
        locales.push(LocaleInfo {
            code: code.clone(),
            variant: format_ident!("{variant_name}", span = span),
            native_name,
        });
    }

    let default_locale_code = locales
        .get(default_idx)
        .map(|l| l.code.as_str())
        .ok_or_else(|| syn::Error::new(span, "internal error: invalid default locale index"))?;

    let mut entries = Vec::with_capacity(raw_entries.len());
    let mut seen_key_idents = BTreeSet::new();
    for (raw_key, map) in raw_entries {
        let snake = to_snake_case(&raw_key);
        let pascal = to_pascal_case(&raw_key);
        if snake.is_empty() || pascal.is_empty() {
            return Err(syn::Error::new(
                span,
                format!("translation key `{raw_key}` cannot be converted to a valid Rust identifier"),
            ));
        }
        if !seen_key_idents.insert(snake.clone()) {
            return Err(syn::Error::new(
                span,
                format!("duplicate translation key `{snake}` derived from `{raw_key}`"),
            ));
        }

        let mut translations = Vec::with_capacity(locales.len());
        for loc in &locales {
            if let Some(text) = map.get(&loc.code) {
                translations.push(text.clone());
            } else if strict {
                return Err(syn::Error::new(
                    span,
                    format!(
                        "missing translation for key `{raw_key}` in locale `{}` (`meta.strict = true`)",
                        loc.code
                    ),
                ));
            } else if let Some(fallback) = map.get(default_locale_code) {
                translations.push(fallback.clone());
            } else if let Some(any_text) = map.values().next() {
                translations.push(any_text.clone());
            } else {
                return Err(syn::Error::new(
                    span,
                    format!("translation key `{raw_key}` has no translations"),
                ));
            }
        }

        entries.push(TextEntry {
            key_ident: format_ident!("{snake}", span = span),
            variant: format_ident!("{pascal}", span = span),
            translations,
        });
    }

    Ok(ParsedCatalog {
        locales,
        default_idx,
        entries,
    })
}

fn collect_entries(
    prefix: &str,
    val: &Value,
    out: &mut Vec<(String, BTreeMap<String, String>)>,
    span: Span,
) -> syn::Result<()> {
    let tbl = val.as_table().ok_or_else(|| {
        syn::Error::new(
            span,
            format!("key `{prefix}` must map to a TOML table of `locale = \"text\"` entries"),
        )
    })?;

    let mut leaf_strings = BTreeMap::new();
    let mut sub_tables = Vec::new();
    for (k, v) in tbl {
        match v {
            Value::String(s) => {
                leaf_strings.insert(k.clone(), s.clone());
            }
            Value::Table(_) => {
                sub_tables.push((k.clone(), v));
            }
            _ => {
                return Err(syn::Error::new(
                    span,
                    format!("`{prefix}.{k}` must be a string translation or nested key table"),
                ));
            }
        }
    }

    if !leaf_strings.is_empty() && !sub_tables.is_empty() {
        return Err(syn::Error::new(
            span,
            format!("`{prefix}` cannot mix string translations and nested tables"),
        ));
    }

    if !leaf_strings.is_empty() {
        out.push((prefix.to_owned(), leaf_strings));
    } else {
        for (sub_k, sub_v) in sub_tables {
            let full = format!("{prefix}_{sub_k}");
            collect_entries(&full, sub_v, out, span)?;
        }
    }
    Ok(())
}

fn to_pascal_case(s: &str) -> String {
    let mut out = String::new();
    let mut cap_next = true;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            if out.is_empty() && ch.is_ascii_digit() {
                out.push('K');
            }
            if cap_next {
                out.push(ch.to_ascii_uppercase());
                cap_next = false;
            } else {
                out.push(ch.to_ascii_lowercase());
            }
        } else {
            cap_next = true;
        }
    }
    out
}

fn to_snake_case(s: &str) -> String {
    let mut out = String::new();
    let mut prev_sep = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            if out.is_empty() && ch.is_ascii_digit() {
                out.push('k');
                out.push('_');
            }
            if prev_sep && !out.is_empty() {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else {
            prev_sep = true;
        }
    }
    out
}
