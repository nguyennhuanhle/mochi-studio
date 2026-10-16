//! E28 / B8 (v2): che bám theo vật thể. Người dùng khoanh vật thể trên một khung; app bám theo nó qua các
//! khung sau bằng khớp mẫu (tương quan chuẩn hóa NCC trên ảnh xám thu nhỏ, dò quanh vị trí cũ, 3 tỉ lệ),
//! cập nhật mẫu từ từ khi khớp tốt (vật thể đổi dáng chậm). Độ khớp tụt dưới ngưỡng → "mất dấu": dừng ở
//! khung cuối còn thấy (ca lỗi E28). Không cần model.

/// Ảnh xám.
#[derive(Clone)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub px: Vec<f32>,
}

impl Gray {
    pub fn from_rgba(rgba: &[u8], w: u32, h: u32) -> Self {
        let px = rgba.chunks_exact(4).map(|p| p[0] as f32 * 0.299 + p[1] as f32 * 0.587 + p[2] as f32 * 0.114).collect();
        Self { w: w as usize, h: h as usize, px }
    }

    /// Lấy mẫu song tuyến vùng [x, y, w, h] (pixel) về cỡ `tw`×`th`.
    fn sample(&self, x: f32, y: f32, w: f32, h: f32, tw: usize, th: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(tw * th);
        for j in 0..th {
            for i in 0..tw {
                let sx = (x + (i as f32 + 0.5) * w / tw as f32 - 0.5).clamp(0.0, (self.w - 1) as f32);
                let sy = (y + (j as f32 + 0.5) * h / th as f32 - 0.5).clamp(0.0, (self.h - 1) as f32);
                let (x0, y0) = (sx.floor() as usize, sy.floor() as usize);
                let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
                let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
                let p = |x: usize, y: usize| self.px[y * self.w + x];
                out.push((p(x0, y0) * (1.0 - fx) + p(x1, y0) * fx) * (1.0 - fy) + (p(x0, y1) * (1.0 - fx) + p(x1, y1) * fx) * fy);
            }
        }
        out
    }
}

/// Tương quan chuẩn hóa (−1…1) của hai mẫu cùng cỡ.
fn ncc(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len() as f32;
    let (ma, mb) = (a.iter().sum::<f32>() / n, b.iter().sum::<f32>() / n);
    let (mut num, mut da, mut db) = (0f32, 0f32, 0f32);
    for (x, y) in a.iter().zip(b) {
        let (p, q) = (x - ma, y - mb);
        num += p * q;
        da += p * p;
        db += q * q;
    }
    if da < 1e-3 || db < 1e-3 {
        // Vùng phẳng: so độ sáng trung bình.
        return if (ma - mb).abs() < 8.0 { 0.8 } else { 0.0 };
    }
    num / (da * db).sqrt()
}

/// Ngưỡng coi là còn bám được.
pub const LOST: f32 = 0.5;

pub struct Tracker {
    /// Hộp hiện tại (pixel của ảnh đang bám): x, y, w, h.
    pub rect: [f32; 4],
    template: Vec<f32>,
    tw: usize,
    th: usize,
}

impl Tracker {
    /// `rect` chuẩn hóa 0–1 trên khung đầu.
    pub fn new(first: &Gray, rect: [f32; 4]) -> Self {
        let r = [rect[0] * first.w as f32, rect[1] * first.h as f32, (rect[2] * first.w as f32).max(4.0), (rect[3] * first.h as f32).max(4.0)];
        // Mẫu ~32 điểm theo cạnh dài (đủ chi tiết, tính nhanh).
        let k = 32.0 / r[2].max(r[3]);
        let (tw, th) = (((r[2] * k).round() as usize).max(6), ((r[3] * k).round() as usize).max(6));
        let template = first.sample(r[0], r[1], r[2], r[3], tw, th);
        Self { rect: r, template, tw, th }
    }

