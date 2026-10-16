//! R12 (v2): vẽ lên màn hình lúc quay. Lớp vẽ (cửa sổ trong suốt, không lọt vào bản quay) phủ màn hình
//! chứa vùng quay và gửi từng nét theo tọa độ chuẩn hóa 0–1 của màn hình đó; ở đây đổi sang tọa độ của
//! khung bản quay theo kiểu vùng quay (toàn màn hình / vùng tự chọn / cửa sổ).

use crate::{CaptureTarget, targets::DisplayInfo};
use mochi_project::{Stroke, StrokePoint, StrokeTool, Ticks};
use serde::Deserialize;

/// Một nét gửi từ lớp vẽ.
#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StrokeInput {
    pub tool: StrokeTool,
    /// "#RRGGBB"
    pub color: String,
    /// Độ dày, % cạnh ngắn của màn hình.
    pub width: f64,
    /// Giây còn hiện sau khi vẽ xong; None = tới khi bấm "Xóa hết".
    pub hold_secs: Option<f64>,
    /// [x, y, mili giây từ lúc bắt đầu nét], x / y chuẩn hóa 0–1 theo màn hình.
    pub points: Vec<[f64; 3]>,
}

/// Hình chữ nhật pixel vật lý trên desktop ảo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Đổi tọa độ màn hình (chuẩn hóa) → khung bản quay (chuẩn hóa).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameMap {
    pub display: Rect,
    pub frame: Rect,
}

fn display_rect(d: &DisplayInfo) -> Rect {
    Rect { x: d.physical_x, y: d.physical_y, w: d.physical_width.max(1.0), h: d.physical_height.max(1.0) }
}

#[cfg(windows)]
pub fn window_rect(id: &str) -> Option<Rect> {
    use windows::Win32::{Foundation::{HWND, RECT}, UI::WindowsAndMessaging::GetWindowRect};
    let raw: u64 = id.parse().ok()?;
    let mut r = RECT::default();
    unsafe { GetWindowRect(HWND(raw as usize as *mut _), &mut r) }.ok()?;
    Some(Rect { x: r.left as f64, y: r.top as f64, w: (r.right - r.left).max(1) as f64, h: (r.bottom - r.top).max(1) as f64 })
}

#[cfg(not(windows))]
pub fn window_rect(_id: &str) -> Option<Rect> {
    None
}

/// Màn hình chứa vùng quay (cửa sổ: màn hình chứa tâm cửa sổ).
pub fn display_for(target: &CaptureTarget) -> Option<DisplayInfo> {
    let displays = crate::targets::list_displays();
    match target {
        CaptureTarget::Display { id } => displays.into_iter().find(|d| &d.id == id),
        CaptureTarget::Area { display_id, .. } => displays.into_iter().find(|d| &d.id == display_id),
        CaptureTarget::Window { id } => {
            let w = window_rect(id);
            let inside = |d: &DisplayInfo| {
                w.is_some_and(|w| {
                    let r = display_rect(d);
                    let (cx, cy) = (w.x + w.w / 2.0, w.y + w.h / 2.0);
                    cx >= r.x && cx < r.x + r.w && cy >= r.y && cy < r.y + r.h
                })
            };
            displays.iter().find(|d| inside(d)).cloned().or_else(|| displays.into_iter().next())
        }
    }
}

impl FrameMap {
    pub fn for_target(target: &CaptureTarget) -> Option<Self> {
        let d = display_for(target)?;
        let display = display_rect(&d);
        let frame = match target {
            CaptureTarget::Display { .. } => display,
            CaptureTarget::Area { x, y, width, height, .. } => {
                // Vùng tự chọn tính theo tọa độ logic của màn hình.
                let k = d.physical_width / d.logical_width.max(1.0);
                Rect { x: display.x + x * k, y: display.y + y * k, w: (width * k).max(1.0), h: (height * k).max(1.0) }
            }
            CaptureTarget::Window { id } => window_rect(id)?,
        };
        Some(Self { display, frame })
    }

    /// Điểm chuẩn hóa theo màn hình → chuẩn hóa theo khung bản quay.
    pub fn point(&self, x: f64, y: f64) -> (f64, f64) {
        let (px, py) = (self.display.x + x * self.display.w, self.display.y + y * self.display.h);
        ((px - self.frame.x) / self.frame.w, (py - self.frame.y) / self.frame.h)
    }

    /// Nét từ lớp vẽ → nét của bản quay, bắt đầu lúc `start` giây.
    pub fn stroke(&self, input: &StrokeInput, start: f64) -> Stroke {
        let short = |r: &Rect| r.w.min(r.h);
        let width = (input.width * short(&self.display) / short(&self.frame)).clamp(0.1, 5.0);
        let color = if crate::config_color_ok(&input.color) { input.color.clone() } else { "#E2557B".into() };
        Stroke {
            id: uuid::Uuid::new_v4().to_string(),
            start: Ticks::from_secs(start),
            tool: input.tool,
            color,
            width,
            hold: input.hold_secs.map(|h| Ticks::from_secs(h.clamp(0.5, 600.0))),
            cleared_at: None,
            hidden: false,
            points: input
                .points
                .iter()
                .map(|p| {
                    let (x, y) = self.point(p[0], p[1]);
                    StrokePoint { x, y, t: Ticks::from_secs(p[2].max(0.0) / 1000.0) }
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_and_window_mapping() {
        // Màn hình 2560×1440 ở (1920, 0); vùng quay = nửa phải.
        let m = FrameMap { display: Rect { x: 1920.0, y: 0.0, w: 2560.0, h: 1440.0 }, frame: Rect { x: 3200.0, y: 0.0, w: 1280.0, h: 1440.0 } };
        assert_eq!(m.point(0.75, 0.5), (0.5, 0.5));
        assert_eq!(m.point(0.5, 0.0), (0.0, 0.0));
        let s = m.stroke(&StrokeInput { tool: StrokeTool::Pen, color: "#00FF00".into(), width: 0.5, hold_secs: Some(3.0), points: vec![[0.75, 0.5, 0.0], [0.8, 0.5, 250.0]] }, 4.0);
        assert_eq!((s.start, s.points[1].t, s.points.len()), (Ticks::from_secs(4.0), Ticks::from_secs(0.25), 2));
        assert!((s.width - 0.5 * 1440.0 / 1280.0).abs() < 1e-9);
    }
}
