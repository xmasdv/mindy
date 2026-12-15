//! Main-window placement persistence and safe multi-monitor restoration.
//!
//! Stores the normal (unmaximized) physical bounds and maximized flag in
//! `window-placement.json` inside the app config directory. On startup, the
//! saved bounds are validated against the currently attached monitors' work
//! areas so the window never opens off-screen or larger than its monitor.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, Position, Size, WebviewWindow};

const FILE_NAME: &str = "window-placement.json";
const DEFAULT_LOGICAL_SIZE: (u32, u32) = (1280, 800);
const MIN_LOGICAL_SIZE: (u32, u32) = (900, 560);
const SAVE_DEBOUNCE: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorWorkArea {
    pub rect: Rect,
    pub scale_factor: f64,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

impl Placement {
    fn from_state(rect: Rect, maximized: bool) -> Self {
        Self {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
            maximized,
        }
    }
}

fn scale_px(logical: u32, scale: f64) -> u32 {
    let factor = if scale.is_finite() && scale >= 0.5 {
        scale
    } else {
        1.0
    };
    (f64::from(logical) * factor).round().max(1.0) as u32
}

fn clamp_size(
    width: u32,
    height: u32,
    min_logical: (u32, u32),
    work: Rect,
    scale: f64,
) -> (u32, u32) {
    let min_w = scale_px(min_logical.0, scale).min(work.width);
    let min_h = scale_px(min_logical.1, scale).min(work.height);
    (
        width.clamp(min_w, work.width),
        height.clamp(min_h, work.height),
    )
}

fn center_on(work: Rect, width: u32, height: u32) -> Rect {
    let w = i32::try_from(width).unwrap_or(i32::MAX);
    let h = i32::try_from(height).unwrap_or(i32::MAX);
    let work_w = i32::try_from(work.width).unwrap_or(i32::MAX);
    let work_h = i32::try_from(work.height).unwrap_or(i32::MAX);
    Rect {
        x: work.x + (work_w - w) / 2,
        y: work.y + (work_h - h) / 2,
        width,
        height,
    }
}

fn intersection_size(a: Rect, b: Rect) -> (i64, i64) {
    let ax1 = i64::from(a.x);
    let ay1 = i64::from(a.y);
    let ax2 = ax1 + i64::from(a.width);
    let ay2 = ay1 + i64::from(a.height);
    let bx1 = i64::from(b.x);
    let by1 = i64::from(b.y);
    let bx2 = bx1 + i64::from(b.width);
    let by2 = by1 + i64::from(b.height);
    let w = (ax2.min(bx2) - ax1.max(bx1)).max(0);
    let h = (ay2.min(by2) - ay1.max(by1)).max(0);
    (w, h)
}

/// Computes the physical window rectangle to restore from `saved` bounds and
/// current monitor work areas.
///
/// - First run (`saved == None`): centered on the primary work area using
///   `default_size` scaled to that monitor and clamped to `[min_size, work]`.
/// - Saved rect overlapping a current monitor's work area enough: sizes clamped
///   to `[min_size, work]`, position clamped so the title area stays reachable.
/// - Saved rect off-screen or on a disconnected monitor: centered on the primary
///   work area with sizes clamped to `[min_size, primary_work]`.
pub fn restore_rect(
    saved: Option<Placement>,
    default_size: (u32, u32),
    min_size: (u32, u32),
    monitors: &[MonitorWorkArea],
) -> Option<Rect> {
    if monitors.is_empty() {
        return None;
    }
    let primary = monitors
        .iter()
        .find(|m| m.is_primary)
        .unwrap_or(&monitors[0]);

    let Some(saved) = saved.filter(|p| p.width > 0 && p.height > 0) else {
        let def_w = scale_px(default_size.0, primary.scale_factor);
        let def_h = scale_px(default_size.1, primary.scale_factor);
        let (w, h) = clamp_size(def_w, def_h, min_size, primary.rect, primary.scale_factor);
        return Some(center_on(primary.rect, w, h));
    };

    let saved_rect = Rect {
        x: saved.x,
        y: saved.y,
        width: saved.width,
        height: saved.height,
    };

    let best_monitor = monitors
        .iter()
        .filter_map(|m| {
            let (iw, ih) = intersection_size(saved_rect, m.rect);
            let req_w = i64::from(
                scale_px(100, m.scale_factor)
                    .min(saved.width)
                    .min(m.rect.width),
            );
            let req_h = i64::from(
                scale_px(40, m.scale_factor)
                    .min(saved.height)
                    .min(m.rect.height),
            );
            if iw >= req_w && ih >= req_h && iw > 0 && ih > 0 {
                Some((m, iw * ih))
            } else {
                None
            }
        })
        .max_by_key(|(_, area)| *area)
        .map(|(m, _)| m);

    let Some(monitor) = best_monitor else {
        let (w, h) = clamp_size(
            saved.width,
            saved.height,
            min_size,
            primary.rect,
            primary.scale_factor,
        );
        return Some(center_on(primary.rect, w, h));
    };

    let (w, h) = clamp_size(
        saved.width,
        saved.height,
        min_size,
        monitor.rect,
        monitor.scale_factor,
    );

    let title_margin = i32::try_from(scale_px(48, monitor.scale_factor).min(h)).unwrap_or(i32::MAX);
    let min_visible_x =
        i32::try_from(scale_px(120, monitor.scale_factor).min(w)).unwrap_or(i32::MAX);
    let w_i32 = i32::try_from(w).unwrap_or(i32::MAX);
    let work_w = i32::try_from(monitor.rect.width).unwrap_or(i32::MAX);
    let work_h = i32::try_from(monitor.rect.height).unwrap_or(i32::MAX);

    let min_x = monitor.rect.x - (w_i32 - min_visible_x);
    let max_x = (monitor.rect.x + work_w - min_visible_x).max(min_x);
    let min_y = monitor.rect.y;
    let max_y = (monitor.rect.y + work_h - title_margin).max(min_y);

    Some(Rect {
        x: saved.x.clamp(min_x, max_x),
        y: saved.y.clamp(min_y, max_y),
        width: w,
        height: h,
    })
}

#[derive(Default)]
struct PlacementState {
    normal: Option<Rect>,
    maximized: bool,
    pending_maximize: bool,
    dirty: bool,
}

/// Manages loading, restoring, and debounced atomic persistence of the main
/// window's placement.
pub struct WindowPlacement {
    path: PathBuf,
    inner: Mutex<PlacementState>,
    save_gen: AtomicU64,
}

impl WindowPlacement {
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join(FILE_NAME),
            inner: Mutex::new(PlacementState::default()),
            save_gen: AtomicU64::new(0),
        }
    }

    pub fn load(&self) -> Option<Placement> {
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => {
                crate::logging::log_note(
                    "-",
                    crate::logging::Stage::Startup,
                    "using default window placement",
                );
                return None;
            }
        };
        match serde_json::from_slice::<Placement>(&raw) {
            Ok(p) => Some(p),
            Err(_) => {
                crate::logging::log_note(
                    "-",
                    crate::logging::Stage::Startup,
                    "using default window placement",
                );
                None
            }
        }
    }

    /// Applies the restored normal geometry to the hidden main window before it
    /// is shown, and records whether it should be maximized on first show.
    pub fn apply_on_startup(&self, window: &WebviewWindow) {
        let saved = self.load();
        let primary_key = window
            .primary_monitor()
            .ok()
            .flatten()
            .map(|m| (*m.position(), *m.size()));
        let monitors: Vec<MonitorWorkArea> = window
            .available_monitors()
            .unwrap_or_default()
            .into_iter()
            .map(|m| {
                let work = *m.work_area();
                let is_primary = primary_key == Some((*m.position(), *m.size()));
                MonitorWorkArea {
                    rect: Rect {
                        x: work.position.x,
                        y: work.position.y,
                        width: work.size.width,
                        height: work.size.height,
                    },
                    scale_factor: m.scale_factor(),
                    is_primary,
                }
            })
            .collect();

        let Some(rect) = restore_rect(saved, DEFAULT_LOGICAL_SIZE, MIN_LOGICAL_SIZE, &monitors)
        else {
            return;
        };

        let _ = window.set_size(Size::Physical(PhysicalSize::new(rect.width, rect.height)));
        let _ = window.set_position(Position::Physical(PhysicalPosition::new(rect.x, rect.y)));

        let maximized = saved.is_some_and(|s| s.maximized);
        let mut guard = crate::state::lock(&self.inner);
        guard.normal = Some(rect);
        guard.maximized = maximized;
        guard.pending_maximize = maximized;
    }

    pub fn take_pending_maximize(&self) -> bool {
        let mut guard = crate::state::lock(&self.inner);
        std::mem::take(&mut guard.pending_maximize)
    }

    pub fn on_moved(&self, app: &AppHandle, window: &tauri::Window, pos: PhysicalPosition<i32>) {
        if !window.is_visible().unwrap_or(false)
            || window.is_minimized().unwrap_or(false)
            || window.is_maximized().unwrap_or(false)
        {
            return;
        }
        let Ok(size) = window.inner_size() else {
            return;
        };
        if size.width == 0 || size.height == 0 {
            return;
        }
        {
            let mut guard = crate::state::lock(&self.inner);
            guard.normal = Some(Rect {
                x: pos.x,
                y: pos.y,
                width: size.width,
                height: size.height,
            });
            guard.dirty = true;
        }
        self.schedule_save(app);
    }

    pub fn on_resized(&self, app: &AppHandle, window: &tauri::Window, size: PhysicalSize<u32>) {
        if !window.is_visible().unwrap_or(false) || window.is_minimized().unwrap_or(false) {
            return;
        }
        let maximized = window.is_maximized().unwrap_or(false);
        let changed = {
            let mut guard = crate::state::lock(&self.inner);
            let mut changed = guard.maximized != maximized;
            guard.maximized = maximized;
            if !maximized
                && size.width > 0
                && size.height > 0
                && let Ok(pos) = window.outer_position()
            {
                guard.normal = Some(Rect {
                    x: pos.x,
                    y: pos.y,
                    width: size.width,
                    height: size.height,
                });
                changed = true;
            }
            if changed {
                guard.dirty = true;
            }
            changed
        };
        if changed {
            self.schedule_save(app);
        }
    }

    fn schedule_save(&self, app: &AppHandle) {
        let generation = self.save_gen.fetch_add(1, Ordering::AcqRel) + 1;
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(SAVE_DEBOUNCE).await;
            if let Some(placement) = handle.try_state::<WindowPlacement>() {
                placement.save_if_generation(generation);
            }
        });
    }

    fn save_if_generation(&self, generation: u64) {
        if self.save_gen.load(Ordering::Acquire) == generation {
            self.flush();
        }
    }

    /// Writes pending placement changes atomically to disk immediately.
    pub fn flush(&self) {
        self.save_gen.fetch_add(1, Ordering::AcqRel);
        let snapshot = {
            let guard = crate::state::lock(&self.inner);
            if !guard.dirty {
                return;
            }
            guard
                .normal
                .map(|rect| Placement::from_state(rect, guard.maximized))
        };
        let Some(placement) = snapshot else {
            return;
        };
        if let Ok(json) = serde_json::to_vec_pretty(&placement)
            && crate::store::write_atomic(&self.path, &json).is_ok()
        {
            crate::state::lock(&self.inner).dirty = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    fn monitor(
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        scale: f64,
        is_primary: bool,
    ) -> MonitorWorkArea {
        MonitorWorkArea {
            rect: Rect {
                x,
                y,
                width,
                height,
            },
            scale_factor: scale,
            is_primary,
        }
    }

    #[test]
    fn first_run_centers_on_primary_work_area() {
        let monitors = [monitor(0, 0, 1920, 1032, 1.0, true)];
        let rect = restore_rect(None, (1280, 800), (900, 560), &monitors).unwrap();
        assert_eq!(
            rect,
            Rect {
                x: 320,
                y: 116,
                width: 1280,
                height: 800,
            }
        );
    }

    #[test]
    fn first_run_scales_default_size_at_125_and_150_percent() {
        let m125 = [monitor(0, 0, 2560, 1380, 1.25, true)];
        let r125 = restore_rect(None, (1280, 800), (900, 560), &m125).unwrap();
        assert_eq!(r125.width, 1600);
        assert_eq!(r125.height, 1000);
        assert_eq!(r125.x, 480);
        assert_eq!(r125.y, 190);

        // 150% on a 1920x1020 work area: 1280*1.5=1920, 800*1.5=1200 -> height clamped to 1020
        let m150 = [monitor(0, 0, 1920, 1020, 1.5, true)];
        let r150 = restore_rect(None, (1280, 800), (900, 560), &m150).unwrap();
        assert_eq!(r150.width, 1920);
        assert_eq!(r150.height, 1020);
        assert_eq!(r150.x, 0);
        assert_eq!(r150.y, 0);
    }

    #[test]
    fn normal_restore_keeps_valid_saved_bounds() {
        let monitors = [monitor(0, 0, 1920, 1032, 1.0, true)];
        let saved = Some(Placement {
            x: 150,
            y: 90,
            width: 1100,
            height: 700,
            maximized: false,
        });
        assert_eq!(
            restore_rect(saved, (1280, 800), (900, 560), &monitors).unwrap(),
            Rect {
                x: 150,
                y: 90,
                width: 1100,
                height: 700,
            }
        );
    }

    #[test]
    fn off_screen_saved_bounds_move_to_primary_centered() {
        let monitors = [monitor(0, 0, 1920, 1032, 1.0, true)];
        let saved = Some(Placement {
            x: 4000,
            y: 3000,
            width: 1100,
            height: 700,
            maximized: false,
        });
        assert_eq!(
            restore_rect(saved, (1280, 800), (900, 560), &monitors).unwrap(),
            Rect {
                x: 410,
                y: 166,
                width: 1100,
                height: 700,
            }
        );
    }

    #[test]
    fn disconnected_monitor_moves_to_primary_centered() {
        let monitors = [monitor(0, 0, 1920, 1032, 1.0, true)];
        let saved = Some(Placement {
            x: 2100,
            y: 100,
            width: 1200,
            height: 750,
            maximized: true,
        });
        assert_eq!(
            restore_rect(saved, (1280, 800), (900, 560), &monitors).unwrap(),
            Rect {
                x: 360,
                y: 141,
                width: 1200,
                height: 750,
            }
        );
    }

    #[test]
    fn too_big_for_current_monitor_clamps_size_and_keeps_title_reachable() {
        let monitors = [monitor(0, 0, 1280, 720, 1.0, true)];
        let saved = Some(Placement {
            x: 100,
            y: -40,
            width: 1920,
            height: 1080,
            maximized: false,
        });
        assert_eq!(
            restore_rect(saved, (1280, 800), (900, 560), &monitors).unwrap(),
            Rect {
                x: 100,
                y: 0,
                width: 1280,
                height: 720,
            }
        );
    }

    #[test]
    fn negative_coordinates_on_left_secondary_monitor_are_preserved() {
        let monitors = [
            monitor(-1920, 0, 1920, 1032, 1.0, false),
            monitor(0, 0, 2560, 1380, 1.25, true),
        ];
        let saved = Some(Placement {
            x: -1700,
            y: 120,
            width: 1280,
            height: 800,
            maximized: false,
        });
        assert_eq!(
            restore_rect(saved, (1280, 800), (900, 560), &monitors).unwrap(),
            Rect {
                x: -1700,
                y: 120,
                width: 1280,
                height: 800,
            }
        );
    }

    #[test]
    fn placement_round_trips_on_disk_and_ignores_corrupt_json() {
        let dir = TempDir::new();
        let store = WindowPlacement::new(&dir.0);
        assert_eq!(store.load(), None);

        let p = Placement {
            x: -1200,
            y: 80,
            width: 1280,
            height: 800,
            maximized: true,
        };
        crate::store::write_atomic(
            &dir.0.join(FILE_NAME),
            &serde_json::to_vec_pretty(&p).unwrap(),
        )
        .unwrap();
        assert_eq!(store.load(), Some(p));

        std::fs::write(dir.0.join(FILE_NAME), b"{broken").unwrap();
        assert_eq!(store.load(), None);
    }
}
