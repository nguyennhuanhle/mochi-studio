//! R15 (v2): hẹn giờ bắt đầu quay. App phải đang chạy; lịch lưu trong settings để lần mở sau biết là
//! đã lỡ (máy ngủ / app tắt / ổ đầy / đang quay khác) — **không quay bù**, chỉ báo.

use crate::{recorder_app::RecorderAppState, settings::SettingsState};
use mochi_recorder::{RecorderState, RecordingConfig};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

/// Trễ quá ngưỡng này so với giờ hẹn (máy vừa thức dậy, app vừa mở) → coi là lỡ lịch.
const LATE_MS: f64 = 30_000.0;

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledRecording {
    /// Giờ bắt đầu, mili giây Unix (giờ máy).
    pub at_ms: f64,
    pub config: RecordingConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MissedReason {
    /// Máy ngủ / app tắt lúc tới giờ.
    NotRunning,
    /// Đang có phiên quay khác.
    Busy,
    /// Không bắt đầu được (ổ dưới 2 GB, thiết bị không có…).
    #[serde(rename_all = "camelCase")]
    Failed { detail: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MissedSchedule {
    pub at_ms: f64,
    pub reason: MissedReason,
}

/// Báo UI: đã bắt đầu theo lịch, hoặc đã lỡ lịch.
#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ScheduleEvent {
    Started,
    Missed { missed: MissedSchedule },
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

/// Vòng kiểm lịch mỗi giây (chạy suốt đời app). Dùng giờ máy, không dùng bộ hẹn giờ đơn điệu — máy ngủ
/// qua giờ hẹn thì lúc thức dậy thấy trễ và báo lỡ.
pub fn setup(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let settings = app.state::<SettingsState>();
            let Some(s) = settings.get().schedule else { continue };
            let now = now_ms();
            if now < s.at_ms {
                continue;
            }
            settings.update(|x| x.schedule = None).ok();
            let reason = if now - s.at_ms > LATE_MS {
                Some(MissedReason::NotRunning)
            } else {
                let rec = app.state::<RecorderAppState>();
                if rec.service.state().await != RecorderState::Idle {
                    Some(MissedReason::Busy)
                } else {
                    match crate::recorder_app::start_recording(&rec, &settings, s.config.clone()).await {
                        Ok(_) => None,
                        Err(e) => Some(MissedReason::Failed { detail: e.to_string() }),
                    }
                }
            };
            match reason {
                None => {
                    ScheduleEvent::Started.emit(&app).ok();
                }
                Some(reason) => {
                    let missed = MissedSchedule { at_ms: s.at_ms, reason };
                    tracing::warn!(?missed, "R15: lỡ lịch quay");
                    settings.update(|x| x.missed_schedule = Some(missed.clone())).ok();
                    ScheduleEvent::Missed { missed }.emit(&app).ok();
                }
            }
        }
    });
}

/// Đặt lịch (thay lịch cũ). Giờ hẹn phải ở tương lai.
#[tauri::command]
#[specta::specta]
pub fn schedule_set(settings: State<'_, SettingsState>, at_ms: f64, config: RecordingConfig) -> Result<(), String> {
    if at_ms <= now_ms() + 1000.0 {
        return Err("past".into());
    }
    settings.update(|s| s.schedule = Some(ScheduledRecording { at_ms, config })).map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn schedule_clear(settings: State<'_, SettingsState>) {
    settings.update(|s| s.schedule = None).ok();
}

#[tauri::command]
#[specta::specta]
pub fn schedule_get(settings: State<'_, SettingsState>) -> Option<ScheduledRecording> {
    settings.get().schedule
}

/// Lần lỡ lịch chưa báo (rồi xóa) — trang chủ gọi khi mở.
#[tauri::command]
#[specta::specta]
pub fn schedule_take_missed(settings: State<'_, SettingsState>) -> Option<MissedSchedule> {
    let missed = settings.get().missed_schedule;
    if missed.is_some() {
        settings.update(|s| s.missed_schedule = None).ok();
    }
    missed
}
