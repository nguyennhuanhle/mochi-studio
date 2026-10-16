//! `RecordingFx` (của Mochi) → `cap_project::ProjectConfiguration` (của Cap).
//!
//! Timeline đưa cho Cap là "đồng nhất": các segment bản quay nối tiếp nhau với tốc độ 1, nên thời
//! gian của Cap = thời gian TRONG MEDIA của bản quay. Cắt / tốc độ / vị trí trên timeline do
//! Mochi lo; Cap chỉ vẽ nền, khung, zoom, con trỏ, webcam tại một thời điểm trong media.

use cap_project::{
    AspectRatio, BackgroundBlurMode, BackgroundSource, BorderConfiguration, CameraShape as CapCameraShape,
    CameraXPosition, CameraYPosition, ChromaKeyConfig, CursorType, KeyboardData, KeyboardSettings,
    CornerStyle, GlideDirection, ProjectConfiguration, SceneMode, SceneSegment, ScreenMovementSpring,
    StyleOverrides, StyleSegment, TimelineConfiguration, TimelineSegment, ZoomMode, ZoomSegment as CapZoom,
};
use mochi_project::{
    BackgroundKind, CameraBackground, CameraLayout, CameraShape, ClickEffect, Corner, CursorStyle, KeysPosition,
    BackgroundFx, RecordingFx, StyleBlock, ZoomSpeed, ZoomTarget,
};

