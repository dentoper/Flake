use crate::model::{Monitor, Window};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    UI::WindowsAndMessaging::*,
};

unsafe extern "system" fn display(h: HMONITOR, _: HDC, rect: *mut RECT, data: LPARAM) -> BOOL {
    let displays = &mut *(data as *mut Vec<Monitor>);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    let (r, floor) = if GetMonitorInfoW(h, &mut mi) != 0 {
        (mi.rcMonitor, mi.rcWork.bottom)
    } else if let Some(r) = rect.as_ref() {
        (*r, r.bottom)
    } else {
        return TRUE;
    };
    if r.right > r.left && r.bottom > r.top {
        displays.push(Monitor {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
            floor: if floor > r.top && floor <= r.bottom {
                floor
            } else {
                r.bottom
            },
        });
    }
    TRUE
}

pub fn monitors() -> Vec<Monitor> {
    let mut screens: Vec<Monitor> = vec![];
    // The synchronous callbacks borrow these stack locals only until enumeration returns.
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(display),
            &mut screens as *mut _ as LPARAM,
        );
        if screens.is_empty() {
            let bottom = GetSystemMetrics(SM_CYSCREEN).max(1);
            screens.push(Monitor {
                right: GetSystemMetrics(SM_CXSCREEN).max(1),
                bottom,
                floor: bottom,
                ..Default::default()
            });
        }
    }
    screens.sort_unstable_by_key(|m| (m.left, m.top));
    screens
}

struct Context {
    ui: HWND,
    list: Vec<Window>,
    masks: Vec<Window>,
}

unsafe fn skip(h: HWND, class: &[u16]) -> bool {
    let style = GetWindowLongW(h, GWL_STYLE) as u32;
    if style & WS_POPUP != 0 && style & (WS_CAPTION | WS_THICKFRAME) == 0
        || GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
    {
        return true;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    if pid == std::process::id() {
        return true;
    }
    [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "Shell_InputSwitchTopLevelWindow",
        "MultitaskingViewFrame",
        "#32768",
        "Xaml_WindowedPopupClass",
        "PopupHost",
        "Windows.UI.Core.CoreWindow",
    ]
    .iter()
    .any(|name| class.iter().copied().eq(name.encode_utf16()))
}

unsafe extern "system" fn visit(h: HWND, data: LPARAM) -> BOOL {
    let ctx = &mut *(data as *mut Context);
    let own = h == ctx.ui;
    if IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
        return TRUE;
    }
    let mut buf = [0u16; 128];
    let len = GetClassNameW(h, buf.as_mut_ptr(), 128) as usize;
    let class = &buf[..len];
    let menu = [
        "#32768",
        "Xaml_WindowedPopupClass",
        "PopupHost",
        "Microsoft.UI.Content.PopupWindowSiteBridge",
    ]
    .iter()
    .any(|name| class.iter().copied().eq(name.encode_utf16()));
    if !own && !menu && skip(h, class) {
        return TRUE;
    }
    let mut cloaked: u32 = 0;
    if DwmGetWindowAttribute(
        h,
        DWMWA_CLOAKED as u32,
        (&mut cloaked as *mut u32).cast(),
        size_of::<u32>() as u32,
    ) >= 0
        && cloaked != 0
    {
        return TRUE;
    }
    let mut r: RECT = zeroed();
    if DwmGetWindowAttribute(
        h,
        DWMWA_EXTENDED_FRAME_BOUNDS as u32,
        (&mut r as *mut RECT).cast(),
        size_of::<RECT>() as u32,
    ) < 0
        && GetWindowRect(h, &mut r) == 0
    {
        return TRUE;
    }
    let rect = Window {
        id: h as usize,
        own,
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    };
    if menu || own {
        ctx.masks.push(rect);
    }
    if menu {
        return TRUE;
    }
    if !(80..=131072).contains(&r.right.saturating_sub(r.left))
        || r.bottom.saturating_sub(r.top) < 40
    {
        return TRUE;
    }
    // EnumWindows delivers frontmost windows first. Ignore fully hidden ledges.
    if !ctx.list.iter().any(|w| covers(w, &r)) {
        ctx.list.push(rect);
    }
    TRUE
}

fn covers(w: &Window, r: &RECT) -> bool {
    w.left <= r.left + 8 && w.right >= r.right - 8 && w.top <= r.top && w.bottom >= r.top + 4
}

pub fn windows(ui: HWND) -> (Vec<Window>, Vec<Window>) {
    let mut ctx = Context {
        ui,
        list: Vec::with_capacity(8),
        masks: vec![],
    };
    unsafe {
        EnumWindows(Some(visit), &mut ctx as *mut _ as LPARAM);
    }
    (ctx.list, ctx.masks)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_fully_covered_ledge_is_hidden() {
        let w = Window {
            left: -800,
            top: 50,
            right: 0,
            bottom: 400,
            ..Default::default()
        };
        let r = RECT {
            left: -808,
            top: 100,
            right: 8,
            bottom: 520,
        };
        assert!(covers(&w, &r));
        assert!(!covers(&w, &RECT { right: 90, ..r }));
        assert!(!covers(&w, &RECT { top: 48, ..r }));
    }
}
