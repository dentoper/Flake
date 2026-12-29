use crate::wide;
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    mem::zeroed,
    ptr::{null, null_mut},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    Networking::WinHttp::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::GetDpiForSystem, Shell::*, WindowsAndMessaging::*},
};

const APP: &str = super::UPDATE_NAME;
const CURRENT: &str = env!("CARGO_PKG_VERSION");
fn page() -> String {
    format!("https://github.com/dentoper/{APP}/releases/latest")
}

fn version(tag: &str) -> Option<[u32; 3]> {
    let mut parts = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let mut v = [0; 3];
    for x in &mut v {
        let n = parts.next()?;
        if !n.bytes().all(|c| c.is_ascii_digit()) || n.len() > 1 && n.starts_with('0') {
            return None;
        }
        *x = n.parse().ok()?;
    }
    parts.next().is_none().then_some(v)
}
fn release(location: &str) -> Option<String> {
    let prefix = format!("https://github.com/dentoper/{APP}/releases/tag/");
    let tag = location.strip_prefix(&prefix)?;
    version(tag)?;
    Some(tag.trim_start_matches('v').to_owned())
}
struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

// Read only GitHub's redirect. Never navigate to an address from the network.
fn latest() -> Option<String> {
    unsafe {
        let agent = wide(&format!("{APP}/{CURRENT}"));
        let session = Handle(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ));
        if session.0.is_null() || WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 6000) == 0 {
            return None;
        }
        let host = Handle(WinHttpConnect(
            session.0,
            windows_sys::w!("github.com"),
            443,
            0,
        ));
        if host.0.is_null() {
            return None;
        }
        let path = wide(&format!("/dentoper/{APP}/releases/latest"));
        let req = Handle(WinHttpOpenRequest(
            host.0,
            windows_sys::w!("HEAD"),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ));
        let disable = WINHTTP_DISABLE_REDIRECTS;
        if req.0.is_null()
            || WinHttpSetOption(
                req.0,
                WINHTTP_OPTION_DISABLE_FEATURE,
                (&raw const disable).cast(),
                4,
            ) == 0
            || WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.0, null_mut()) == 0
        {
            return None;
        }
        let mut status = 0u32;
        let mut len = 4;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut len,
            null_mut(),
        ) == 0
            || !matches!(status, 301 | 302 | 303 | 307 | 308)
        {
            return None;
        }
        let mut url = [0u16; 512];
        len = 1024;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_LOCATION,
            null(),
            url.as_mut_ptr().cast(),
            &mut len,
            null_mut(),
        ) == 0
        {
            return None;
        }
        release(&String::from_utf16(&url[..(len / 2) as usize]).ok()?)
    }
}