pub fn to_cap_config(
    fx: &RecordingFx,
    canvas: (u32, u32),
    segment_secs: &[f64],
    has_camera: bool,
) -> ProjectConfiguration {
    let mut c = ProjectConfiguration::default();
    c.aspect_ratio = aspect_for(canvas);

    // E07: nền + khung
    let bg = &fx.background;
    apply_background(&mut c.background, bg);
    c.screen_motion_blur = bg.motion_blur.clamp(0.0, 1.0) as f32;

    // E06: con trỏ
    c.cursor.hide = fx.cursor.hidden;
    c.cursor.hide_when_idle = fx.cursor.hide_when_idle;
    c.cursor.size = fx.cursor.size.clamp(50.0, 300.0).round() as u32;
    c.cursor.raw = !fx.cursor.smooth;
    c.cursor.ripple.enabled = fx.cursor.click_effect == ClickEffect::Ripple;
    // E06 (v1): nhòe khi di chuyển (tùy chọn, mặc định tắt) và bộ con trỏ thay thế (macOS / Windows).
    // E20 (v2): nghiêng con trỏ theo hướng di chuyển (mức mặc định của Cap) khi bật.
    c.cursor.motion_blur = fx.cursor.motion_blur.clamp(0.0, 1.0) as f32;
    c.cursor.rotation_amount = if fx.cursor.tilt { 0.15 } else { 0.0 };
    c.cursor.base_rotation = 0.0;
    match fx.cursor.style {
        CursorStyle::Recorded => {
            c.cursor.use_svg = false;
            c.cursor.set_cursor_type(CursorType::Auto);
        }
        CursorStyle::MacOs => {
            c.cursor.use_svg = true;
            c.cursor.set_cursor_type(CursorType::MacOS);
        }
        CursorStyle::Windows => {
            c.cursor.use_svg = true;
            c.cursor.set_cursor_type(CursorType::Windows);
        }
    }
    // R13 / E06: highlight con trỏ (vá Cap `[MOCHI]`, vẽ dưới con trỏ, theo zoom, ẩn theo con trỏ).
    let h = fx.cursor.highlight.clone().clamped();
    let rgb = hex(&h.color);
    c.cursor.highlight = cap_project::CursorHighlightConfig {
        enabled: h.enabled,
        color: rgb,
        opacity: (h.opacity / 100.0) as f32,
        size: (h.size / 100.0) as f32,
    };

    // E08: webcam
    let cam = &fx.camera;
    c.camera.hide = !cam.visible || !has_camera;
    c.camera.mirror = cam.mirror;
    c.camera.size = cam.size.clamp(10.0, 50.0) as f32;
    // E20 (v2): cỡ webcam khi màn hình zoom (Cap nội suy theo mức zoom). 70 % = mặc định cũ của Cap.
    c.camera.scale_during_zoom = (cam.zoom_scale.clamp(30.0, 100.0) / 100.0) as f32;
    // E08: vị trí tự do (renderer Cap kẹp để webcam luôn nằm trọn trong khung).
    c.camera.manual_position = cam.position.map(|p| cap_project::XY::new(p.x.clamp(0.0, 1.0), p.y.clamp(0.0, 1.0)));
    (c.camera.position.x, c.camera.position.y) = match cam.corner {
        Corner::TopLeft => (CameraXPosition::Left, CameraYPosition::Top),
        Corner::TopRight => (CameraXPosition::Right, CameraYPosition::Top),
        Corner::BottomLeft => (CameraXPosition::Left, CameraYPosition::Bottom),
        Corner::BottomRight => (CameraXPosition::Right, CameraYPosition::Bottom),
    };
    match cam.shape {
        CameraShape::Circle => {
            c.camera.shape = CapCameraShape::Square;
            c.camera.rounding = 100.0;
            c.camera.rounding_type = CornerStyle::Rounded;
        }
        CameraShape::Rounded => {
            c.camera.shape = CapCameraShape::Square;
            c.camera.rounding = 30.0;
            c.camera.rounding_type = CornerStyle::Squircle;
        }
        CameraShape::Source => {
            c.camera.shape = CapCameraShape::Source;
            c.camera.rounding = 20.0;
        }
    }

    // E08 (v1): nền webcam (tách người bằng model chạy trên máy) + chroma key.
    c.camera.background_blur.mode = match cam.background {
        CameraBackground::Keep => BackgroundBlurMode::Off,
        CameraBackground::Blur => BackgroundBlurMode::Light,
        CameraBackground::StrongBlur => BackgroundBlurMode::Heavy,
        CameraBackground::Remove => BackgroundBlurMode::Remove,
    };
    c.camera.chroma_key = cam.chroma.enabled.then(|| ChromaKeyConfig {
        color: hex(&cam.chroma.color),
        tolerance: (cam.chroma.tolerance / 100.0).clamp(0.01, 1.0) as f32,
    });

    // R09 (v1): overlay phím bấm từ dữ liệu đã ghi.
    if fx.keys.enabled {
        let mut settings = KeyboardSettings::default();
        settings.enabled = true;
        settings.size = fx.keys.size.clamp(20.0, 120.0) as u32;
        settings.position = match fx.keys.position {
            KeysPosition::BottomCenter => "bottom-center",
            KeysPosition::BottomLeft => "bottom-left",
            KeysPosition::BottomRight => "bottom-right",
            KeysPosition::TopCenter => "top-center",
        }
        .into();
        c.keyboard = Some(KeyboardData { settings });
    }

    c.camera.border = Some(BorderConfiguration {
        enabled: cam.border,
        width: cam.border_width.clamp(0.5, 10.0) as f32,
        color: hex(&cam.border_color),
        opacity: 100.0,
    });

    // E05: độ mượt chuyển động zoom
    c.screen_movement_spring = match fx.zoom.speed {
        ZoomSpeed::Slow => ScreenMovementSpring { stiffness: 110.0, damping: 38.0, mass: 3.0 },
        ZoomSpeed::Mellow => ScreenMovementSpring::default(),
        ZoomSpeed::Quick => ScreenMovementSpring { stiffness: 340.0, damping: 42.0, mass: 1.6 },
    };

    // Timeline đồng nhất + zoom + đoạn ẩn webcam (đều theo thời gian trong media).
    let segments = segment_secs
        .iter()
        .enumerate()
        .scan(0.0f64, |acc, (i, d)| {
            let seg = TimelineSegment {
                recording_clip: i as u32,
                timescale: 1.0,
                start: 0.0,
                end: *d,
                name: None,
                speed_audio_mode: None,
                volume: None,
                hide_cursor: None,
            };
            *acc += d;
            Some(seg)
        })
        .collect();
    let zoom_segments = fx
        .zoom
        .segments
        .iter()
        .filter(|z| z.end > z.start)
        .map(|z| CapZoom {
            start: z.start.secs(),
            end: z.end.secs(),
            amount: z.amount.clamp(1.0, 5.0),
            mode: match z.target {
                ZoomTarget::Follow => ZoomMode::Auto,
                ZoomTarget::Fixed { x, y } => ZoomMode::Manual {
                    x: x.clamp(0.0, 1.0) as f32,
                    y: y.clamp(0.0, 1.0) as f32,
                },
            },
            glide_direction: GlideDirection::None,
            glide_speed: 0.5,
            instant_animation: false,
            edge_snap_ratio: 0.25,
        })
        .collect();
    // E08: bố cục cả clip (v1) + các đoạn ẩn webcam (ẩn thắng bố cục), không chồng nhau.
    let total: f64 = segment_secs.iter().sum();
    let mut ranges = cam.hidden_ranges.clone();
    // E24 (v2): tự ẩn webcam khi im lặng lâu (đoạn tính từ tiếng nói đã phân tích của mic).
    if cam.smart.hide_when_silent && cam.smart.analyzed {
        ranges.extend(cam.smart.silent_ranges(mochi_project::Ticks::from_secs(total)));
    }
    let mut hidden: Vec<(f64, f64)> = ranges
        .iter()
        .filter(|r| r.end > r.start)
        .map(|r| (r.start.secs().max(0.0), r.end.secs().min(total.max(r.end.secs()))))
        .collect();
    hidden.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Gộp đoạn chồng nhau (ẩn tay + ẩn khi im lặng).
    let mut merged: Vec<(f64, f64)> = vec![];
    for (s, e) in hidden {
        match merged.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => merged.push((s, e)),
        }
    }
    let hidden = merged;
    let scene = |start: f64, end: f64, mode: SceneMode| SceneSegment {
        start,
        end,
        mode,
        split_layout: None,
        transition_in: 0.25,
        transition_out: 0.25,
    };
    let base = match cam.layout {
        CameraLayout::Pip => None,
        CameraLayout::CameraOnly => Some(SceneMode::CameraOnly),
        CameraLayout::Split => Some(SceneMode::SplitScreen),
        CameraLayout::Floating => Some(SceneMode::Floating),
    };
    let mut scene_segments = Vec::new();
    let mut at = 0.0;
    for (s, e) in &hidden {
        if let Some(mode) = base
            && *s > at
        {
            scene_segments.push(scene(at, *s, mode));
        }
        scene_segments.push(scene(*s, *e, SceneMode::HideCamera));
        at = at.max(*e);
    }
    if let Some(mode) = base
        && total > at
    {
        scene_segments.push(scene(at, total, mode));
    }
    let mut timeline = c.timeline.take().unwrap_or_else(empty_timeline);
    timeline.segments = segments;
    timeline.zoom_segments = zoom_segments;
    timeline.scene_segments = scene_segments;
    // E27 (v2): dải kiểu; E24 (v2): webcam né con trỏ — đều là style segment của Cap.
    let mut styles = style_segments(fx, &c);
    if cam.smart.avoid_cursor && cam.smart.analyzed {
        styles.extend(avoid_segments(fx, &c, canvas));
    }
    timeline.style_segments = styles;
    c.timeline = Some(timeline);
    // E24 (v2): khung cắt webcam bám mặt.
    if cam.smart.frame_face && cam.smart.analyzed {
        c.mochi_camera_framing = cam.smart.framing.iter().map(|p| [p.t as f32, p.x, p.y, p.size]).collect();
    }
    c
}

