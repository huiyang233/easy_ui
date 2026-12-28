//! `easy_ui_fontgen` — Offline 4-bit anti-aliased `.euf` font atlas baking tool.
//!
//! Supports flexible, composable character subsetting modes:
//! - `--scan-dir <dir>`: recursively scans Rust source directories and extracts characters used in string literals
//! - `--preset ascii|common`: built-in ASCII / common embedded UI Chinese character sets
//! - `--chars <text>`: appends custom characters directly via CLI
//! - `--chars-file <path>`: reads a custom character set from a text file
//!
//! Example:
//! ```bash
//! cargo run -p easy_ui_fontgen -- \
//!   --ttf "/System/Library/Fonts/STHeiti Medium.ttc" \
//!   --size 16 \
//!   --preset common \
//!   --scan-dir examples/simulator/src \
//!   --out target/ui_16.euf
//! ```

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use easy_ui_core::render::{EUF_MAGIC, EUF2_MAGIC};
use fontdue::{Font, FontSettings};

/// Common embedded UI Chinese characters and punctuation preset (covers high-frequency terms for network, settings, battery, Bluetooth, confirmation, status, etc.).
const COMMON_UI_CHINESE: &str = "\
的一是在不了有和人这中大为上个国我以要他时来用们生到作地于出就分对成会可主发年动同工也能下过子说产种面而方后多定行学法所民得经十三之进着等部度家电力里如水化高自二理起小物现实加量都两体制机当使点从业本去把性好应开它合还因由其些然前外天政四日那社义事平形相全表间样与关各重新线内数正心反你明看原又么利比或但质气第向道命此变条只没结解问意建月公无系军很情者最立代想已通并提直题党程展五果料象员革位入常文总次品式活设及管特件长求老头基资边流路级少图山统接知较将组见计别她手角期根论运农指几九区强放决西被干做必战先回则任取据处队南给色光门即保治北造百规热领七海口东导器压志世金增争济阶油思术极交受联什认六共权收证改清己美再采转更单风切打白教速花带安场身车例真务具万每目至达走积示议声报斗完类八离华名确才科张信马节话米整空元况今集温传土许步群广石记需段研界拉林律叫且究观越织装影算低持音众书布复容儿须际商非验连断深难近矿千周委素技备半办青省列习响约支般史感劳便团往酸历市克何除消构府称太准精值号率族维划选标写存候毛亲快效斯院查江型眼王按格养易置派层片始却专状育厂京识适属圆包火住调满县局照参红细引听该铁价严\
设置网络无线连接断开密码信号强度扫描刷新主题亮色暗色模式焦点框关闭开启启用禁用状态音量亮度时间日期电池充电电量蓝牙设备配对升级固件重启关机确认取消返回保存删除编辑添加搜索首页菜单列表滚动拖动长按点击提示警告错误成功失败正在加载完成客厅卧室办公室实验室智能家居传感器温湿度\
，。！？：；（）【】《》、“”‘’—…·";

struct CliArgs {
    ttf: PathBuf,
    out: PathBuf,
    size: f32,
    collection_index: u32,
    gamma: f32,
    mono: bool,
    v2: bool,
    scan_dirs: Vec<PathBuf>,
    presets: Vec<String>,
    extra_chars: String,
    chars_files: Vec<PathBuf>,
    toml_files: Vec<PathBuf>,
    toml_locales: Vec<String>,
}

