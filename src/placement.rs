//! Geometry belongs to the native viewport, independently of its open tables.
use eframe::egui::{
    Context, Pos2, Rect, Vec2, ViewportBuilder, ViewportCommand, ViewportInfo, vec2,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const MIN: Vec2 = vec2(500., 480.);
const DELAY: Duration = Duration::from_millis(500);

// Logical OS units (independent of the application's zoom). Wayland may
// report the content size but neither window position nor decoration extents.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Bounds {
    position: Option<[f32; 2]>,
    size: [f32; 2],
    decoration: [f32; 2],
    scale: f32,
    maximized: bool,
}

impl Bounds {
    fn standard(slot: usize) -> Self {
        Self {
            position: None,
            size: if slot == 0 {
                [1220., 780.]
            } else {
                [1100., 710.]
            },
            decoration: [0.; 2],
            scale: 1.,
            maximized: false,
        }
    }

    // egui applies its zoom to both position and size during creation.
    fn builder(self, zoom: f32) -> ViewportBuilder {
        let size = Vec2::from(self.size);
        let mut builder = ViewportBuilder::default()
            .with_inner_size(size / zoom)
            .with_min_inner_size(MIN.min(size) / zoom);
        if let Some(pos) = self.position {
            builder = builder.with_position(Pos2::from(pos) / zoom);
        }
        builder
    }

    fn read(path: &Path) -> Option<Self> {
        let meta = path.symlink_metadata().ok()?;
        if !meta.is_file() || meta.len() > 4096 {
            return None;
        }
        let b: Self = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        b.valid().then_some(b)
    }

    fn valid(self) -> bool {
        self.position
            .is_none_or(|p| p.iter().all(|v| v.abs() < 1_000_000.))
            && self.size.iter().all(|v| (1. ..=32768.).contains(v))
            && self.decoration.iter().all(|v| (0. ..=512.).contains(v))
            && (0.25..=16.).contains(&self.scale)
    }

    fn write(self, path: &Path) -> std::io::Result<()> {
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(&serde_json::to_vec(&self)?)?;
        file.persist(path)?;
        Ok(())
    }

    fn capture(&mut self, v: &ViewportInfo, screen: Vec2, zoom: f32) {
        if v.minimized == Some(true) || v.fullscreen == Some(true) {
            return;
        }
        if v.maximized == Some(true) {
            self.maximized = true;
            return;
        }
        let size = v.inner_rect.map_or(screen, |r| r.size());
        let bounds = Self {
            position: v.outer_rect.map(|r| (r.min * zoom).into()),
            size: (size * zoom).into(),
            decoration: v.outer_rect.map_or([0.; 2], |r| {
                ((r.size() - size).max(Vec2::ZERO) * zoom).into()
            }),
            scale: v.native_pixels_per_point.unwrap_or(1.),
            maximized: false,
        };
        if bounds.valid() {
            *self = bounds;
        }
    }

    fn fit(&mut self, work: Rect) {
        let available = (work.size() - Vec2::from(self.decoration)).max(Vec2::splat(1.));
        let size = Vec2::from(self.size).max(MIN).min(available);
        self.size = size.into();
        if let Some(p) = self.position {
            let max = work.min + (available - size);
            self.position = Some(Pos2::from(p).clamp(work.min, max).into());
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn work_area(_: Bounds) -> Option<Rect> {
    // Leave screen selection and positioning constraints to the OS.
    None
}

#[cfg(windows)]
fn work_area(b: Bounds) -> Option<Rect> {
    use windows_sys::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromRect},
        UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
    };
    let [x, y] = b.position?;
    let physical = |v: f32| (v * b.scale).round() as i32;
    let rect = RECT {
        left: physical(x),
        top: physical(y),
        right: physical(x + b.size[0]),
        bottom: physical(y + b.size[1]),
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dx, mut dy) = (0, 0);
    // SAFETY: all pointers refer to local values. Use the monitor handle
    // only for these queries and fall back to the primary if disconnected.
    unsafe {
        let monitor = MonitorFromRect(&rect, MONITOR_DEFAULTTOPRIMARY);
        if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) < 0 || dx == 0 {
            return None;
        }
    }
    let work = info.rcWork;
    let point = |x: i32, y: i32| eframe::egui::pos2(x as f32, y as f32) * (96. / dx as f32);
    Some(Rect::from_min_max(
        point(work.left, work.top),
        point(work.right, work.bottom),
    ))
}

#[cfg(target_os = "linux")]
fn work_area(b: Bounds) -> Option<Rect> {
    // X11's root spans all outputs. Don't clamp a second display to the
    // dimensions of the first. Wayland delegates positioning to the compositor.
    use x11rb::connection::Connection as _;
    b.position?;
    let (conn, index) = x11rb::connect(None).ok()?;
    let root = &conn.setup().roots[index];
    let size = vec2(root.width_in_pixels as f32, root.height_in_pixels as f32);
    Some(Rect::from_min_size(Default::default(), size / b.scale))
}

#[derive(Default)]
pub(crate) struct Placement {
    pub slot: usize,
    path: Option<PathBuf>,
    // Fixed at creation. Recomputing this on repaint could undo a resize.
    pub builder: ViewportBuilder,
    current: Option<Bounds>,
    changed: Option<Instant>,
    restore: Option<Bounds>,
}