/// Nền + khung (E07) vào cấu hình nền của Cap.
fn apply_background(out: &mut cap_project::BackgroundConfiguration, bg: &BackgroundFx) {
    match bg.kind {
        BackgroundKind::None => {
            out.source = BackgroundSource::Color { value: [0, 0, 0], alpha: 255 };
            out.padding = 0.0;
            out.rounding = 0.0;
            out.shadow = 0.0;
        }
        BackgroundKind::Color => out.source = BackgroundSource::Color { value: hex(&bg.color), alpha: 255 },
        BackgroundKind::Gradient => {
            out.source = BackgroundSource::Gradient {
                from: hex(&bg.color),
                to: hex(&bg.color2),
                angle: bg.angle,
                noise_intensity: None,
                noise_scale: None,
                animated: None,
                animation_speed: None,
            };
        }
        BackgroundKind::Image => out.source = BackgroundSource::Image { path: bg.image.as_ref().map(|p| p.display().to_string()) },
        // E21 (v2): gradient động — mẫu trong danh mục của Cap; tùy chọn dùng hai màu thương hiệu.
        BackgroundKind::Animated => {
            static CATALOG: std::sync::OnceLock<Vec<cap_project::AnimatedGradientConfig>> = std::sync::OnceLock::new();
            let presets = CATALOG.get_or_init(|| cap_project::animated_gradient_catalog().templates.into_iter().map(|t| t.config).collect());
            let mut config = presets.get(bg.animated_preset as usize).cloned().unwrap_or_default();
            if bg.animated_brand {
                let (a, b) = (hex(&bg.color), hex(&bg.color2));
                config.color_stops = (0..5)
                    .map(|i| {
                        let t = i as f32 / 4.0;
                        let mix = |k: usize| (a[k] as f32 + (b[k] as f32 - a[k] as f32) * t).round() as u16;
                        cap_project::AnimatedGradientStop { color: [mix(0), mix(1), mix(2)], position: t }
                    })
                    .collect();
            }
            out.source = BackgroundSource::AnimatedGradient { config };
        }
    }
    if bg.kind != BackgroundKind::None {
        out.padding = bg.padding.clamp(0.0, 40.0);
        out.rounding = bg.rounding.clamp(0.0, 100.0);
        out.shadow = bg.shadow.clamp(0.0, 100.0) as f32;
    }
}

