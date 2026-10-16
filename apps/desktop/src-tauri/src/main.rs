// Ẩn console ở bản release trên Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// Worker tokio cần stack lớn như main thread (xem build.rs).
const RUNTIME_STACK_SIZE: usize = 16 * 1024 * 1024;

fn main() {
    // Tiến trình con xuất video (X04): cùng file exe, không mở cửa sổ.
    if let Some(job) = mochi_export::job_arg() {
        let code = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_stack_size(RUNTIME_STACK_SIZE)
            .build()
            .map(|rt| rt.block_on(mochi_export::child_main(&job)))
            .unwrap_or(1);
        std::process::exit(code);
    }
    // Bản dev: sinh lại src/bindings.ts rồi thoát (không mở cửa sổ).
    #[cfg(debug_assertions)]
    {
        let args: Vec<String> = std::env::args().collect();
        if let Some(i) = args.iter().position(|a| a == "--export-bindings") {
            let path = args.get(i + 1).map(std::path::PathBuf::from).unwrap_or_else(|| "../src/bindings.ts".into());
            let ok = mochi_desktop_lib::export_bindings(&path).map_err(|e| eprintln!("bindings: {e}")).is_ok();
            std::process::exit(if ok { 0 } else { 1 });
        }
    }
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(RUNTIME_STACK_SIZE)
        .build()
        .expect("không tạo được tokio runtime")
        .block_on(mochi_desktop_lib::run());
}
