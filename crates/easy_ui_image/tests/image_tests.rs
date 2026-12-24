//! `easy_ui_image` integration tests: verify compile-time `image!` static baking (SVG / PNG / JPG / BMP) and optional runtime decoding.

#![forbid(unsafe_code)]

use core::convert::Infallible;

use easy_ui_core::prelude::*;

struct MockRenderer {
    size: Size,
    pixels: usize,
}

impl MockRenderer {
    fn new(w: u32, h: u32) -> Self {
        Self {
            size: Size::new(w, h),
            pixels: 0,
        }
    }
}

impl Renderer for MockRenderer {
    type Error = Infallible;

    fn viewport(&self) -> Size {
        self.size
    }

    fn draw_pixel(&mut self, _pos: Point, _color: Color) -> Result<(), Self::Error> {
        self.pixels = self.pixels.saturating_add(1);
        Ok(())
    }

    fn blend_pixel(&mut self, _pos: Point, _color: Color, alpha: u8) -> Result<(), Self::Error> {
        if alpha > 0 {
            self.pixels = self.pixels.saturating_add(1);
        }
        Ok(())
    }

    fn fill_rect(&mut self, _rect: Rect, _color: Color) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[cfg(feature = "macros")]
#[test]
fn test_compile_time_image_macro_svg_png_jpg_bmp() {
    use easy_ui_image::image;

    // 1. Rasterize SVG at compile time with specified size (has alpha channel -> auto-selects Rgba8)
    const SVG_RGBA: ImageData<'static> = image!("tests/assets/check.svg", size = (20, 20));
    assert_eq!(SVG_RGBA.width, 20);
    assert_eq!(SVG_RGBA.height, 20);
    assert_eq!(SVG_RGBA.format, ImageFormat::Rgba8);
    assert_eq!(SVG_RGBA.pixels.len(), 20 * 20 * 4);

    // 2. Bake SVG at compile time into a 256-level anti-aliased Alpha8 mask & 1-bit monochrome OLED bitmap
    const SVG_ALPHA8: ImageData<'static> =
        image!("tests/assets/check.svg", format = alpha8, size = (20, 20));
    assert_eq!(SVG_ALPHA8.width, 20);
    assert_eq!(SVG_ALPHA8.height, 20);
    assert_eq!(SVG_ALPHA8.format, ImageFormat::Alpha8);
    assert_eq!(SVG_ALPHA8.pixels.len(), 20 * 20);

    const SVG_ALPHA4: ImageData<'static> =
        image!("tests/assets/check.svg", format = alpha4, size = (20, 20));
    assert_eq!(SVG_ALPHA4.width, 20);
    assert_eq!(SVG_ALPHA4.height, 20);
    assert_eq!(SVG_ALPHA4.format, ImageFormat::Alpha4);
    assert_eq!(SVG_ALPHA4.pixels.len(), (20 * 20) / 2);

    const SVG_MONO: ImageData<'static> =
        image!("tests/assets/check.svg", format = mono, size = (16, 16));
    assert_eq!(SVG_MONO.width, 16);
    assert_eq!(SVG_MONO.height, 16);
    assert_eq!(SVG_MONO.format, ImageFormat::Mono);
    assert_eq!(SVG_MONO.pixels.len(), 16 * 2);

    // 3. PNG (contains translucent pixels -> auto-selects Rgba8)
    const PNG_AUTO: ImageData<'static> = image!("tests/assets/sample.png");
    assert_eq!(PNG_AUTO.width, 4);
    assert_eq!(PNG_AUTO.height, 4);
    assert_eq!(PNG_AUTO.format, ImageFormat::Rgba8);

    // 4. JPG (opaque -> auto-selects Rgb565, supports compile-time resizing)
    const JPG_565: ImageData<'static> =
        image!("tests/assets/sample.jpg", format = rgb565, size = (8, 8));
    assert_eq!(JPG_565.width, 8);
    assert_eq!(JPG_565.height, 8);
    assert_eq!(JPG_565.format, ImageFormat::Rgb565);
    assert_eq!(JPG_565.pixels.len(), 8 * 8 * 2);

    // 5. BMP (opaque -> auto-selects Rgb565)
    const BMP_AUTO: ImageData<'static> = image!("tests/assets/sample.bmp");
    assert_eq!(BMP_AUTO.width, 4);
    assert_eq!(BMP_AUTO.height, 4);
    assert_eq!(BMP_AUTO.format, ImageFormat::Rgb565);

    // Pass directly into Image widgets and verify rendering
    let state = ();
    let root = Row::new().gap(4.px()).children((
        Image::new(SVG_RGBA).size(20.px(), 20.px()),
        Image::new(SVG_ALPHA4).size(20.px(), 20.px()).tint(ColorToken::Primary),
        Image::new(SVG_MONO).size(16.px(), 16.px()).tint(ColorToken::Primary),
        Image::new(PNG_AUTO).size(12.px(), 12.px()),
        Image::new(JPG_565).size(12.px(), 12.px()),
        Image::new(BMP_AUTO).size(12.px(), 12.px()),
    ));
    let mut app = App::new(root, Theme::light());
    let mut renderer = MockRenderer::new(120, 40);
    assert!(app.render::<(), (), _>(&state, &mut renderer).is_ok());
    assert!(renderer.pixels > 0);
}

#[cfg(feature = "bmp")]
#[test]
fn test_runtime_zero_copy_no_std_bmp_decoder() {
    const BMP_BYTES: &[u8] = include_bytes!("assets/sample.bmp");
    let bmp = easy_ui_image::decode_bmp(BMP_BYTES);
    assert!(bmp.is_ok());
    if let Ok(img) = bmp {
        assert_eq!(img.width(), 4);
        assert_eq!(img.height(), 4);
        assert_eq!(img.pixel(0, 3), Some(Color::rgb(37, 99, 235)));
        let mut buf = [0u8; 4 * 4 * 2];
        let data = img.decode_rgb565_into(&mut buf);
        assert!(data.is_ok());
        let mut tiny = [0u8; 4];
        assert!(matches!(
            img.decode_rgb565_into(&mut tiny),
            Err(UiError::Buffer(BufferError::InsufficientCapacity))
        ));
    }
    // Invalid input safely returns Err(AssetError::TruncatedData) without panicking
    assert!(matches!(
        easy_ui_image::decode_bmp(b"NOT_A_BMP"),
        Err(AssetError::TruncatedData)
    ));
}

#[cfg(feature = "runtime")]
#[test]
fn test_runtime_dynamic_png_jpg_bmp_decoders() {
    const PNG_BYTES: &[u8] = include_bytes!("assets/sample.png");
    const JPG_BYTES: &[u8] = include_bytes!("assets/sample.jpg");
    const BMP_BYTES: &[u8] = include_bytes!("assets/sample.bmp");

    let png = easy_ui_image::decode_image(PNG_BYTES);
    assert!(png.is_ok());
    if let Ok(img) = png {
        assert_eq!(img.width(), 4);
        assert_eq!(img.height(), 4);
        assert_eq!(img.format(), ImageFormat::Rgba8);
        assert_eq!(img.as_image_data().pixels.len(), 64);
    }

    let jpg = easy_ui_image::decode_image_rgb565(JPG_BYTES);
    assert!(jpg.is_ok());
    if let Ok(img) = jpg {
        assert_eq!(img.width(), 4);
        assert_eq!(img.height(), 4);
        assert_eq!(img.format(), ImageFormat::Rgb565);
        assert_eq!(img.as_image_data().pixels.len(), 32);
    }

    let bmp = easy_ui_image::decode_image(BMP_BYTES);
    assert!(bmp.is_ok());
    assert!(easy_ui_image::decode_image(b"corrupted").is_err());
}