/// Bước nội suy trong đoạn chuyển (Cap đổi kiểu theo đoạn, không tự chuyển mượt → chia nhỏ ~30 bước / giây).
const STEPS_PER_SEC: f64 = 30.0;

fn lerp_hex(a: &str, b: &str, u: f64) -> String {
    let (x, y) = (hex(a), hex(b));
    let m = |k: usize| (x[k] as f64 + (y[k] as f64 - x[k] as f64) * u).round().clamp(0.0, 255.0) as u8;
    format!("#{:02X}{:02X}{:02X}", m(0), m(1), m(2))
}

/// Kiểu nằm giữa `a` và `b` (u = 0 → a, 1 → b): số nội suy; loại nền / ảnh đổi ở giữa; màu trộn khi cùng loại.
fn lerp_bg(a: &BackgroundFx, b: &BackgroundFx, u: f64) -> BackgroundFx {
    let frame = |x: &BackgroundFx| if x.kind == BackgroundKind::None { (0.0, 0.0, 0.0) } else { (x.padding, x.rounding, x.shadow) };
    let (fa, fb) = (frame(a), frame(b));
    let mut out = if u < 0.5 { a.clone() } else { b.clone() };
    if a.kind == b.kind {
        out.color = lerp_hex(&a.color, &b.color, u);
        out.color2 = lerp_hex(&a.color2, &b.color2, u);
        out.angle = (a.angle as f64 + (b.angle as f64 - a.angle as f64) * u).round() as u16;
    }
    if out.kind != BackgroundKind::None {
        out.padding = fa.0 + (fb.0 - fa.0) * u;
        out.rounding = fa.1 + (fb.1 - fa.1) * u;
        out.shadow = fa.2 + (fb.2 - fa.2) * u;
    }
    out
}

/// Một trạng thái kiểu: nền + cỡ / ẩn con trỏ.
#[derive(Clone)]
struct Look {
    bg: BackgroundFx,
    cursor_size: f64,
    cursor_hidden: bool,
}

