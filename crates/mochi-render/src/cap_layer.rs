//! Clip bản quay vẽ bằng renderer của Cap (nền, khung, zoom lò xo, con trỏ, webcam) trên CHÍNH
//! wgpu device của Mochi, rồi đưa texture kết quả vào compositor nhiều track.
//! Cần bản vá `[MOCHI] render_frame_to_texture` trong vendor/cap (xem PROVENANCE.md).

use crate::{GpuContext, GpuFrame, fx_map};
use cap_editor::SegmentMedia;
use cap_project::{CursorEvents, CursorMoveEvent, ProjectConfiguration, StudioRecordingMeta, XY};
use cap_rendering::{
    CapRenderSession, PrecomputedCursorTimeline, ProjectRecordingsMeta, ProjectUniforms,
    RenderVideoConstants, RendererLayers, SharedWgpuDevice, ZoomTransformTimeline,
    spring_mass_damper::SpringMassDamperSimulationConfig,
};
use mochi_project::{MediaItem, RecordingFx, Ticks};
use std::{path::Path, sync::Arc};

pub struct CapRecordingLayer {
    constants: RenderVideoConstants,
    layers: RendererLayers,
    session: CapRenderSession,
    segments: Vec<SegmentMedia>,
    segment_secs: Vec<f64>,
    has_camera: bool,
    /// Cấu hình Cap hiện tại + khóa (fx, canvas) để biết khi nào phải dựng lại timeline zoom/cursor.
    config: ProjectConfiguration,
    key: Option<(RecordingFx, (u32, u32), Option<(Ticks, Ticks)>)>,
    /// Dữ liệu con trỏ từng segment đưa cho renderer (có thể đã chỉnh cho E20 "quay về vị trí đầu").
    cursor_events: Vec<Arc<CursorEvents>>,
    zoom: Vec<ZoomTransformTimeline>,
    cursor: Vec<PrecomputedCursorTimeline>,
    fps: u32,
    /// Vị trí con trỏ (pixel khung vừa render, sau zoom) + độ hiện — cho spotlight / kính lúp (E06 v1).
    last_cursor: Option<([f64; 2], f32)>,
    /// R12 (v2): nét vẽ đang hiện của frame vừa render, đã đổi sang pixel khung đầu ra (sau zoom).
    last_strokes: Vec<crate::strokes::RenderedStroke>,
}