fn parse_args() -> Result<CliArgs, String> {
    let mut args = env::args().skip(1);
    let mut ttf = None;
    let mut out = None;
    let mut size = 16.0f32;
    let mut collection_index = 0u32;
    let mut gamma = 1.0f32;
    let mut mono = false;
    let mut v2 = false;
    let mut scan_dirs = Vec::new();
    let mut presets = Vec::new();
    let mut extra_chars = String::new();
    let mut chars_files = Vec::new();
    let mut toml_files = Vec::new();
    let mut toml_locales = Vec::new();

    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--ttf" => {
                let val = args.next().ok_or("Missing value for --ttf")?;
                ttf = Some(PathBuf::from(val));
            }
            "--out" => {
                let val = args.next().ok_or("Missing value for --out")?;
                out = Some(PathBuf::from(val));
            }
            "--size" => {
                let val = args.next().ok_or("Missing value for --size")?;
                size = val.parse::<f32>().map_err(|_| "Invalid --size number")?;
            }
            "--index" => {
                let val = args.next().ok_or("Missing value for --index")?;
                collection_index = val.parse::<u32>().map_err(|_| "Invalid --index number")?;
            }
            "--gamma" => {
                let val = args.next().ok_or("Missing value for --gamma")?;
                gamma = val
                    .parse::<f32>()
                    .map_err(|_| "Invalid --gamma number (e.g. 0.55)")?
                    .clamp(0.1, 3.0);
            }
            "--mono" => {
                mono = true;
            }
            "--v2" => {
                v2 = true;
            }
            "--format" => {
                let val = args.next().ok_or("Missing value for --format")?;
                match val.as_str() {
                    "v1" | "euf1" => v2 = false,
                    "v2" | "euf2" => v2 = true,
                    other => return Err(format!("Unknown --format `{other}` (use v1 or v2)")),
                }
            }
            "--scan-dir" => {
                let val = args.next().ok_or("Missing value for --scan-dir")?;
                scan_dirs.push(PathBuf::from(val));
            }
            "--preset" => {
                let val = args.next().ok_or("Missing value for --preset")?;
                presets.push(val);
            }
            "--chars" => {
                let val = args.next().ok_or("Missing value for --chars")?;
                extra_chars.push_str(&val);
            }
            "--chars-file" => {
                let val = args.next().ok_or("Missing value for --chars-file")?;
                chars_files.push(PathBuf::from(val));
            }
            "--toml" => {
                let val = args.next().ok_or("Missing value for --toml")?;
                toml_files.push(PathBuf::from(val));
            }
            "--locale" => {
                let val = args.next().ok_or("Missing value for --locale")?;
                toml_locales.push(val);
            }
            "--help" | "-h" => {
                return Err(
                    "Usage: easy_ui_fontgen --ttf <font> --out <out.euf> [--size 16] [--gamma 0.55] [--mono] [--v2|--format v1|v2] [--index 0] [--preset ascii|common] [--scan-dir <dir>] [--toml <locales.toml> [--locale <code|all>]] [--chars <str>] [--chars-file <file>]"
                        .to_string(),
                );
            }
            other => return Err(format!("Unknown argument: {other}")),
        }
    }

    let ttf = ttf.ok_or("Required argument missing: --ttf <path>")?;
    let out = out.ok_or("Required argument missing: --out <path>")?;

    Ok(CliArgs {
        ttf,
        out,
        size,
        collection_index,
        gamma,
        mono,
        v2,
        scan_dirs,
        presets,
        extra_chars,
        chars_files,
        toml_files,
        toml_locales,
    })
}

/// Extracts characters from an `easy_ui_i18n` TOML catalog for the requested locale(s) (or all locales when empty / `"all"`).
fn scan_i18n_toml(
    path: &Path,
    locales: &[String],
    charset: &mut BTreeSet<char>,
) -> Result<(), String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    let table: toml::Table = toml::from_str(&raw)
        .map_err(|e| format!("Failed to parse TOML {}: {e}", path.display()))?;
    let include_all = locales.is_empty() || locales.iter().any(|l| l == "all");

    fn collect_table(
        tbl: &toml::Table,
        locales: &[String],
        include_all: bool,
        in_meta: bool,
        charset: &mut BTreeSet<char>,
    ) {
        for (k, v) in tbl {
            if in_meta && k != "names" {
                continue;
            }
            match v {
                toml::Value::String(s) => {
                    if include_all || locales.iter().any(|l| l == k) {
                        for ch in s.chars() {
                            if !ch.is_control() {
                                charset.insert(ch);
                            }
                        }
                    }
                }
                toml::Value::Table(sub) => {
                    collect_table(sub, locales, include_all, false, charset);
                }
                _ => {}
            }
        }
    }

    for (k, v) in &table {
        if let toml::Value::Table(sub) = v {
            collect_table(sub, locales, include_all, k == "meta", charset);
        }
    }
    Ok(())
}