fn look_of(fx: &RecordingFx, block: Option<&StyleBlock>) -> Look {
    match block {
        Some(s) => Look { bg: s.background.clone(), cursor_size: s.cursor_size.unwrap_or(fx.cursor.size), cursor_hidden: fx.cursor.hidden || s.cursor_hidden },
        None => Look { bg: fx.background.clone(), cursor_size: fx.cursor.size, cursor_hidden: fx.cursor.hidden },
    }
}

fn look_segment(c: &ProjectConfiguration, start: f64, end: f64, look: &Look, name: &str) -> StyleSegment {
    let mut background = c.background.clone();
    apply_background(&mut background, &look.bg);
    let mut cursor = c.cursor.clone();
    cursor.size = look.cursor_size.clamp(50.0, 300.0).round() as u32;
    cursor.hide = look.cursor_hidden;
    StyleSegment {
        start,
        end,
        track: 0,
        enabled: true,
        name: name.into(),
        overrides: StyleOverrides { background: Some(background), cursor: Some(cursor), ..Default::default() },
    }
}

/// Chia [start, end) thành các bước nội suy `from` → `to`.
fn ramp(c: &ProjectConfiguration, start: f64, end: f64, from: &Look, to: &Look, out: &mut Vec<StyleSegment>) {
    let n = ((end - start) * STEPS_PER_SEC).ceil().max(1.0) as usize;
    for k in 0..n {
        let (a, b) = (start + (end - start) * k as f64 / n as f64, start + (end - start) * (k + 1) as f64 / n as f64);
        let u = (k as f64 + 0.5) / n as f64;
        // Dịu đầu dịu cuối.
        let e = u * u * (3.0 - 2.0 * u);
        let look = Look {
            bg: lerp_bg(&from.bg, &to.bg, e),
            cursor_size: from.cursor_size + (to.cursor_size - from.cursor_size) * e,
            cursor_hidden: if e < 0.5 { from.cursor_hidden } else { to.cursor_hidden },
        };
        out.push(look_segment(c, a, b, &look, "mochi-style-ramp"));
    }
}

/// E27 (v2): khối kiểu → style segment của Cap, kèm bước chuyển mượt ở hai đầu (từ / về kiểu của clip,
/// hoặc thẳng sang khối kề sát).
fn style_segments(fx: &RecordingFx, c: &ProjectConfiguration) -> Vec<StyleSegment> {
    let mut out = vec![];
    let blocks = &fx.styles;
    let adjacent = |a: &StyleBlock, b: &StyleBlock| (b.start.secs() - a.end.secs()).abs() < 1e-3;
    for (i, s) in blocks.iter().enumerate() {
        let (start, end) = (s.start.secs(), s.end.secs());
        let tr = s.transition.clamp(0.0, 2.0).min((end - start) / 2.0);
        let prev = (i > 0 && adjacent(&blocks[i - 1], s)).then(|| &blocks[i - 1]);
        let next = blocks.get(i + 1).filter(|n| adjacent(s, n));
        let here = look_of(fx, Some(s));
        let mut hold_start = start;
        if tr > 0.0 {
            ramp(c, start, start + tr, &look_of(fx, prev), &here, &mut out);
            hold_start = start + tr;
        }
        let hold_end = if next.is_none() && tr > 0.0 { end - tr } else { end };
        if hold_end > hold_start {
            out.push(look_segment(c, hold_start, hold_end, &here, "mochi-style"));
        }
        if next.is_none() && tr > 0.0 {
            ramp(c, end - tr, end, &here, &look_of(fx, None), &mut out);
        }
    }
    out
}