impl CapRecordingLayer {
    pub async fn open(gpu: &GpuContext, item: &MediaItem, dir: &Path) -> anyhow::Result<Self> {
        let recording_meta = cap_project::RecordingMeta::load_for_project(dir)
            .map_err(|e| anyhow::anyhow!("recording-meta.json: {e}"))?;
        let studio: StudioRecordingMeta = recording_meta
            .studio_meta()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("không phải bản quay studio"))?;
        let segments = cap_editor::create_segments_without_audio(&recording_meta, &studio, false)
            .await
            .map_err(|e| anyhow::anyhow!(e))?;
        let render_segments = ProjectRecordingsMeta::new(&recording_meta.project_path, &studio)
            .map_err(|e| anyhow::anyhow!(e))?
            .segments;
        let has_camera = item.recording.as_ref().is_some_and(|r| r.has_camera);
        let fps = item.video.map_or(30.0, |v| v.fps).round().clamp(24.0, 60.0) as u32;
        let shared = SharedWgpuDevice {
            instance: gpu.instance.clone(),
            adapter: gpu.adapter.clone(),
            device: gpu.device.clone(),
            queue: gpu.queue.clone(),
            is_software_adapter: false,
        };
        let constants =
            RenderVideoConstants::new_with_device(shared, &render_segments, recording_meta, studio)
                .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        let mut layers = RendererLayers::new_with_options(&gpu.device, &gpu.queue, false);
        let defaults = ProjectConfiguration::default();
        layers.preload_cursor_assets(&constants, defaults.cursor.use_svg, defaults.cursor.cursor_type());
        let session = CapRenderSession::new(&gpu.device, 16, 16);
        let segment_secs = item
            .recording
            .as_ref()
            .map(|r| r.segments.iter().map(|t| t.secs()).collect())
            .unwrap_or_default();
        Ok(Self {
            constants,
            layers,
            session,
            segments,
            segment_secs,
            has_camera,
            config: defaults,
            key: None,
            cursor_events: vec![],
            zoom: vec![],
            cursor: vec![],
            fps,
            last_cursor: None,
            last_strokes: vec![],
        })
    }

    fn total_secs(&self) -> f64 {
        self.segment_secs.iter().sum()
    }

    /// Cập nhật cấu hình khi hiệu ứng hoặc canvas đổi (dựng lại timeline zoom / con trỏ).
    /// `window` = đoạn media của clip khi bật "con trỏ quay về vị trí đầu" (E20).
    fn ensure_config(&mut self, fx: &RecordingFx, canvas: (u32, u32), window: Option<(Ticks, Ticks)>) {
        if self.key.as_ref().is_some_and(|(f, c, w)| f == fx && *c == canvas && *w == window) {
            return;
        }
        self.cursor_events = self.segments.iter().map(|s| s.cursor.clone()).collect();
        if let Some((a, b)) = window {
            self.return_to_start(a.secs(), b.secs());
        }
        self.config = fx_map::to_cap_config(fx, canvas, &self.segment_secs, self.has_camera);
        // R09 (v1): overlay phím bấm — gom sự kiện phím của từng segment thành đoạn hiển thị (thời gian
        // trong media, các segment nối liền).
        if let Some(kb) = &self.config.keyboard
            && let Some(timeline) = self.config.timeline.as_mut()
        {
            let s = &kb.settings;
            let mut offset = 0.0;
            timeline.keyboard_segments = self
                .segments
                .iter()
                .zip(&self.segment_secs)
                .flat_map(|(seg, len)| {
                    let mut ks = cap_project::group_key_events(
                        &seg.keyboard,
                        s.grouping_threshold_ms,
                        s.linger_duration as f64 * 1000.0,
                        s.show_modifiers,
                        s.show_special_keys,
                    );
                    for k in &mut ks {
                        k.start += offset;
                        k.end += offset;
                    }
                    offset += len;
                    ks
                })
                .collect();
        }
        let smoothing = (!self.config.cursor.raw).then_some(SpringMassDamperSimulationConfig {
            tension: self.config.cursor.tension,
            mass: self.config.cursor.mass,
            friction: self.config.cursor.friction,
        });
        let click = self.config.cursor.click_spring_config();
        let total = self.total_secs();
        let screen = self.constants.options.screen_size;
        self.cursor = self
            .cursor_events
            .iter()
            .map(|c| PrecomputedCursorTimeline::new(c, smoothing, Some(click)))
            .collect();
        self.zoom = self
            .cursor_events
            .iter()
            .enumerate()
            .map(|(i, c)| ZoomTransformTimeline::from_project_for_clip(&self.config, c, total, screen, i as u32))
            .collect();
        self.key = Some((fx.clone(), canvas, window));
    }

    /// Segment chứa thời điểm `secs` của media + thời gian cục bộ (ms) trong segment đó.
    fn locate(&self, secs: f64) -> (usize, f64) {
        let mut acc = 0.0;
        for (i, d) in self.segment_secs.iter().enumerate() {
            if secs < acc + d || i + 1 == self.segment_secs.len() {
                return (i, (secs - acc).max(0.0) * 1000.0);
            }
            acc += d;
        }
        (0, 0.0)
    }

    /// E20 (v2): ở cuối đoạn [a, b) giây của media, cho con trỏ trượt (êm dần) về đúng chỗ nó đứng ở
    /// giây `a`, rồi đứng yên tới hết — video lặp lại sẽ liền mạch. Chỉ đổi bản sao dữ liệu đưa cho
    /// renderer; file cursor.json không đổi.
    fn return_to_start(&mut self, a: f64, b: f64) {
        if b - a < 0.6 || self.cursor_events.is_empty() {
            return;
        }
        let pos_at = |ev: &CursorEvents, ms: f64| -> Option<(f64, f64, String)> {
            let m = ev.moves.iter().take_while(|m| m.time_ms <= ms).last().or(ev.moves.first())?;
            Some((m.x, m.y, m.cursor_id.clone()))
        };
        let (sa, ma) = self.locate(a);
        let (sb, mb) = self.locate(b - 0.001);
        let Some((x0, y0, _)) = pos_at(&self.cursor_events[sa], ma) else { return };
        // Trượt trong tối đa 0,8 s (hoặc 1/3 clip), dừng sớm 0,25 s để đường làm mượt kịp bắt kịp.
        let glide = (0.8f64).min((b - a) / 3.0) * 1000.0;
        let (t_end, t_start) = (mb - 250.0, mb - 250.0 - glide);
        let mut ev = (*self.cursor_events[sb]).clone();
        let Some((x1, y1, id)) = pos_at(&ev, t_start) else { return };
        let mods = ev.moves.iter().take_while(|m| m.time_ms <= t_start).last().map(|m| m.active_modifiers.clone()).unwrap_or_default();
        // Giữ yên tới quá điểm out một chút: khung cuối có thể rơi sau điểm out nửa khung (làm tròn số khung).
        let hold_until = mb + 100.0;
        ev.moves.retain(|m| m.time_ms <= t_start || m.time_ms > hold_until);
        const STEPS: usize = 24;
        let mut glide_moves: Vec<CursorMoveEvent> = (1..=STEPS)
            .map(|k| {
                let u = k as f64 / STEPS as f64;
                let e = if u < 0.5 { 4.0 * u * u * u } else { 1.0 - (-2.0 * u + 2.0).powi(3) / 2.0 };
                CursorMoveEvent {
                    active_modifiers: mods.clone(),
                    cursor_id: id.clone(),
                    time_ms: t_start + (t_end - t_start) * u,
                    x: x1 + (x0 - x1) * e,
                    y: y1 + (y0 - y1) * e,
                }
            })
            .collect();
        glide_moves.push(CursorMoveEvent { active_modifiers: mods, cursor_id: id, time_ms: hold_until, x: x0, y: y0 });
        ev.moves.extend(glide_moves);
        ev.moves.sort_by(|p, q| p.time_ms.total_cmp(&q.time_ms));
        self.cursor_events[sb] = Arc::new(ev);
    }

    /// Frame tại thời điểm `t` TRONG MEDIA (các segment nối liền).
    pub async fn frame(
        &mut self,
        fx: &RecordingFx,
        canvas: (u32, u32),
        t: Ticks,
        window: Option<(Ticks, Ticks)>,
    ) -> anyhow::Result<GpuFrame> {
        self.ensure_config(fx, canvas, window);
        let secs = t.secs().max(0.0);
        // Segment chứa thời điểm này.
        let mut index = self.segments.len().saturating_sub(1);
        let mut acc = 0.0;
        for (i, d) in self.segment_secs.iter().enumerate() {
            if secs < acc + d {
                index = i;
                break;
            }
            acc += d;
        }
        let local = (secs - self.segment_secs[..index].iter().sum::<f64>()).max(0.0);
        let segment = &self.segments[index];
        let frames = segment
            .decoders
            .get_frames(local as f32, self.has_camera, true, Default::default())
            .await
            .ok_or_else(|| anyhow::anyhow!("không giải mã được frame tại {secs:.3}s"))?;

        let frame_number = (secs * self.fps as f64).round() as u32;
        self.zoom[index].ensure_precomputed_until((frame_number + 1) as f32 / self.fps as f32);
        let uniforms = ProjectUniforms::new_with_precomputed_cursor(
            &self.constants,
            &self.config,
            frame_number,
            self.fps,
            XY::new(canvas.0, canvas.1),
            &self.cursor_events[index],
            &frames,
            self.total_secs(),
            &self.zoom[index],
            &self.cursor[index],
        );
        let tex = cap_rendering::render_frame_to_texture(
            &self.constants,
            &frames,
            &uniforms,
            &self.cursor_events[index],
            &mut self.layers,
            &mut self.session,
        )
        .await
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        self.last_cursor = self.layers.mochi_cursor();
        // R12 (v2): nét vẽ — đổi từng điểm (chuẩn hóa theo khung màn hình đã quay) sang pixel khung đầu ra
        // bằng đúng phép biến đổi của renderer (zoom / cắt / đệm); độ dày theo cạnh ngắn của màn hình sau zoom.
        self.last_strokes.clear();
        if !fx.strokes.is_empty() {
            let map = |p: [f64; 2]| uniforms.mochi_screen_to_output(p);
            let (o, x1, y1) = (map([0.0, 0.0]), map([1.0, 0.0]), map([0.0, 1.0]));
            let short = ((x1[0] - o[0]).hypot(x1[1] - o[1])).min((y1[0] - o[0]).hypot(y1[1] - o[1])) as f32;
            for (s, alpha, pts) in crate::strokes::visible(&fx.strokes, t) {
                self.last_strokes.push(crate::strokes::RenderedStroke {
                    tool: s.tool,
                    rgb: crate::strokes::hex_rgb(&s.color),
                    alpha,
                    width: (s.width.clamp(0.1, 5.0) / 100.0) as f32 * short,
                    points: pts.into_iter().map(|p| map(p)).map(|p| [p[0] as f32, p[1] as f32]).collect(),
                });
            }
        }
        Ok(GpuFrame::whole(tex.create_view(&Default::default()), tex.width(), tex.height()))
    }

    pub fn last_strokes(&self) -> &[crate::strokes::RenderedStroke] {
        &self.last_strokes
    }

    pub fn last_cursor(&self) -> Option<([f64; 2], f32)> {
        self.last_cursor
    }
}