/// Recursively scans `.rs` source files and extracts all non-control characters found in string literals.
fn scan_rust_dir(dir: &Path, charset: &mut BTreeSet<char>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("Failed to read {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("Dir entry error: {e}"))?;
        let path = entry.path();
        if path.is_dir() {
            scan_rust_dir(&path, charset)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
            let content = fs::read_to_string(&path)
                .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
            extract_string_literal_chars(&content, charset);
        }
    }
    Ok(())
}

/// Simple Rust string literal scanner (extracts all characters inside double quotes, filtering escaped control sequences).
fn extract_string_literal_chars(src: &str, charset: &mut BTreeSet<char>) {
    let mut in_str = false;
    let mut escaped = false;
    for ch in src.chars() {
        if !in_str {
            if ch == '"' {
                in_str = true;
                escaped = false;
            }
        } else if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            in_str = false;
        } else if !ch.is_control() {
            charset.insert(ch);
        }
    }
}

#[inline]
fn quantize_4bit(alpha: u8, gamma: f32, mono: bool) -> u8 {
    if alpha == 0 {
        return 0;
    }
    if mono {
        return if alpha >= 105 { 15 } else { 0 };
    }
    let norm = f32::from(alpha) / 255.0;
    let boosted = if (gamma - 1.0).abs() > 0.01 {
        norm.powf(gamma)
    } else {
        norm
    };
    ((boosted * 15.0) + 0.5).clamp(0.0, 15.0) as u8
}

fn pack_4bit(bitmap: &[u8], gamma: f32, mono: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(bitmap.len().div_ceil(2));
    let mut iter = bitmap.iter().copied();
    while let Some(a0) = iter.next() {
        let hi = quantize_4bit(a0, gamma, mono);
        let lo = iter.next().map_or(0, |a1| quantize_4bit(a1, gamma, mono));
        out.push((hi << 4) | lo);
    }
    out
}