struct Check {
    due: Instant,
    task: Option<JoinHandle<Option<String>>>,
    manual: bool,
    notified: String,
    pending: Option<String>,
}
thread_local! {
 static STATE:RefCell<Check>=RefCell::new(Check{due:Instant::now()+Duration::from_secs(8),task:None,manual:false,notified:String::new(),pending:None});
 static WINDOW:Cell<HWND>=const{Cell::new(null_mut())};
}
pub fn manual() {
    STATE.with_borrow_mut(|s| {
        s.manual = true;
        s.due = Instant::now();
    });
}
pub fn tick(quiet: bool) {
    let action = STATE.with_borrow_mut(|s| {
        let now = Instant::now();
        if s.task.is_none() && now >= s.due {
            s.due = now + Duration::from_secs(3600);
            s.task = thread::Builder::new()
                .name("GitHub".into())
                .spawn(latest)
                .ok();
            if s.task.is_none() && s.manual {
                s.manual = false;
                return Some((None, true));
            }
        }
        if s.task.as_ref().is_some_and(|job| job.is_finished()) {
            let remote = s.task.take().and_then(|job| job.join().ok().flatten());
            let requested = std::mem::take(&mut s.manual);
            if remote.is_some() {
                s.due = now + Duration::from_secs(12 * 3600)
            }
            s.pending = None;
            match remote {
                Some(tag) if version(&tag) > version(CURRENT) => {
                    if requested || tag != s.notified {
                        s.pending = Some(tag)
                    }
                }
                result if requested => return Some((result, true)),
                _ => {}
            }
            if requested && s.pending.is_some() {
                s.manual = true;
            }
        }
        if s.pending.is_some() && (!quiet || s.manual) {
            let mut state = 0;
            if s.manual
                || unsafe { SHQueryUserNotificationState(&mut state) } != 0
                || state == QUNS_ACCEPTS_NOTIFICATIONS
            {
                let tag = s.pending.take()?;
                s.notified = tag.clone();
                s.manual = false;
                return Some((Some(tag), false));
            }
        }
        None
    });
    if let Some((tag, info)) = action {
        unsafe { show(tag.as_deref(), info) }
    }
}
pub unsafe fn dialog(m: &mut MSG) -> bool {
    let h = WINDOW.get();
    !h.is_null() && IsDialogMessageW(h, m) != 0
}
#[cfg(not(test))]
unsafe fn open_release(h: HWND) -> bool {
    (ShellExecuteW(
        h,
        windows_sys::w!("open"),
        wide(&page()).as_ptr(),
        null(),
        null(),
        SW_SHOWNORMAL,
    ) as isize)
        > 32
}
#[cfg(test)]
thread_local! { static OPENED:RefCell<Option<String>>=const{RefCell::new(None)}; }
#[cfg(test)]
unsafe fn open_release(_: HWND) -> bool {
    OPENED.set(Some(page()));
    true
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_COMMAND if w & 65535 == IDOK as usize || w & 65535 == IDCANCEL as usize => {
            if w & 65535 == IDOK as usize && !GetDlgItem(h, IDOK).is_null() && !open_release(h) {
                MessageBoxW(
                    h,
                    wide(&format!(
                        "Не удалось открыть браузер. Адрес страницы — {}",
                        page()
                    ))
                    .as_ptr(),
                    wide(APP).as_ptr(),
                    MB_OK | MB_ICONWARNING,
                );
                return 0;
            }
            DestroyWindow(h);
            0
        }
        WM_NCDESTROY => {
            let font = GetWindowLongPtrW(h, GWLP_USERDATA);
            if font != 0 {
                DeleteObject(font as _);
            }
            DefWindowProcW(h, msg, w, l)
        }
        WM_DESTROY => {
            WINDOW.set(null_mut());
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}
unsafe fn show(tag: Option<&str>, info: bool) {
    let old = WINDOW.get();
    if !old.is_null() {
        DestroyWindow(old);
    }
    let instance = GetModuleHandleW(null());
    let class = wide(&format!("{APP}.Update"));
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
        ..zeroed()
    });
    let dpi = GetDpiForSystem() as i32;
    let px = |n: i32| n * dpi / 96;
    let mut area = zeroed::<RECT>();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut area).cast(), 0);
    let h = CreateWindowExW(
        WS_EX_APPWINDOW,
        class.as_ptr(),
        wide(&format!("{APP} · Обновления")).as_ptr(),
        WS_CAPTION | WS_SYSMENU,
        (area.left + area.right - px(450)) / 2,
        (area.top + area.bottom - px(200)) / 2,
        px(450),
        px(200),
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if h.is_null() {
        return;
    }
    WINDOW.set(h);
    let font = CreateFontW(
        -px(16),
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        DEFAULT_CHARSET as _,
        0,
        0,
        CLEARTYPE_QUALITY as _,
        0,
        windows_sys::w!("Segoe UI"),
    );
    SetWindowLongPtrW(h, GWLP_USERDATA, font as isize);
    let text=match tag{
 Some(v) if !info=>format!("Доступна версия {APP} {v}. У вас {CURRENT}.\n\n«Обновить» откроет страницу релиза на GitHub."),
 Some(_)=>format!("Установлена версия {APP} {CURRENT}.\nБолее новых релизов на GitHub нет."),
 None=>format!("Не удалось проверить обновления {APP}.\nПроверьте подключение к GitHub и повторите позже."),
 };
    let child = |kind: &str, label: &str, id: i32, x, y, width, height, style| {
        let ch = CreateWindowExW(
            0,
            wide(kind).as_ptr(),
            wide(label).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            px(x),
            px(y),
            px(width),
            px(height),
            h,
            id as HMENU,
            instance,
            null(),
        );
        SendMessageW(ch, WM_SETFONT, font as usize, 1);
    };
    child("STATIC", &text, 0, 22, 18, 393, 78, 0);
    if !info {
        child(
            "BUTTON",
            "Обновить",
            IDOK,
            154,
            104,
            126,
            34,
            WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        );
    }
    child(
        "BUTTON",
        if info { "Закрыть" } else { "Позже" },
        IDCANCEL,
        292,
        104,
        120,
        34,
        WS_TABSTOP,
    );
    ShowWindow(h, SW_SHOWNOACTIVATE);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_only() {
        assert!(version("v3.10.0") > version("3.9.9"));
        assert_eq!(version("0.2.0"), version("v0.2.0"));
        for bad in [
            "3.4",
            "v3.3.2-beta",
            "3.04.1",
            "3.4.2.1",
            "a.1.0",
            "+3.1.0",
            "99999999999.0.0",
        ] {
            assert_eq!(version(bad), None)
        }
        assert_eq!(release("https://example.com/releases/tag/v9.0.0"), None);
        assert_eq!(
            release(&format!(
                "https://github.com/dentoper/{APP}/releases/tag/v1.0.1"
            ))
            .as_deref(),
            Some("1.0.1")
        );
        assert_eq!(
            page(),
            format!("https://github.com/dentoper/{APP}/releases/latest")
        );
    }
    #[test]
    #[ignore = "GitHub"]
    fn github() {
        let v = latest().expect("GitHub");
        println!("{APP} {v}");
        assert!(version(&v).is_some());
    }
    #[test]
    #[ignore = "Окно проверки"]
    fn preview() {
        unsafe {
            manual();
            let job = thread::spawn(|| Some("99.0.0".to_string()));
            while !job.is_finished() {
                thread::sleep(Duration::from_millis(1));
            }
            STATE.with_borrow_mut(|s| s.task = Some(job));
            tick(false);
            let h = WINDOW.get();
            assert!(!h.is_null());
            assert!(!GetDlgItem(h, IDOK).is_null());
            let until = Instant::now() + Duration::from_secs(2);
            while Instant::now() < until {
                let mut msg = zeroed();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                thread::sleep(Duration::from_millis(12));
            }
            SendMessageW(GetDlgItem(h, IDCANCEL), BM_CLICK, 0, 0);
            assert!(WINDOW.get().is_null());
            assert!(OPENED.take().is_none());
            show(Some("99.0.0"), false);
            SendMessageW(GetDlgItem(WINDOW.get(), IDOK), BM_CLICK, 0, 0);
            assert_eq!(OPENED.take(), Some(page()));
            assert!(WINDOW.get().is_null());
            show(Some(CURRENT), true);
            assert!(GetDlgItem(WINDOW.get(), IDOK).is_null());
            DestroyWindow(WINDOW.get());
        }
    }
}
