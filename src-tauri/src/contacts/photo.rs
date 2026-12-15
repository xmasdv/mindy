//! Contact photos. Every accepted photo is decoded and re-encoded here as a
//! fresh JPEG, so the stored bytes never carry the input's metadata (EXIF, GPS,
//! PNG text chunks), animation or alpha. Accepted input: PNG, JPEG, GIF (first
//! frame), WebP. SVG and anything else are refused.

use std::io::Cursor;

use base64::Engine;
use image::{DynamicImage, ExtendedColorType, ImageEncoder, ImageFormat, RgbImage};

use crate::error::{AppError, AppResult, invalid};

/// Largest input accepted before decoding.
pub const PHOTO_INPUT_BYTES: usize = 2 * 1024 * 1024;
/// Largest stored image after re-encoding.
pub const PHOTO_OUTPUT_BYTES: usize = 64 * 1024;
/// Largest edge kept, in pixels; bigger images are thumbnailed to fit.
const PHOTO_EDGE: u32 = 256;
/// Refused before decoding: a header that declares more pixels than this.
const MAX_PIXELS: u64 = 25_000_000;
const JPEG_QUALITY: u8 = 82;
/// Tried in turn when the image is over the output cap at `JPEG_QUALITY`
/// (noisy photos compress poorly).
const FALLBACK_QUALITIES: [u8; 7] = [70, 60, 50, 40, 30, 20, 10];

/// Validates, decodes, fits into `PHOTO_EDGE`, flattens onto white and encodes
/// a JPEG. Returns the `data:` URI that the photo file holds.
pub fn prepare_contact_photo(bytes: &[u8]) -> AppResult<String> {
    if bytes.len() > PHOTO_INPUT_BYTES {
        return Err(AppError::TooLarge("the photo is over 2 MB".into()));
    }
    let format = image::guess_format(bytes).map_err(|_| unsupported())?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP
    ) {
        return Err(unsupported());
    }
    let (width, height) = image::ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(|_| AppError::rejected(invalid::IMAGE_UNREADABLE, "the image cannot be read"))?;
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(AppError::rejected(
            invalid::IMAGE_TOO_BIG,
            "image dimensions are too large",
        ));
    }
    let decoded = image::load_from_memory_with_format(bytes, format).map_err(|_| {
        AppError::rejected(invalid::IMAGE_UNREADABLE, "the image cannot be decoded")
    })?;
    let fitted = if decoded.width() > PHOTO_EDGE || decoded.height() > PHOTO_EDGE {
        decoded.thumbnail(PHOTO_EDGE, PHOTO_EDGE)
    } else {
        decoded
    };
    let rgb = flatten_onto_white(&fitted);
    for quality in std::iter::once(JPEG_QUALITY).chain(FALLBACK_QUALITIES) {
        let jpeg = encode_jpeg(&rgb, quality)?;
        if jpeg.len() <= PHOTO_OUTPUT_BYTES {
            let payload = base64::engine::general_purpose::STANDARD.encode(jpeg);
            return Ok(format!("data:image/jpeg;base64,{payload}"));
        }
    }
    Err(AppError::TooLarge(
        "the photo is over 64 KB after resizing".into(),
    ))
}

fn unsupported() -> AppError {
    AppError::rejected(
        invalid::IMAGE_UNSUPPORTED,
        "not a PNG, JPEG, GIF or WebP image",
    )
}

/// Alpha is blended over white, so transparent areas show white, not black.
fn flatten_onto_white(image: &DynamicImage) -> RgbImage {
    let rgba = image.to_rgba8();
    let mut out = RgbImage::new(rgba.width(), rgba.height());
    for (x, y, pixel) in rgba.enumerate_pixels() {
        let alpha = u32::from(pixel[3]);
        let blend = |v: u8| ((u32::from(v) * alpha + 255 * (255 - alpha) + 127) / 255) as u8;
        out.put_pixel(
            x,
            y,
            image::Rgb([blend(pixel[0]), blend(pixel[1]), blend(pixel[2])]),
        );
    }
    out
}