    /// Bám sang khung mới. Trả về độ khớp (≥ `LOST` = còn bám); hộp cập nhật khi còn bám.
    pub fn step(&mut self, frame: &Gray) -> f32 {
        let [x, y, w, h] = self.rect;
        let reach = w.max(h) * 0.75 + 8.0;
        let mut best = (f32::MIN, x, y, 1.0f32);
        for &s in &[0.94f32, 1.0, 1.06] {
            let (sw, sh) = (w * s, h * s);
            let (cx, cy) = (x + w / 2.0, y + h / 2.0);
            // Dò thô (bước 3 px) rồi tinh (1 px) quanh điểm tốt nhất.
            let mut local = (f32::MIN, cx, cy);
            let step = 3.0;
            let mut dy = -reach;
            while dy <= reach {
                let mut dx = -reach;
                while dx <= reach {
                    let c = ncc(&self.template, &frame.sample(cx + dx - sw / 2.0, cy + dy - sh / 2.0, sw, sh, self.tw, self.th));
                    if c > local.0 {
                        local = (c, cx + dx, cy + dy);
                    }
                    dx += step;
                }
                dy += step;
            }
            for fy in -2..=2 {
                for fx in -2..=2 {
                    let (px, py) = (local.1 + fx as f32, local.2 + fy as f32);
                    let c = ncc(&self.template, &frame.sample(px - sw / 2.0, py - sh / 2.0, sw, sh, self.tw, self.th));
                    if c > local.0 {
                        local = (c, px, py);
                    }
                }
            }
            // Ưu tiên giữ tỉ lệ cũ khi gần bằng nhau (tránh co giãn trôi).
            let score = local.0 - if s == 1.0 { 0.0 } else { 0.01 };
            if score > best.0 {
                best = (score, local.1, local.2, s);
            }
        }
        let (score, cx, cy, s) = best;
        if score >= LOST {
            let (nw, nh) = (w * s, h * s);
            self.rect = [cx - nw / 2.0, cy - nh / 2.0, nw, nh];
            if score > 0.75 {
                let fresh = frame.sample(self.rect[0], self.rect[1], nw, nh, self.tw, self.th);
                for (t, f) in self.template.iter_mut().zip(fresh) {
                    *t = *t * 0.9 + f * 0.1;
                }
            }
        }
        score
    }

    /// Hộp chuẩn hóa 0–1 trên khung cỡ `w`×`h`.
    pub fn norm(&self, w: usize, h: usize) -> [f32; 4] {
        [self.rect[0] / w as f32, self.rect[1] / h as f32, self.rect[2] / w as f32, self.rect[3] / h as f32]
    }
}

/// Kết quả bám: vùng (x0, y0, x1, y1 chuẩn hóa 0–1 theo khung) ở các mốc giây trên timeline.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ObjectTrack {
    pub start: f64,
    /// Mốc cuối còn bám được.
    pub end: f64,
    /// Chỉ giữ các mẫu có dời chỗ / đổi cỡ (đủ để dựng keyframe), luôn có mẫu đầu và cuối.
    pub samples: Vec<(f64, [f32; 4])>,
    /// Mất dấu ở giây này (None = bám tới hết `end` yêu cầu).
    pub lost_at: Option<f64>,
}

