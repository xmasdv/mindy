//! Unread count badge for the Windows taskbar icon (an overlay icon), drawn with
//! the avatar rasterizer and its built-in glyph font; no image dependency.

use crate::notifications::{Disc, encode_png, render};

/// Side of the overlay image in pixels (Windows scales it for the DPI).
pub const BADGE_SIZE: u32 = 32;

/// Badge red, #D13438.
const RED: [u8; 3] = [0xd1, 0x34, 0x38];

/// The label inside the badge: the number, or "99+" beyond 99; `None` for 0.
pub fn badge_text(count: u32) -> Option<String> {
    match count {
        0 => None,
        1..=99 => Some(count.to_string()),
        _ => Some("99+".to_string()),
    }
}

/// RGBA8 pixels of the badge (`BADGE_SIZE` square); `None` when there is nothing to show.
pub fn badge_rgba(count: u32) -> Option<Vec<u8>> {
    let text = badge_text(count)?;
    let text_height = match text.chars().count() {
        1 => 26.0,
        2 => 20.0,
        _ => 15.0,
    };
    let disc = Disc {
        cx: 24.0,
        cy: 24.0,
        r: 24.0,
        color: RED,
        ring: 0.0,
        ring_color: RED,
        initials: Some(&text),
        text_height,
        bold: true,
    };
    Some(render(&[disc], BADGE_SIZE))
}

/// The badge as PNG bytes.
pub fn badge_png(count: u32) -> Option<Vec<u8>> {
    badge_rgba(count).map(|pixels| encode_png(&pixels, BADGE_SIZE))
}

/// Shows (or, for 0, removes) the overlay badge on the main window's taskbar icon.
#[cfg(windows)]
pub fn apply(app: &tauri::AppHandle, count: u32) -> Result<(), String> {
    use tauri::Manager;
    let Some(window) = app.get_webview_window(crate::shell::MAIN_WINDOW) else {
        return Ok(());
    };
    let icon =
        badge_rgba(count).map(|rgba| tauri::image::Image::new_owned(rgba, BADGE_SIZE, BADGE_SIZE));
    window.set_overlay_icon(icon).map_err(|e| e.to_string())
}

/// Sets (or, for 0, clears) the unread count badge on the macOS Dock icon.
#[cfg(target_os = "macos")]
pub fn apply(app: &tauri::AppHandle, count: u32) -> Result<(), String> {
    use tauri::Manager;
    let Some(window) = app.get_webview_window(crate::shell::MAIN_WINDOW) else {
        return Ok(());
    };
    let badge = (count > 0).then(|| i64::from(count));
    window.set_badge_count(badge).map_err(|e| e.to_string())
}

/// Other platforms have no taskbar or Dock badge here.
#[cfg(not(any(windows, target_os = "macos")))]
pub fn apply(_app: &tauri::AppHandle, _count: u32) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_size(png: &[u8]) -> (u32, u32) {
        (
            u32::from_be_bytes(png[16..20].try_into().unwrap()),
            u32::from_be_bytes(png[20..24].try_into().unwrap()),
        )
    }

    #[test]
    fn counts_render_valid_pngs_with_an_opaque_center() {
        for count in [1u32, 9, 42, 99, 150] {
            let png = badge_png(count).expect("a badge");
            assert_eq!(
                &png[..8],
                &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a],
                "count {count}"
            );
            assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
            assert_eq!(png_size(&png), (BADGE_SIZE, BADGE_SIZE));
            let rgba = badge_rgba(count).unwrap();
            assert_eq!(rgba.len(), (BADGE_SIZE * BADGE_SIZE * 4) as usize);
            let mid = ((BADGE_SIZE / 2 * BADGE_SIZE + BADGE_SIZE / 2) * 4) as usize;
            assert_eq!(rgba[mid + 3], 255, "center of {count} is opaque");
            assert_eq!(rgba[3], 0, "corner of {count} is transparent");
        }
    }

    #[test]
    fn the_badge_is_red_with_white_digits() {
        let rgba = badge_rgba(1).unwrap();
        let px: Vec<[u8; 3]> = rgba
            .chunks(4)
            .filter(|p| p[3] == 255)
            .map(|p| [p[0], p[1], p[2]])
            .collect();
        assert!(px.contains(&RED));
        assert!(px.contains(&[255, 255, 255]));
    }

    #[test]
    fn large_counts_are_capped_and_zero_shows_nothing() {
        assert_eq!(badge_text(99).as_deref(), Some("99"));
        assert_eq!(badge_text(100).as_deref(), Some("99+"));
        assert_eq!(badge_rgba(150), badge_rgba(100));
        assert_eq!(badge_text(0), None);
        assert!(badge_rgba(0).is_none());
        assert!(badge_png(0).is_none());
    }
}
