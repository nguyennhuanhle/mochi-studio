//! Mochi Studio — Tauri shell.
//! Chỉ đăng ký command/event và quản lý cửa sổ; logic nằm ở các crate `mochi-*`.

mod ai_app;
mod analysis_app;
mod brand_app;
mod snip_app;
mod steps_app;
mod captions_app;
mod capture_exclude;
mod clipboard;
mod dev_snapshot;
mod draw_app;
mod editor_app;
mod export_app;
mod jobs_app;
mod models_app;
mod recorder_app;
mod schedule_app;
mod settings;
mod single_instance;
mod teleprompter_app;
mod win_ops;

use specta_typescript::Typescript;
use tauri::Manager;
use tauri_specta::{collect_commands, collect_events, Event};

fn specta_builder() -> tauri_specta::Builder {
    tauri_specta::Builder::new()
        .commands(collect_commands![
            settings::settings_get,
            settings::settings_set,
            recorder_app::recorder_list_displays,
            recorder_app::recorder_list_windows,
            recorder_app::recorder_list_devices,
            recorder_app::recorder_thumbnail,
            recorder_app::recorder_state,
            recorder_app::recorder_start,
            recorder_app::recorder_start_insert,
            recorder_app::recorder_discard_recording,
            recorder_app::recorder_keep_recording,
            recorder_app::recorder_pause,
            recorder_app::recorder_resume,
            recorder_app::recorder_stop,
            recorder_app::recorder_save_replay,
            recorder_app::recorder_cancel,
            recorder_app::recorder_set_mic_muted,
            recorder_app::recorder_discard,
            recorder_app::recovery_list,
            recorder_app::recovery_restore,
            recorder_app::recovery_discard,
            recorder_app::open_privacy_settings,
            recorder_app::reveal_path,
            recorder_app::hotkeys_apply,
            recorder_app::hotkeys_set,
            recorder_app::hotkeys_suspend,
            recorder_app::system_audio_level,
            recorder_app::app_audio_supported,
            recorder_app::system_audio_meter_stop,
            recorder_app::region_picker_open,
            recorder_app::region_picker_finish,
            schedule_app::schedule_set,
            schedule_app::schedule_clear,
            schedule_app::schedule_get,
            schedule_app::schedule_take_missed,
            editor_app::project_open,
            editor_app::project_open_backup,
            editor_app::project_create,
            editor_app::project_view,
            editor_app::project_save,
            editor_app::project_close,
            editor_app::projects_unclean,
            editor_app::app_exit,
            editor_app::project_backups,
            editor_app::recent_projects,
            editor_app::media_import,
            editor_app::media_import_duplicate,
            editor_app::media_relink,
            editor_app::media_relink_folder,
            editor_app::media_remove,
            editor_app::media_thumbnail,
            editor_app::media_waveform,
            editor_app::pick_media_files,
            editor_app::pick_folder,
            editor_app::timeline_apply,
            editor_app::timeline_regenerate_zoom,
            editor_app::timeline_undo,
            editor_app::timeline_redo,
            editor_app::preview_attach,
            editor_app::preview_resize,
            editor_app::preview_set_visible,
            editor_app::preview_detach,
            editor_app::player_toggle,
            editor_app::player_pause,
            editor_app::player_seek,
            editor_app::player_step,
            editor_app::player_save_frame,
            editor_app::player_copy_frame,
            brand_app::music_library,
            snip_app::snip_open,
            steps_app::steps_arm,
            ai_app::ai_cancel,
            ai_app::ai_model,
            ai_app::ai_download,
            ai_app::system_ram_gb,
            ai_app::captions_speakers,
            ai_app::llm_suggest,
            steps_app::steps_start_only,
            steps_app::steps_stop,
            steps_app::guide_load,
            steps_app::guide_save,
            steps_app::guide_image,
            steps_app::guide_export,
            steps_app::guides_list,
            steps_app::guide_reveal,
            steps_app::steps_probe,
            snip_app::snip_init,
            snip_app::snip_finish,
            snip_app::snip_scroll_stop,
            snip_app::annot_read,
            snip_app::annot_load,
            snip_app::annot_save,
            brand_app::pick_brand_file,
            brand_app::editor_add_music,
            brand_app::editor_set_logo,
            editor_app::project_pack,
            export_app::open_releases_page,
            export_app::export_project_file,
            captions_app::captions_models,
            captions_app::captions_cpu_check,
            captions_app::captions_cancel,
            captions_app::captions_download,
            captions_app::captions_generate,
            captions_app::captions_export,
            captions_app::captions_import,
            export_app::app_version,
            editor_app::project_unpack_pick,
            export_app::export_capabilities,
            export_app::export_estimate,
            export_app::export_chapters,
            clipboard::clipboard_copy_file,
            clipboard::clipboard_copy_image,
            models_app::models_list,
            models_app::models_remove,
            analysis_app::analysis_suggest,
            analysis_app::analysis_cancel,
            analysis_app::redact_model,
            analysis_app::redact_download_model,
            analysis_app::redact_suggest,
            analysis_app::track_frame,
            analysis_app::track_object,
            analysis_app::smart_camera_analyze,
            capture_exclude::capture_exclusion_supported,
            teleprompter_app::teleprompter_open,
            teleprompter_app::teleprompter_get,
            teleprompter_app::teleprompter_save,
            draw_app::draw_toggle,
            draw_app::draw_set_interactive,
            draw_app::draw_stroke,
            draw_app::draw_clear,
            export_app::export_start,
            export_app::export_cancel,
            export_app::export_pick_path,
            export_app::export_default_dir,
            export_app::export_open_file,
            jobs_app::jobs_status,
            jobs_app::jobs_retry,
            jobs_app::preview_use_proxies,
            jobs_app::cache_set_limit,
            jobs_app::cache_info,
            jobs_app::cache_clear,
            jobs_app::system_gpu_check,
            dev_snapshot::dev_snapshot_enabled,
            dev_snapshot::dev_snapshot_mode,
            dev_snapshot::dev_snapshot,
            dev_snapshot::dev_snapshot_finish,
            dev_snapshot::dev_snapshot_close_main,
        ])
        .events(collect_events![
            recorder_app::RecorderEventMsg,
            recorder_app::RegionSelected,
            editor_app::PlayerTime,
            editor_app::PlayerStats,
            editor_app::AutosaveStatus,
            editor_app::CloseSaveFailed,
            editor_app::PackProgress,
            captions_app::CaptionsProgress,
            export_app::ExportEvent,
            jobs_app::JobsUpdate,
            jobs_app::CacheTrimmed,
            schedule_app::ScheduleEvent,
            analysis_app::AnalysisProgress,
            draw_app::DrawToggle,
            snip_app::SnipSaved,
            snip_app::ScrollProgress,
            steps_app::StepsProgress,
            steps_app::StepsDone
        ])
}