impl Placement {
    pub fn load(slot: usize, zoom: f32) -> Self {
        let path = crate::updates::data_dir()
            .filter(|_| !cfg!(test))
            .map(|dir| {
                dir.join(if slot == 0 {
                    "window.json".into()
                } else {
                    format!("window-{slot}.json")
                })
            });
        let saved = path.as_deref().and_then(Bounds::read);
        let mut initial = saved;
        if let Some(b) = &mut initial {
            if let Some(area) = work_area(*b) {
                b.fit(area);
            } else {
                b.size = Vec2::from(b.size).max(MIN).into();
            }
        }
        Self {
            slot,
            path,
            builder: initial
                .unwrap_or_else(|| Bounds::standard(slot))
                .builder(zoom),
            current: saved,
            restore: initial,
            changed: None,
        }
    }

    pub fn track(&mut self, ctx: &Context) {
        if self.path.is_none() {
            return;
        }
        let zoom = ctx.zoom_factor();
        if let Some(initial) = self.restore.take() {
            // Only now do we know winit's actual X11 scale. A higher scale
            // can put the saved coordinates entirely outside the root.
            #[cfg(target_os = "linux")]
            if let Some(scale) = ctx.native_pixels_per_point()
                && scale != initial.scale
                && let Some(work) = work_area(Bounds { scale, ..initial })
            {
                let mut corrected = initial;
                corrected.fit(work);
                if corrected.size != initial.size {
                    let size = Vec2::from(corrected.size);
                    ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(MIN.min(size) / zoom));
                    ctx.send_viewport_cmd(ViewportCommand::InnerSize(size / zoom));
                }
                if corrected.position != initial.position
                    && let Some(pos) = corrected.position
                {
                    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::from(pos) / zoom));
                }
            }
            // Maximize after creating the normal window so Restore can recover it.
            if initial.maximized {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
                return;
            }
        }
        let mut next = self.current.unwrap_or_else(|| Bounds::standard(self.slot));
        ctx.input(|i| next.capture(i.viewport(), i.screen_rect().size(), zoom));
        if self.current != Some(next) {
            self.current = Some(next);
            self.changed = Some(Instant::now());
        }
        if let Some(changed) = self.changed {
            let wait = DELAY.saturating_sub(changed.elapsed());
            if wait.is_zero() {
                self.flush();
            } else {
                ctx.request_repaint_after(wait);
            }
        }
    }

    fn flush(&mut self) {
        if self.changed.take().is_some()
            && let (Some(path), Some(current)) = (&self.path, self.current)
        {
            let _ = current.write(path);
        }
    }
}

impl Drop for Placement {
    fn drop(&mut self) {
        self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    fn normal() -> Bounds {
        Bounds {
            position: Some([-1100., 90.]),
            size: [960., 620.],
            decoration: [12., 38.],
            scale: 1.5,
            maximized: false,
        }
    }

    #[test]
    fn zoom_and_minimize_do_not_replace_normal_bounds() {
        let mut b = normal();
        let mut v = ViewportInfo {
            outer_rect: Some(Rect::from_min_size(pos2(-550., 45.), vec2(486., 329.))),
            inner_rect: Some(Rect::from_min_size(pos2(-547., 61.), vec2(480., 310.))),
            native_pixels_per_point: Some(1.5),
            ..Default::default()
        };
        b.capture(&v, Vec2::ZERO, 2.);
        assert_eq!(b, normal());
        let reopened = b.builder(2.);
        assert_eq!(reopened.position, v.outer_rect.map(|r| r.min));
        assert_eq!(reopened.inner_size, v.inner_rect.map(|r| r.size()));
        v.maximized = Some(true);
        v.inner_rect = None;
        v.outer_rect = None;
        b.capture(&v, vec2(1920., 1080.), 1.);
        v.maximized = Some(false);
        v.minimized = Some(true);
        b.capture(&v, Vec2::ZERO, 1.);
        assert_eq!(
            b,
            Bounds {
                maximized: true,
                ..normal()
            }
        );
        v.minimized = Some(false);
        b.capture(&v, vec2(700., 500.), 1.);
        assert_eq!(b.position, None);
        assert_eq!(b.size, [700., 500.]);
        assert!(!b.maximized);
    }

    #[test]
    fn fit_preserves_left_display_and_recovers_on_smaller_screen() {
        let mut b = normal();
        b.fit(Rect::from_min_size(pos2(-1280., 0.), vec2(1280., 1024.)));
        assert_eq!(b, normal());
        b.fit(Rect::from_min_size(pos2(0., 30.), vec2(900., 640.)));
        assert_eq!(b.position, Some([0., 30.]));
        assert_eq!(b.size, [888., 602.]);
    }

    #[test]
    fn closing_during_debounce_saves_and_invalid_records_are_ignored() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("window.json");
        fs::write(&path, "{")?;
        assert_eq!(Bounds::read(&path), None);
        let mut p = Placement::default();
        p.path = Some(path.clone());
        p.current = Some(normal());
        p.changed = Some(Instant::now());
        drop(p);
        assert_eq!(Bounds::read(&path), Some(normal()));
        Bounds {
            size: [-5., 0.],
            ..normal()
        }
        .write(&path)?;
        assert_eq!(Bounds::read(&path), None);
        Ok(())
    }
}
