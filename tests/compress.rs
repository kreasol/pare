use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use pare::{Error, compress};

fn gradient(width: u32, height: u32) -> DynamicImage {
    let img = RgbImage::from_fn(width, height, |x, y| {
        Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8])
    });
    DynamicImage::ImageRgb8(img)
}

fn decode(jpeg: &[u8]) -> DynamicImage {
    image::load_from_memory_with_format(jpeg, ImageFormat::Jpeg).expect("output is not a JPEG")
}

#[test]
fn output_is_jpeg_with_expected_size() {
    let out = compress(&gradient(200, 100), 100, 80).expect("compress failed");

    assert_eq!((out.width, out.height), (100, 50));
    let decoded = decode(&out.jpeg);
    assert_eq!((decoded.width(), decoded.height()), (100, 50));
}

#[test]
fn height_is_rounded_to_nearest_pixel() {
    // 100 * 75 / 200 = 37.5, which rounds to 38.
    let out = compress(&gradient(200, 100), 75, 80).expect("compress failed");

    assert_eq!((out.width, out.height), (75, 38));
    let decoded = decode(&out.jpeg);
    assert_eq!((decoded.width(), decoded.height()), (75, 38));
}

#[test]
fn height_is_at_least_one() {
    // 1 * 1 / 1000 rounds to 0, so the height must become 1.
    let out = compress(&gradient(1000, 1), 1, 80).expect("compress failed");

    assert_eq!((out.width, out.height), (1, 1));
    let decoded = decode(&out.jpeg);
    assert_eq!((decoded.width(), decoded.height()), (1, 1));
}

#[test]
fn same_width_keeps_size() {
    let out = compress(&gradient(64, 48), 64, 80).expect("compress failed");

    assert_eq!((out.width, out.height), (64, 48));
}

#[test]
fn lower_quality_gives_fewer_bytes() {
    let img = gradient(200, 100);
    let low = compress(&img, 200, 10).expect("compress failed");
    let high = compress(&img, 200, 90).expect("compress failed");

    assert!(
        low.jpeg.len() < high.jpeg.len(),
        "quality 10: {} bytes, quality 90: {} bytes",
        low.jpeg.len(),
        high.jpeg.len()
    );
}

#[test]
fn image_with_alpha_works() {
    let img = DynamicImage::ImageRgba8(RgbaImage::from_pixel(40, 20, Rgba([10, 20, 30, 0])));
    let out = compress(&img, 20, 80).expect("compress failed");

    let decoded = decode(&out.jpeg);
    assert_eq!((decoded.width(), decoded.height()), (20, 10));
}

#[test]
fn zero_width_is_an_error() {
    let result = compress(&gradient(10, 10), 0, 80);

    assert!(matches!(result, Err(Error::ZeroWidth)), "{result:?}");
}

#[test]
fn width_larger_than_original_is_an_error() {
    let result = compress(&gradient(10, 10), 11, 80);

    assert!(
        matches!(
            result,
            Err(Error::WidthTooLarge {
                width: 11,
                original: 10
            })
        ),
        "{result:?}"
    );
}

#[test]
fn quality_outside_range_is_an_error() {
    for quality in [0, 101, 255] {
        let result = compress(&gradient(10, 10), 5, quality);

        assert!(
            matches!(result, Err(Error::InvalidQuality(q)) if q == quality),
            "quality {quality}: {result:?}"
        );
    }
}