/// Bám vùng `rect` (x0, y0, x1, y1 chuẩn hóa) từ giây `start` tới `end`, mỗi `step` giây một khung.
/// `frame(t)` trả RGBA + cỡ; `hold` bật (đang quay) → chờ; `cancel` → lỗi "cancelled".
#[allow(clippy::too_many_arguments)]
pub fn follow(
    start: f64,
    end: f64,
    step: f64,
    rect: [f32; 4],
    mut frame: impl FnMut(f64) -> Option<(Vec<u8>, u32, u32)>,
    cancel: &std::sync::atomic::AtomicBool,
    hold: &std::sync::atomic::AtomicBool,
    mut progress: impl FnMut(f32),
) -> anyhow::Result<ObjectTrack> {
    use std::sync::atomic::Ordering;
    let [x0, y0, x1, y1] = rect;
    anyhow::ensure!(x1 > x0 && y1 > y0, "vùng rỗng");
    let (img, w, h) = frame(start).ok_or_else(|| anyhow::anyhow!("không dựng được khung"))?;
    let first = Gray::from_rgba(&img, w, h);
    let mut tracker = Tracker::new(&first, [x0, y0, x1 - x0, y1 - y0]);
    let as_box = |t: &Tracker, w: usize, h: usize| {
        let [x, y, bw, bh] = t.norm(w, h);
        [x, y, x + bw, y + bh]
    };
    let mut all = vec![(start, rect)];
    let mut lost_at = None;
    let mut t = start + step;
    while t <= end + 1e-6 {
        while hold.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        anyhow::ensure!(!cancel.load(Ordering::Relaxed), "cancelled");
        let Some((img, fw, fh)) = frame(t) else { break };
        let g = Gray::from_rgba(&img, fw, fh);
        if tracker.step(&g) < LOST {
            lost_at = Some(t);
            break;
        }
        all.push((t, as_box(&tracker, g.w, g.h)));
        progress(((t - start) / (end - start).max(1e-3) * 100.0).min(99.0) as f32);
        t += step;
    }
    // Rút gọn: giữ mẫu khi tâm dời > 0,2 % hoặc cỡ đổi > 1 % so với mẫu giữ trước; luôn giữ mẫu cuối.
    let mut samples: Vec<(f64, [f32; 4])> = vec![all[0]];
    for (i, s) in all.iter().enumerate().skip(1) {
        let k = samples.last().unwrap().1;
        let b = s.1;
        let moved = ((b[0] + b[2]) - (k[0] + k[2])).abs() / 2.0 > 0.002 || ((b[1] + b[3]) - (k[1] + k[3])).abs() / 2.0 > 0.002;
        let resized = ((b[2] - b[0]) / (k[2] - k[0]).max(1e-4) - 1.0).abs() > 0.01;
        if moved || resized || i == all.len() - 1 {
            samples.push(*s);
        }
    }
    progress(100.0);
    let end = all.last().map_or(start, |s| s.0);
    Ok(ObjectTrack { start, end, samples, lost_at })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nền nhiễu + "logo" (ô vuông kẻ caro) di chuyển chéo 3 px / khung, sau 20 khung biến mất.
    fn frame(k: usize) -> Gray {
        let (w, h) = (320usize, 180usize);
        let mut px = vec![0f32; w * h];
        let mut s: u32 = 99;
        for p in px.iter_mut() {
            s = s.wrapping_mul(1_103_515_245).wrapping_add(12345);
            *p = 90.0 + (s >> 26) as f32;
        }
        if k < 20 {
            let (ox, oy) = (40 + 3 * k, 30 + 2 * k);
            for y in 0..24 {
                for x in 0..24 {
                    px[(oy + y) * w + ox + x] = if (x / 6 + y / 6) % 2 == 0 { 250.0 } else { 20.0 };
                }
            }
        }
        Gray { w, h, px }
    }

    #[test]
    fn follows_moving_object_and_reports_loss() {
        let f0 = frame(0);
        let mut t = Tracker::new(&f0, [40.0 / 320.0, 30.0 / 180.0, 24.0 / 320.0, 24.0 / 180.0]);
        for k in 1..20 {
            let c = t.step(&frame(k));
            assert!(c > LOST, "khung {k}: {c}");
            assert!((t.rect[0] - (40 + 3 * k) as f32).abs() <= 2.0 && (t.rect[1] - (30 + 2 * k) as f32).abs() <= 2.0, "khung {k}: {:?}", t.rect);
        }
        assert!(t.step(&frame(25)) < LOST);
    }

    #[test]
    fn follow_reports_loss_and_thins_samples() {
        let rgba = |g: &Gray| g.px.iter().flat_map(|&v| [v as u8, v as u8, v as u8, 255]).collect::<Vec<u8>>();
        let none = std::sync::atomic::AtomicBool::new(false);
        let r = follow(
            0.0,
            3.0,
            0.1,
            [40.0 / 320.0, 30.0 / 180.0, 64.0 / 320.0, 54.0 / 180.0],
            |t| {
                let g = frame((t * 10.0).round() as usize);
                Some((rgba(&g), 320, 180))
            },
            &none,
            &none,
            |_| {},
        )
        .unwrap();
        // Vật thể biến mất ở khung 20 (2,0 s).
        assert_eq!(r.lost_at.map(|t| (t * 10.0).round()), Some(20.0));
        assert!((r.end - 1.9).abs() < 1e-6);
        let last = r.samples.last().unwrap().1;
        assert!((last[0] * 320.0 - (40.0 + 57.0)).abs() <= 2.0, "{last:?}");
    }
}
