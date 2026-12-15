//! Contact photos. A photo goes through the signature-image pipeline (format
//! allow-list, pixel cap, re-encode), so metadata and SVG never reach the store.

use base64::Engine;

use crate::error::{AppError, AppResult};
use crate::signature_images::prepare_inline_image;

/// Largest input accepted before decoding.
pub const PHOTO_INPUT_BYTES: usize = 2 * 1024 * 1024;
/// Largest stored image after re-encoding.
pub const PHOTO_OUTPUT_BYTES: usize = 64 * 1024;
/// Widest stored image, in pixels.
const PHOTO_WIDTH: u32 = 256;

/// Validates, downscales and re-encodes a photo. Returns the `data:` URI that
/// the photo file holds.
pub fn prepare_contact_photo(bytes: &[u8]) -> AppResult<String> {
    if bytes.len() > PHOTO_INPUT_BYTES {
        return Err(AppError::TooLarge("the photo is over 2 MB".into()));
    }
    let image = prepare_inline_image(bytes, "photo", PHOTO_WIDTH)?;
    if payload(&image.src)?.len() > PHOTO_OUTPUT_BYTES {
        return Err(AppError::TooLarge(
            "the photo is over 64 KB after resizing".into(),
        ));
    }
    Ok(image.src)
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
    use crate::error::invalid;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([200, 30, 30, 255]));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn photo_over_input_limit_is_refused() {
        let err = prepare_contact_photo(&vec![0u8; PHOTO_INPUT_BYTES + 1]).unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::TooLarge);
    }

    #[test]
    fn svg_is_refused() {
        let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>x</script></svg>";
        let err = prepare_contact_photo(svg).unwrap_err();
        assert_eq!(err.detail().as_deref(), Some(invalid::IMAGE_UNSUPPORTED));
    }

    #[test]
    fn photo_output_is_reencoded_downscaled_and_capped() {
        let uri = prepare_contact_photo(&png(640, 320)).unwrap();
        assert!(uri.starts_with("data:image/"));
        let bytes = payload(&uri).unwrap();
        assert!(bytes.len() <= PHOTO_OUTPUT_BYTES);
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert!(decoded.width() <= PHOTO_WIDTH);
    }
}