fn encode_jpeg(rgb: &RgbImage, quality: u8) -> AppResult<Vec<u8>> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
        .write_image(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            ExtendedColorType::Rgb8,
        )
        .map_err(|e| AppError::Storage(e.to_string()))?;
    Ok(out)
}

/// The decoded bytes of a stored `data:` URI.
pub fn payload(data_uri: &str) -> AppResult<Vec<u8>> {
    let malformed = || AppError::Storage("a stored photo is malformed".into());
    let (_, text) = data_uri.split_once(',').ok_or_else(malformed)?;
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .map_err(|_| malformed())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    fn encode_png(image: &DynamicImage) -> Vec<u8> {
        let mut out = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .unwrap();
        out
    }

    fn solid_png(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([200, 30, 30, 255]));
        encode_png(&DynamicImage::ImageRgba8(image))
    }

    /// Pseudo-random pixels from a fixed LCG, so the test is reproducible.
    fn noisy_png(edge: u32) -> Vec<u8> {
        let mut state: u32 = 0x1234_5678;
        let mut next = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        };
        let image = image::RgbaImage::from_fn(edge, edge, |_, _| {
            image::Rgba([next(), next(), next(), 255])
        });
        encode_png(&DynamicImage::ImageRgba8(image))
    }

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack.windows(needle.len()).any(|w| w == needle)
    }

    /// A small JPEG with an APP1 "Exif" segment after the SOI marker.
    fn jpeg_with_exif() -> Vec<u8> {
        let plain =
            encode_jpeg(&RgbImage::from_pixel(16, 16, image::Rgb([90, 140, 60])), 90).unwrap();
        let mut out = Vec::new();
        out.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x10]);
        out.extend_from_slice(b"Exif\0\0MM\0*\0\0\0\x08");
        out.extend_from_slice(&plain[2..]);
        out
    }

    #[test]
    fn photo_over_input_limit_is_refused() {
        let err = prepare_contact_photo(&vec![0u8; PHOTO_INPUT_BYTES + 1]).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::TooLarge);
    }

    #[test]
    fn svg_is_refused() {
        let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>x</script></svg>";
        let err = prepare_contact_photo(svg).unwrap_err();
        assert_eq!(err.detail().as_deref(), Some(invalid::IMAGE_UNSUPPORTED));
    }

    #[test]
    fn photo_output_is_reencoded_downscaled_and_capped() {
        let uri = prepare_contact_photo(&solid_png(640, 320)).unwrap();
        assert!(uri.starts_with("data:image/jpeg;base64,"));
        let bytes = payload(&uri).unwrap();
        assert!(bytes.len() <= PHOTO_OUTPUT_BYTES);
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert!(decoded.width() <= PHOTO_EDGE);
    }

    #[test]
    fn a_small_png_is_still_reencoded_as_jpeg() {
        let uri = prepare_contact_photo(&solid_png(8, 8)).unwrap();
        assert!(uri.starts_with("data:image/jpeg;base64,"));
    }

    #[test]
    fn exif_metadata_does_not_survive_reencoding() {
        let input = jpeg_with_exif();
        assert!(contains(&input, b"Exif"), "the fixture carries EXIF");
        let uri = prepare_contact_photo(&input).unwrap();
        let bytes = payload(&uri).unwrap();
        assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
        assert!(!contains(&bytes, b"Exif"));
    }

    #[test]
    fn noisy_photo_is_capped_as_jpeg() {
        let uri = prepare_contact_photo(&noisy_png(256)).unwrap();
        let bytes = payload(&uri).unwrap();
        assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
        assert!(bytes.len() <= PHOTO_OUTPUT_BYTES);
    }

    #[test]
    fn first_frame_of_an_animated_gif_becomes_a_jpeg() {
        let mut out = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut out);
            let frames = [
                image::Frame::new(image::RgbaImage::from_pixel(
                    8,
                    8,
                    image::Rgba([255, 0, 0, 255]),
                )),
                image::Frame::new(image::RgbaImage::from_pixel(
                    8,
                    8,
                    image::Rgba([0, 0, 255, 255]),
                )),
            ];
            encoder.encode_frames(frames).unwrap();
        }
        let uri = prepare_contact_photo(&out).unwrap();
        let bytes = payload(&uri).unwrap();
        assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
    }
}
