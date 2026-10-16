//! R17 (v2): ghi bước — bắt click chuột trái (đọc trạng thái nút chuột mỗi 10 ms, không cài hook) và đọc
//! phần tử dưới con trỏ qua UI Automation của Windows. Chỉ đọc TÊN (nhãn) và LOẠI phần tử — không đọc nội
//! dung ô nhập liệu; ô mật khẩu không lấy tên (luật KHÔNG THỂ của R17). App chạy quyền admin / tự vẽ giao
//! diện → không đọc được → tên rỗng ("Bấm vào đây").

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Một lần click (pixel vật lý trên desktop ảo).
#[derive(Debug, Clone, Copy)]
pub struct Click {
    pub at: Instant,
    pub x: i32,
    pub y: i32,
    /// Click thứ hai sát click trước (bấm đúp).
    pub double: bool,
}

/// Theo dõi click chuột trái tới khi `stop`; mỗi click gọi `on_click` (trên luồng theo dõi — xử lý nặng
/// thì chuyển sang luồng khác).
pub fn watch_clicks(stop: Arc<AtomicBool>, mut on_click: impl FnMut(Click) + Send + 'static) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("mochi-steps-clicks".into())
        .spawn(move || {
            let mut down = left_down();
            let mut last: Option<Click> = None;
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
                let now = left_down();
                if now && !down
                    && let Some((x, y)) = crate::snip::cursor_pos()
                {
                    let at = Instant::now();
                    let double = last.is_some_and(|l| at.duration_since(l.at) < Duration::from_millis(450) && (l.x - x).abs() <= 6 && (l.y - y).abs() <= 6);
                    let c = Click { at, x, y, double };
                    on_click(c);
                    last = Some(c);
                }
                down = now;
            }
        })
        .expect("tạo luồng theo dõi click")
}

#[cfg(windows)]
fn left_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 }
}

#[cfg(not(windows))]
fn left_down() -> bool {
    false
}

/// Phần tử dưới con trỏ.
#[derive(Debug, Clone, Default)]
pub struct ElementInfo {
    pub name: String,
    pub kind: String,
    pub pid: u32,
}

fn kind_of(id: i32) -> &'static str {
    match id {
        50000 | 50031 => "button",
        50011 => "menuItem",
        50019 => "tabItem",
        50005 => "hyperlink",
        50002 => "checkBox",
        50013 => "radioButton",
        50004 => "edit",
        50007 => "listItem",
        50024 => "treeItem",
        50003 => "comboBox",
        50030 => "document",
        50020 => "text",
        50006 => "image",
        50034 => "headerItem",
        50028 => "dataItem",
        _ => "",
    }
}

/// UI Automation: phần tử tại (x, y). Gọi trên luồng đã khởi tạo COM (`com_init`).
#[cfg(windows)]
pub fn element_at(x: i32, y: i32) -> Option<ElementInfo> {
    use windows::Win32::{
        Foundation::POINT,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::Accessibility::{CUIAutomation, IUIAutomation, IUIAutomationElement},
    };
    unsafe {
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let read = |e: &IUIAutomationElement| -> ElementInfo {
            let password = e.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false);
            let name = if password { String::new() } else { e.CurrentName().map(|b| b.to_string()).unwrap_or_default() };
            let kind = kind_of(e.CurrentControlType().map(|c| c.0).unwrap_or(0)).to_string();
            let pid = e.CurrentProcessId().map(|p| p as u32).unwrap_or(0);
            // Tên rất dài thường là nội dung chứ không phải nhãn → cắt ngắn.
            let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
            ElementInfo { name, kind, pid }
        };
        let e = uia.ElementFromPoint(POINT { x, y }).ok()?;
        let mut info = read(&e);
        // Chữ / ảnh nằm trong nút, mục menu… → lấy phần tử cha có tương tác.
        if matches!(info.kind.as_str(), "text" | "image" | "")
            && let Ok(walker) = uia.ControlViewWalker()
            && let Ok(parent) = walker.GetParentElement(&e)
        {
            let p = read(&parent);
            if !matches!(p.kind.as_str(), "" | "text" | "image" | "document") {
                info = ElementInfo { name: if p.name.is_empty() { info.name } else { p.name }, kind: p.kind, pid: p.pid };
            }
        }
        Some(info)
    }
}

#[cfg(not(windows))]
pub fn element_at(_x: i32, _y: i32) -> Option<ElementInfo> {
    None
}

/// Tiến trình sở hữu cửa sổ gốc dưới (x, y). Dùng để bỏ click vào cửa sổ của chính Mochi — không dùng
/// tiến trình của phần tử UI Automation vì nội dung WebView2 thuộc tiến trình msedgewebview2 riêng.
#[cfg(windows)]
pub fn window_pid_at(x: i32, y: i32) -> Option<u32> {
    use windows::Win32::{
        Foundation::POINT,
        UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, GetWindowThreadProcessId, WindowFromPoint},
    };
    unsafe {
        let w = WindowFromPoint(POINT { x, y });
        if w.0.is_null() {
            return None;
        }
        let root = GetAncestor(w, GA_ROOT);
        let mut pid = 0u32;
        GetWindowThreadProcessId(if root.0.is_null() { w } else { root }, Some(&mut pid));
        (pid != 0).then_some(pid)
    }
}

#[cfg(not(windows))]
pub fn window_pid_at(_x: i32, _y: i32) -> Option<u32> {
    None
}

/// Đọc phần tử, đọc lại sau 150 ms nếu lần đầu chỉ ra phần tử thô (app Chromium / Electron / WebView2 chỉ
/// dựng cây accessibility sau lần hỏi đầu tiên).
pub fn element_at_settled(x: i32, y: i32) -> Option<ElementInfo> {
    let first = element_at(x, y);
    let coarse = first.as_ref().is_none_or(|e| e.kind.is_empty() || matches!(e.kind.as_str(), "document" | "text" | "image"));
    if coarse {
        std::thread::sleep(Duration::from_millis(150));
        return element_at(x, y).or(first);
    }
    first
}

/// Khởi tạo COM cho luồng hiện tại (gọi một lần trước `element_at`).
#[cfg(windows)]
pub fn com_init() {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

#[cfg(not(windows))]
pub fn com_init() {}