pub async fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    // K-R1: instance thứ hai không chạy tiếp (không có RecorderService riêng).
    let Some(_instance) = single_instance::acquire() else {
        return;
    };

    // Tauri dùng chung runtime stack-lớn của main.rs thay vì tự tạo runtime riêng.
    tauri::async_runtime::set(tokio::runtime::Handle::current());

    let builder = specta_builder();

    // Sinh type TS dùng chung cho UI (chỉ ở bản dev, khi chạy từ source).
    #[cfg(debug_assertions)]
    {
        let path = std::path::Path::new("../src/bindings.ts");
        if path.parent().is_some_and(|p| p.exists()) {
            if let Err(e) = builder.export(Typescript::default().header("// @ts-nocheck"), path) {
                tracing::warn!("Không xuất được bindings.ts: {e}");
            }
        }
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(builder.invoke_handler())
        .manage(recorder_app::RecorderAppState::new())
        .manage(editor_app::EditorAppState::default())
        .manage(export_app::ExportAppState::default())
        .manage(jobs_app::JobsAppState::default())
        .manage(snip_app::SnipState::default())
        .manage(steps_app::StepsState::default())
        .setup(move |app| {
            builder.mount_events(app);
            app.manage(settings::SettingsState::load(app.handle())?);
            recorder_app::setup(app.handle());
            schedule_app::setup(app.handle());
            editor_app::setup(app.handle());
            export_app::setup();
            jobs_app::setup(app.handle());
            // A7 (v2): cache bản làm sạch giọng mạnh; đang quay → chờ (S10).
            if let Ok(dir) = app.path().app_cache_dir() {
                mochi_preview::audiofx::configure_voice(dir.join("voice"), captions_app::recording_flag());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Cửa sổ phụ bị đóng từ hệ điều hành (nút ×, Alt+F4) → hủy qua `win_ops` để không trùng lúc đang
            // tạo một cửa sổ khác (Tauri treo nếu hai việc đó xảy ra cùng lúc).
            if window.label() != recorder_app::MAIN
                && let tauri::WindowEvent::CloseRequested { api, .. } = event
            {
                api.prevent_close();
                let (app, label) = (window.app_handle().clone(), window.label().to_string());
                tauri::async_runtime::spawn(async move { win_ops::destroy(&app, &label).await });
                return;
            }
            if window.label() == recorder_app::MAIN
                && let tauri::WindowEvent::CloseRequested { api, .. } = event
                && let Err(error) = editor_app::save_on_exit(window.app_handle())
            {
                // S01: không lưu được → không thoát; UI hỏi thử lại / bỏ thay đổi (`app_exit`).
                api.prevent_close();
                editor_app::CloseSaveFailed { error }.emit(window.app_handle()).ok();
            }
        })
        .run(tauri::generate_context!())
        .expect("không khởi động được Mochi Studio");
}

/// Sinh lại `src/bindings.ts` mà không cần mở app (bản dev): `mochi-desktop.exe --export-bindings <đường dẫn>`.
/// (Không dùng `cargo test`: exe test thiếu manifest Common Controls v6 nên Windows không nạp được.)
#[cfg(debug_assertions)]
pub fn export_bindings(path: &std::path::Path) -> Result<(), String> {
    specta_builder().export(Typescript::default().header("// @ts-nocheck"), path).map_err(|e| e.to_string())?;
    // File có `@ts-nocheck` nên tsc không bắt được hai kiểu Rust trùng tên (vite thì từ chối nạp) → kiểm ở đây.
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut seen = std::collections::HashSet::new();
    let dups: Vec<&str> = text
        .lines()
        .filter_map(|l| l.strip_prefix("export type ").and_then(|r| r.split([' ', '=', '<']).next()))
        .filter(|name| !seen.insert(*name))
        .collect();
    if dups.is_empty() { Ok(()) } else { Err(format!("bindings có kiểu trùng tên: {dups:?} — đổi tên struct / enum bên Rust")) }
}
