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
    // The stored pixels must be upright: the re-encoded JPEG drops the EXIF tag that says how to turn them.
    let decoded = oriented(
        decoded,
        if format == ImageFormat::Jpeg {
            orientation(bytes)
        } else {
            1
        },
    );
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

/// Applies an EXIF orientation (1 to 8) to the pixels. 1, or any other value, leaves them as they are.
fn oriented(image: DynamicImage, orientation: u8) -> DynamicImage {
    match orientation {
        2 => image.fliph(),
        3 => image.rotate180(),
        4 => image.flipv(),
        5 => image.rotate90().fliph(),
        6 => image.rotate90(),
        7 => image.fliph().rotate90(),
        8 => image.rotate270(),
        _ => image,
    }
}

/// The EXIF Orientation of a JPEG, 1 when there is none or it cannot be read.
/// Reads only the APP1 "Exif" segment and its IFD0; every offset is bounds-checked.
fn orientation(bytes: &[u8]) -> u8 {
    exif_orientation(bytes)
        .filter(|value| (1..=8).contains(value))
        .unwrap_or(1)
}

/// Segments read before giving up: the tag sits in the first few markers of a camera JPEG.
const MAX_SEGMENTS: usize = 64;

fn exif_orientation(bytes: &[u8]) -> Option<u8> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut pos = 2usize;
    for _ in 0..MAX_SEGMENTS {
        if *bytes.get(pos)? != 0xFF {
            return None;
        }
        let marker = *bytes.get(pos + 1)?;
        if marker == 0xFF {
            // Fill byte before a marker.
            pos += 1;
            continue;
        }
        // Start of scan or end of image: the pixel data follows, and no EXIF comes after it.
        if marker == 0xDA || marker == 0xD9 {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([
            *bytes.get(pos + 2)?,
            *bytes.get(pos + 3)?,
        ]));
        if length < 2 {
            return None;
        }
        let body = bytes.get(pos + 4..pos + 2 + length)?;
        if marker == 0xE1 && body.starts_with(b"Exif\0\0") {
            return tiff_orientation(&body[6..]);
        }
        pos += 2 + length;
    }
    None
}

/// The Orientation tag (0x0112) of IFD0 in a TIFF block, when it is a SHORT.
fn tiff_orientation(tiff: &[u8]) -> Option<u8> {
    let little = match tiff.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |at: usize| -> Option<u16> {
        let pair: [u8; 2] = tiff.get(at..at.saturating_add(2))?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(pair)
        } else {
            u16::from_be_bytes(pair)
        })
    };
    let u32_at = |at: usize| -> Option<u32> {
        let quad: [u8; 4] = tiff.get(at..at.saturating_add(4))?.try_into().ok()?;
        Some(if little {
            u32::from_le_bytes(quad)
        } else {
            u32::from_be_bytes(quad)
        })
    };
    if u16_at(2)? != 42 {
        return None;
    }
    let ifd = usize::try_from(u32_at(4)?).ok()?;
    let count = usize::from(u16_at(ifd)?);
    for index in 0..count {
        // Each entry is 12 bytes: tag, type, count, then the value (or an offset to it).
        let entry = ifd.saturating_add(2 + index * 12);
        if u16_at(entry)? != 0x0112 {
            continue;
        }
        // A SHORT of one value sits in the first two bytes of the value field.
        if u16_at(entry.saturating_add(2))? != 3 {
            return None;
        }
        return u8::try_from(u16_at(entry.saturating_add(8))?).ok();
    }
    None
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

    /// A JPEG with an APP1 "Exif" segment whose IFD0 holds one SHORT Orientation entry.
    fn jpeg_with_orientation(source: &RgbImage, value: u16) -> Vec<u8> {
        let plain = encode_jpeg(source, 100).unwrap();
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"MM\0*\0\0\0\x08");
        tiff.extend_from_slice(&1u16.to_be_bytes());
        tiff.extend_from_slice(&0x0112u16.to_be_bytes());
        tiff.extend_from_slice(&3u16.to_be_bytes());
        tiff.extend_from_slice(&1u32.to_be_bytes());
        tiff.extend_from_slice(&value.to_be_bytes());
        tiff.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        let mut body = b"Exif\0\0".to_vec();
        body.extend_from_slice(&tiff);
        let length = u16::try_from(body.len() + 2).unwrap();
        let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
        out.extend_from_slice(&length.to_be_bytes());
        out.extend_from_slice(&body);
        out.extend_from_slice(&plain[2..]);
        out
    }

    /// 40 px wide, 20 px tall: the left half red, the right half blue.
    fn split_source() -> RgbImage {
        RgbImage::from_fn(40, 20, |x, _| {
            if x < 20 {
                image::Rgb([220, 20, 20])
            } else {
                image::Rgb([20, 20, 220])
            }
        })
    }

    fn is_red(pixel: &image::Rgb<u8>) -> bool {
        pixel[0] > 150 && pixel[2] < 100
    }

    fn is_blue(pixel: &image::Rgb<u8>) -> bool {
        pixel[2] > 150 && pixel[0] < 100
    }

    fn decoded_payload(input: &[u8]) -> image::RgbImage {
        let uri = prepare_contact_photo(input).unwrap();
        image::load_from_memory(&payload(&uri).unwrap())
            .unwrap()
            .to_rgb8()
    }

    #[test]
    fn orientation_six_turns_the_pixels_clockwise() {
        let decoded = decoded_payload(&jpeg_with_orientation(&split_source(), 6));
        assert_eq!((decoded.width(), decoded.height()), (20, 40));
        // The red (left) half moves to the top when turned 90 degrees clockwise.
        assert!(is_red(decoded.get_pixel(10, 5)));
        assert!(is_blue(decoded.get_pixel(10, 35)));
    }

    #[test]
    fn orientation_eight_turns_the_pixels_counter_clockwise() {
        let decoded = decoded_payload(&jpeg_with_orientation(&split_source(), 8));
        assert_eq!((decoded.width(), decoded.height()), (20, 40));
        assert!(is_blue(decoded.get_pixel(10, 5)));
        assert!(is_red(decoded.get_pixel(10, 35)));
    }

    #[test]
    fn a_jpeg_without_an_orientation_keeps_its_shape() {
        let plain = encode_jpeg(&split_source(), 100).unwrap();
        let decoded = decoded_payload(&plain);
        assert_eq!((decoded.width(), decoded.height()), (40, 20));
        assert!(is_red(decoded.get_pixel(5, 10)));
    }

    #[test]
    fn a_truncated_exif_segment_reads_as_no_orientation() {
        let mut input = jpeg_with_orientation(&split_source(), 6);
        // Cut inside the APP1 segment: the reader stops at the bounds and falls back to 1.
        input.truncate(30);
        assert_eq!(orientation(&input), 1);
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