fn run() -> Result<(), String> {
    let cli = parse_args()?;
    let font_bytes =
        fs::read(&cli.ttf).map_err(|e| format!("Failed to read {}: {e}", cli.ttf.display()))?;

    let font = Font::from_bytes(
        font_bytes,
        FontSettings {
            collection_index: cli.collection_index,
            scale: cli.size,
            ..FontSettings::default()
        },
    )
    .map_err(|e| format!("Failed to parse font: {e}"))?;

    let mut charset = BTreeSet::new();
    // Always include printable ASCII (0x20..=0x7E)
    for code in 0x20u8..=0x7Eu8 {
        charset.insert(char::from(code));
    }

    for preset in &cli.presets {
        match preset.as_str() {
            "ascii" => {}
            "common" => {
                for ch in COMMON_UI_CHINESE.chars() {
                    if !ch.is_control() {
                        charset.insert(ch);
                    }
                }
            }
            other => return Err(format!("Unknown preset: {other} (use ascii or common)")),
        }
    }

    for dir in &cli.scan_dirs {
        scan_rust_dir(dir, &mut charset)?;
    }

    for ch in cli.extra_chars.chars() {
        if !ch.is_control() {
            charset.insert(ch);
        }
    }

    for file in &cli.chars_files {
        let content = fs::read_to_string(file)
            .map_err(|e| format!("Failed to read {}: {e}", file.display()))?;
        for ch in content.chars() {
            if !ch.is_control() {
                charset.insert(ch);
            }
        }
    }

    for toml_file in &cli.toml_files {
        scan_i18n_toml(toml_file, &cli.toml_locales, &mut charset)?;
    }

    let (line_height, ascent) = if let Some(lm) = font.horizontal_line_metrics(cli.size) {
        ((lm.new_line_size + 0.5).max(cli.size) as u16, (lm.ascent + 0.5) as i32)
    } else {
        ((cli.size + 2.0) as u16, (cli.size * 0.85) as i32)
    };

    let mut entries = Vec::new();
    let mut data_pool = Vec::new();

    for ch in charset {
        if font.lookup_glyph_index(ch) == 0 && !ch.is_whitespace() {
            continue;
        }
        let (metrics, bitmap) = font.rasterize(ch, cli.size);
        let width = metrics.width.min(usize::from(u16::MAX)) as u16;
        let height = metrics.height.min(usize::from(u16::MAX)) as u16;
        let advance_x = (metrics.advance_width + 0.5).max(0.0) as u16;
        let offset_x = metrics.xmin.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        let glyph_top = metrics.ymin.saturating_add(i32::from(height));
        let offset_y = ascent
            .saturating_sub(glyph_top)
            .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;

        let data_offset = data_pool.len() as u32;
        let packed = pack_4bit(&bitmap, cli.gamma, cli.mono);
        data_pool.extend_from_slice(&packed);

        entries.push((ch as u32, width, height, advance_x, offset_x, offset_y, data_offset));
    }

    let mut output = Vec::new();
    let magic = if cli.v2 { EUF2_MAGIC } else { EUF_MAGIC };
    output.extend_from_slice(magic);
    output.extend_from_slice(&line_height.to_le_bytes());
    output.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    output.extend_from_slice(&0u16.to_le_bytes());

    if cli.v2 {
        for (cp, w, h, adv, ox, oy, off) in &entries {
            if *w > u16::from(u8::MAX)
                || *h > u16::from(u8::MAX)
                || *adv > u16::from(u8::MAX)
                || *ox < i16::from(i8::MIN)
                || *ox > i16::from(i8::MAX)
                || *oy < i16::from(i8::MIN)
                || *oy > i16::from(i8::MAX)
                || *off > 0x00FF_FFFF
            {
                return Err(format!(
                    "Glyph U+{cp:04X} exceeds EUF2 compact range (w={w}, h={h}, adv={adv}, ox={ox}, oy={oy}, off={off}); use --format v1"
                ));
            }
            output.extend_from_slice(&cp.to_le_bytes());
            output.push(*w as u8);
            output.push(*h as u8);
            output.push(*adv as u8);
            output.push((*ox as i8) as u8);
            output.push((*oy as i8) as u8);
            let off_bytes = off.to_le_bytes();
            output.extend_from_slice(&off_bytes[..3]);
        }
    } else {
        for (cp, w, h, adv, ox, oy, off) in &entries {
            output.extend_from_slice(&cp.to_le_bytes());
            output.extend_from_slice(&w.to_le_bytes());
            output.extend_from_slice(&h.to_le_bytes());
            output.extend_from_slice(&adv.to_le_bytes());
            output.extend_from_slice(&ox.to_le_bytes());
            output.extend_from_slice(&oy.to_le_bytes());
            output.extend_from_slice(&off.to_le_bytes());
        }
    }
    output.extend_from_slice(&data_pool);

    if let Some(parent) = cli.out.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create output dir: {e}"))?;
    }
    fs::write(&cli.out, &output)
        .map_err(|e| format!("Failed to write {}: {e}", cli.out.display()))?;

    println!(
        "Baked {} glyphs ({} px, line_height={}) -> {} ({} bytes)",
        entries.len(),
        cli.size,
        line_height,
        cli.out.display(),
        output.len()
    );
    Ok(())
}

fn main() {
    if let Err(err) = run() {
        eprintln!("{err}");
        std::process::exit(1);
    }
}
