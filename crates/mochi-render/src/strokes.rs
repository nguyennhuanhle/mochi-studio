//! R12 (v2): nét vẽ lúc quay — chọn nét đang hiện tại một thời điểm (vẽ dần như lúc vẽ thật, mờ dần khi
//! hết thời gian hiện) và vẽ bằng tiny-skia ra một ảnh RGBA chỉ bao quanh các nét.

use crate::shapes::Raster;
use mochi_project::{Stroke, StrokeTool, Ticks};
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Transform};

/// Nét đã đổi sang pixel của khung bản quay (sau zoom).
#[derive(Debug, Clone, PartialEq)]
pub struct RenderedStroke {
    pub tool: StrokeTool,
    pub rgb: [u8; 3],
    pub alpha: f32,
    /// Độ dày (pixel).
    pub width: f32,
    pub points: Vec<[f32; 2]>,
}

/// Các nét hiện tại `t` (thời gian trong media), mỗi nét kèm độ hiện và các điểm đã vẽ tới lúc đó.
pub fn visible(strokes: &[Stroke], t: Ticks) -> Vec<(&Stroke, f32, Vec<[f64; 2]>)> {
    strokes
        .iter()
        .filter_map(|s| {
            let a = s.alpha_at(t);
            if a <= 0.0 {
                return None;
            }
            let elapsed = t - s.start;
            let pts: Vec<[f64; 2]> = s.points.iter().filter(|p| p.t <= elapsed).map(|p| [p.x, p.y]).collect();
            (!pts.is_empty()).then_some((s, a, pts))
        })
        .collect()
}

pub fn hex_rgb(c: &str) -> [u8; 3] {
    let v = |i: usize| u8::from_str_radix(c.get(i..i + 2).unwrap_or("ff"), 16).unwrap_or(255);
    [v(1), v(3), v(5)]
}

/// Vẽ các nét (pixel khung) ra ảnh nhỏ nhất bao quanh chúng; `center` = tâm ảnh trên khung.
pub fn rasterize(strokes: &[RenderedStroke]) -> Option<Raster> {
    let pad = strokes.iter().map(|s| s.width * if s.tool == StrokeTool::Highlighter { 3.0 } else { 1.0 } * 3.0 + 4.0).fold(4.0f32, f32::max);
    let (mut minx, mut miny, mut maxx, mut maxy) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in strokes.iter().flat_map(|s| s.points.iter()) {
        minx = minx.min(p[0]);
        miny = miny.min(p[1]);
        maxx = maxx.max(p[0]);
        maxy = maxy.max(p[1]);
    }
    if minx > maxx {
        return None;
    }
    let (ox, oy) = (minx - pad, miny - pad);
    let (w, h) = (((maxx - minx) + pad * 2.0).ceil() as u32, ((maxy - miny) + pad * 2.0).ceil() as u32);
    let mut pm = Pixmap::new(w.clamp(1, 8192), h.clamp(1, 8192))?;
    for s in strokes {
        let a = (s.alpha.clamp(0.0, 1.0) * if s.tool == StrokeTool::Highlighter { 0.4 } else { 1.0 } * 255.0) as u8;
        let mut paint = Paint::default();
        paint.set_color_rgba8(s.rgb[0], s.rgb[1], s.rgb[2], a);
        paint.anti_alias = true;
        let width = if s.tool == StrokeTool::Highlighter { s.width * 3.0 } else { s.width };
        let st = tiny_skia::Stroke {
            width: width.max(0.5),
            line_cap: if s.tool == StrokeTool::Highlighter { LineCap::Square } else { LineCap::Round },
            line_join: LineJoin::Round,
            ..Default::default()
        };
        let pt = |p: &[f32; 2]| (p[0] - ox, p[1] - oy);
        let (first, last) = (pt(&s.points[0]), pt(s.points.last().unwrap()));
        let mut pb = PathBuilder::new();
        match s.tool {
            StrokeTool::Pen | StrokeTool::Highlighter => {
                pb.move_to(first.0, first.1);
                if s.points.len() == 1 {
                    pb.line_to(first.0 + 0.01, first.1);
                }
                for p in &s.points[1..] {
                    let (x, y) = pt(p);
                    pb.line_to(x, y);
                }
            }
            StrokeTool::Rectangle => {
                let (l, t, r, b) = (first.0.min(last.0), first.1.min(last.1), first.0.max(last.0), first.1.max(last.1));
                pb.move_to(l, t);
                pb.line_to(r, t);
                pb.line_to(r, b);
                pb.line_to(l, b);
                pb.close();
            }
            StrokeTool::Arrow => {
                let (dx, dy) = (last.0 - first.0, last.1 - first.1);
                let len = (dx * dx + dy * dy).sqrt().max(1e-3);
                let (ux, uy) = (dx / len, dy / len);
                let head = (width * 4.0).max(12.0).min(len);
                pb.move_to(first.0, first.1);
                pb.line_to(last.0 - ux * head * 0.6, last.1 - uy * head * 0.6);
                if let Some(path) = pb.finish() {
                    pm.stroke_path(&path, &paint, &st, Transform::identity(), None);
                }
                let (px, py) = (-uy, ux);
                let base = (last.0 - ux * head, last.1 - uy * head);
                let mut hb = PathBuilder::new();
                hb.move_to(last.0, last.1);
                hb.line_to(base.0 + px * head * 0.55, base.1 + py * head * 0.55);
                hb.line_to(base.0 - px * head * 0.55, base.1 - py * head * 0.55);
                hb.close();
                if let Some(path) = hb.finish() {
                    pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
                }
                continue;
            }
        }
        if let Some(path) = pb.finish() {
            pm.stroke_path(&path, &paint, &st, Transform::identity(), None);
        }
    }
    let rgba = pm
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    Some(Raster { width: pm.width(), height: pm.height(), rgba, center: [ox + w as f32 / 2.0, oy + h as f32 / 2.0] })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mochi_project::StrokePoint;

    #[test]
    fn progressive_and_fade() {
        let s = Stroke {
            id: "a".into(),
            start: Ticks::from_secs(1.0),
            tool: StrokeTool::Pen,
            color: "#FF0000".into(),
            width: 0.5,
            hold: Some(Ticks::from_secs(2.0)),
            cleared_at: None,
            hidden: false,
            points: (0..=10).map(|i| StrokePoint { x: i as f64 / 10.0, y: 0.5, t: Ticks::from_secs(i as f64 * 0.1) }).collect(),
        };
        let v = |t: f64| visible(std::slice::from_ref(&s), Ticks::from_secs(t)).first().map(|(_, a, p)| ((*a * 100.0).round() / 100.0, p.len()));
        assert_eq!(v(0.9), None); // chưa vẽ
        assert_eq!(v(1.45), Some((1.0, 5))); // đang vẽ: 5 điểm đầu
        assert_eq!(v(3.0), Some((1.0, 11))); // vẽ xong, đang hiện
        assert_eq!(v(4.2), Some((0.5, 11))); // mờ dần (0,4 s cuối, giữa chừng)
        assert_eq!(v(4.5), None);
        let r = rasterize(&[RenderedStroke { tool: StrokeTool::Pen, rgb: [255, 0, 0], alpha: 1.0, width: 4.0, points: vec![[10.0, 10.0], [110.0, 10.0]] }]).unwrap();
        assert!(r.width >= 100 && r.height < 60, "{}×{}", r.width, r.height);
        assert!(r.rgba.chunks(4).any(|p| p[0] == 255 && p[3] == 255));
    }
}