/// Tâm webcam (0–1) khi đặt ở `corner` — đúng công thức góc của renderer Cap (lề 50 px theo khung 1080,
/// cạnh = cạnh ngắn × cỡ + lề), để vị trí tự do khớp hẳn vị trí theo góc (không giật ở cuối đoạn trượt).
fn corner_point(corner: Corner, canvas: (u32, u32), size_pct: f64) -> (f64, f64) {
    let (w, h) = (canvas.0.max(2) as f64, canvas.1.max(2) as f64);
    let pad = 50.0 * h / 1080.0;
    let side = w.min(h) * size_pct.clamp(10.0, 50.0) / 100.0 + pad;
    let (l, r) = ((pad + side / 2.0) / w, (w - pad - side / 2.0) / w);
    let (t, b) = ((pad + side / 2.0) / h, (h - pad - side / 2.0) / h);
    match corner {
        Corner::TopLeft => (l, t),
        Corner::TopRight => (r, t),
        Corner::BottomLeft => (l, b),
        Corner::BottomRight => (r, b),
    }
}

/// E24 (v2): webcam né con trỏ — trong mỗi đoạn webcam dời sang góc khác, trượt 0,3 s mỗi đầu.
fn avoid_segments(fx: &RecordingFx, c: &ProjectConfiguration, canvas: (u32, u32)) -> Vec<StyleSegment> {
    let cam = &fx.camera;
    let corner_point = |k: Corner| corner_point(k, canvas, cam.size);
    let home = cam.position.map(|p| (p.x, p.y)).unwrap_or_else(|| corner_point(cam.corner));
    let seg = |start: f64, end: f64, (x, y): (f64, f64)| {
        let mut camera = c.camera.clone();
        camera.manual_position = Some(cap_project::XY::new(x, y));
        StyleSegment { start, end, track: 1, enabled: true, name: "mochi-avoid".into(), overrides: StyleOverrides { camera: Some(camera), ..Default::default() } }
    };
    let mut out = vec![];
    for r in &cam.smart.avoid {
        let (start, end) = (r.start.secs(), r.end.secs());
        if end <= start {
            continue;
        }
        let to = corner_point(r.corner);
        let tr = 0.3f64.min((end - start) / 2.0);
        let n = (tr * STEPS_PER_SEC).ceil().max(1.0) as usize;
        let lerp = |a: (f64, f64), b: (f64, f64), u: f64| {
            let e = u * u * (3.0 - 2.0 * u);
            (a.0 + (b.0 - a.0) * e, a.1 + (b.1 - a.1) * e)
        };
        for k in 0..n {
            let (a, b) = (start + tr * k as f64 / n as f64, start + tr * (k + 1) as f64 / n as f64);
            out.push(seg(a, b, lerp(home, to, (k as f64 + 0.5) / n as f64)));
        }
        if end - tr > start + tr {
            out.push(seg(start + tr, end - tr, to));
        }
        for k in 0..n {
            let (a, b) = (end - tr + tr * k as f64 / n as f64, end - tr + tr * (k + 1) as f64 / n as f64);
            out.push(seg(a, b, lerp(to, home, (k as f64 + 0.5) / n as f64)));
        }
    }
    out
}

fn empty_timeline() -> TimelineConfiguration {
    serde_json::from_value(serde_json::json!({ "segments": [], "zoomSegments": [] }))
        .expect("timeline rỗng hợp lệ")
}

/// Tỉ lệ khung Cap gần nhất với canvas (E09). Không khớp tỉ lệ nào → để Cap tự theo bản quay.
fn aspect_for((w, h): (u32, u32)) -> Option<AspectRatio> {
    let r = w as f64 / h.max(1) as f64;
    [
        (16.0 / 9.0, AspectRatio::Wide),
        (9.0 / 16.0, AspectRatio::Vertical),
        (1.0, AspectRatio::Square),
        (4.0 / 3.0, AspectRatio::Classic),
        (3.0 / 4.0, AspectRatio::Tall),
    ]
    .into_iter()
    .find(|(a, _)| (a - r).abs() < 0.02)
    .map(|(_, ar)| ar)
}

fn hex(s: &str) -> [u16; 3] {
    let s = s.trim_start_matches('#');
    let v = u32::from_str_radix(s, 16).unwrap_or(0);
    [((v >> 16) & 0xff) as u16, ((v >> 8) & 0xff) as u16, (v & 0xff) as u16]
}
