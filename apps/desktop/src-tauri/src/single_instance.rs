//! K-R1: chỉ một instance Mochi Studio cho mỗi phiên đăng nhập Windows.
//! Instance thứ hai không có `RecorderService` riêng: nó đưa cửa sổ chính đang chạy lên trước rồi thoát.
//! Instance đang chạy mà bị treo (không phản hồi) → hỏi người dùng có đóng nó để mở lại không; nếu không
//! thì app sẽ không mở lại được cho tới khi người dùng tự tìm và tắt tiến trình treo.

/// Giữ mutex suốt vòng đời tiến trình (Windows tự nhả khi tiến trình kết thúc, kể cả khi crash).
pub struct Guard(#[allow(dead_code)] isize);

/// `Some(guard)` nếu đây là instance đầu tiên (hoặc vừa đóng instance bị treo); `None` nếu đã có instance
/// khác đang chạy bình thường (đã đưa nó lên trước).
#[cfg(windows)]
pub fn acquire() -> Option<Guard> {
    for attempt in 0..2 {
        match try_create() {
            Ok(guard) => return Some(guard),
            Err(()) if attempt == 0 => {
                tracing::info!("Mochi Studio đã chạy → đưa cửa sổ chính lên trước");
                if !focus_existing() {
                    // Instance cũ treo và người dùng đã cho đóng nó → thử lấy mutex lần nữa.
                    continue;
                }
                return None;
            }
            Err(()) => return None,
        }
    }
    None
}

/// `Err(())` = mutex đã có instance khác giữ.
#[cfg(windows)]
fn try_create() -> Result<Guard, ()> {
    use windows::core::w;
    use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;

    // "Local\": theo phiên đăng nhập. Tên cố định cho cả bản dev lẫn bản cài.
    let handle = match unsafe { CreateMutexW(None, false, w!("Local\\MochiStudio.SingleInstance")) } {
        Ok(h) => h,
        Err(e) => {
            // Không tạo được mutex (rất hiếm) → không chặn khởi động; service vẫn chặn quay trùng trong tiến trình.
            tracing::warn!("Không tạo được mutex một-instance: {e}");
            return Ok(Guard(0));
        }
    };
    if unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
        return Ok(Guard(handle.0 as isize));
    }
    unsafe {
        let _ = CloseHandle(handle);
    }
    Err(())
}

/// Đưa cửa sổ chính của instance đang chạy lên trước. Trả `false` khi instance đó bị treo và người dùng
/// đã đồng ý đóng nó (gọi lại `try_create`).
///
/// Cửa sổ chính là cửa sổ "Mochi Studio" duy nhất có mặt trên taskbar (các overlay đều `skip_taskbar`
/// → WS_EX_TOOLWINDOW). Khi đang quay nó bị thu nhỏ nhưng có content protection, nên mở lại không lọt vào
/// bản quay. Chỉ dùng lệnh không chặn (`ShowWindowAsync`): `ShowWindow` lên cửa sổ của tiến trình đang treo
/// sẽ treo luôn instance này.
#[cfg(windows)]
fn focus_existing() -> bool {
    use windows::core::{w, BOOL, HSTRING};
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows::Win32::System::Threading::{
        OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsHungAppWindow, IsIconic,
        MessageBoxW, SetForegroundWindow, ShowWindowAsync, GWL_EXSTYLE, IDYES, MB_ICONWARNING, MB_YESNO,
        SW_RESTORE, SW_SHOW, WS_EX_TOOLWINDOW,
    };

    unsafe extern "system" fn visit(hwnd: HWND, out: LPARAM) -> BOOL {
        let mut buf = [0u16; 64];
        let n = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
        if String::from_utf16_lossy(&buf[..n]) != "Mochi Studio" {
            return true.into();
        }
        let ex = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
        if ex & WS_EX_TOOLWINDOW.0 != 0 {
            return true.into();
        }
        unsafe { *(out.0 as *mut isize) = hwnd.0 as isize };
        false.into()
    }

    let mut found: isize = 0;
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(&mut found as *mut isize as isize));
    }
    if found == 0 {
        return true;
    }
    let hwnd = HWND(found as *mut _);
    if unsafe { IsHungAppWindow(hwnd) }.as_bool() {
        let text = HSTRING::from(
            "Mochi Studio đang mở nhưng không phản hồi.\nĐóng phiên đó và mở lại? (Phần chưa lưu của phiên đó có thể mất.)\n\n\
             Mochi Studio is open but not responding.\nClose it and start again? (Unsaved changes in it may be lost.)",
        );
        let answer = unsafe { MessageBoxW(None, &text, w!("Mochi Studio"), MB_YESNO | MB_ICONWARNING) };
        if answer != IDYES {
            return true;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == 0 || pid == std::process::id() {
            return true;
        }
        match unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) } {
            Ok(process) => unsafe {
                let _ = TerminateProcess(process, 1);
                let _ = WaitForSingleObject(process, 5000);
                let _ = CloseHandle(process);
            },
            Err(e) => {
                tracing::warn!("không đóng được instance bị treo: {e}");
                return true;
            }
        }
        tracing::warn!("đã đóng instance Mochi bị treo (pid {pid})");
        return false;
    }
    unsafe {
        let _ = ShowWindowAsync(hwnd, if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(hwnd);
    }
    true
}

#[cfg(not(windows))]
pub fn acquire() -> Option<Guard> {
    Some(Guard(0))
}
