use super::*;
use windows_sys::Win32::UI::Shell::*;
pub const EVENT: u32 = WM_APP + 101;
pub unsafe fn icon() -> HICON {
    let mut rgba = [0u32; 32 * 32];
    let mut mask = [255u8; 128];
    for i in 0..6 {
        let a = i as f32 * std::f32::consts::PI / 3.;
        let (sn, cs) = a.sin_cos();
        for y in 0..32 {
            for x in 0..32 {
                let (dx, dy) = (x as f32 - 15.5, y as f32 - 15.5);
                let (u, v) = (dx * cs + dy * sn, (dy * cs - dx * sn).abs());
                if (0.0..14.5).contains(&u) && (v < 1.35 || (v < 5. && (u - v - 7.).abs() < 1.45)) {
                    rgba[y * 32 + x] = 0xff89dcff;
                    mask[y * 4 + x / 8] &= !(128 >> (x % 8));
                }
            }
        }
    }
    CreateIcon(
        GetModuleHandleW(null()),
        32,
        32,
        1,
        32,
        mask.as_ptr(),
        rgba.as_ptr().cast(),
    )
}
pub unsafe fn notify(cmd: u32) {
    let mut n: NOTIFYICONDATAW = zeroed();
    n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = HOST.get();
    n.hIcon = ICON.get();
    n.uID = 1;
    n.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
    n.uCallbackMessage = EVENT;
    let tip = wide(if settings().paused {
        "Flake 3.3 · Пауза — нажмите для запуска"
    } else {
        "Flake 3.3 · Снег идёт — нажмите для паузы"
    });
    n.szTip[..tip.len()].copy_from_slice(&tip);
    Shell_NotifyIconW(cmd, &n);
}
unsafe fn item(h: HMENU, id: usize, label: &str, on: bool) {
    AppendMenuW(
        h,
        if on { MF_CHECKED } else { MF_STRING },
        id,
        wide(label).as_ptr(),
    );
}
pub unsafe fn menu() {
    let s = settings();
    let h = CreatePopupMenu();
    if h.is_null() {
        return;
    }
    item(h, 1002, "Настройки Flake…", false);
    item(
        h,
        1001,
        if s.paused {
            "Продолжить снег"
        } else {
            "Пауза\tCtrl+Alt+P"
        },
        false,
    );
    AppendMenuW(h, MF_SEPARATOR, 0, null());
    for (i, label) in [
        "Клики сквозь снег",
        "Варежка\tCtrl+Alt+M",
        "Снежки и снеговики\tCtrl+Alt+S",
    ]
    .iter()
    .enumerate()
    {
        item(h, 1003 + i, label, s.mode == i as i32)
    }
    item(h, 1006, "Убрать снег", false);
    item(h, 1010, "Вызвать снегоуборщик", false);
    AppendMenuW(h, MF_SEPARATOR, 0, null());
    for (base, label, opts, v) in [
        (
            1007,
            "Погода",
            ["Лёгкий снег", "Ровный снег", "Метель"],
            s.weather,
        ),
        (
            1011,
            "Живые обои",
            ["Выключены", "Домик в зимнем лесу", "Крыльцо"],
            s.wallpaper,
        ),
    ] {
        let sub = CreatePopupMenu();
        for (i, name) in opts.iter().enumerate() {
            item(sub, base + i, name, v == i as i32)
        }
        AppendMenuW(h, MF_POPUP, sub as usize, wide(label).as_ptr());
    }
    item(h, 1014, "Гирлянды", s.garland != 0);
    item(h, 1015, "Автозапуск", s.autostart);
    AppendMenuW(h, MF_SEPARATOR, 0, null());
    item(h, 1016, "Проверить обновления…", false);
    item(h, 1099, "Выход", false);
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    SetForegroundWindow(HOST.get());
    TrackPopupMenu(
        h,
        TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
        p.x,
        p.y,
        0,
        HOST.get(),
        null(),
    );
    DestroyMenu(h);
    PostMessageW(HOST.get(), WM_NULL, 0, 0);
}
pub fn command(id: usize) {
    let mut s = settings();
    match id {
        1001 => s.paused = !s.paused,
        1002 => return ui::show(UI.get()),
        1003..=1005 => s.mode = id as i32 - 1003,
        1006 => return action(1),
        1007..=1009 => s.weather = id as i32 - 1007,
        1010 => return action(2),
        1011..=1013 => s.wallpaper = id as i32 - 1011,
        1014 => s.garland = if s.garland == 0 { 2 } else { 0 },
        1015 => s.autostart = !s.autostart,
        1016 => return update::manual(),
        1099 => return action(4),
        _ => return,
    }
    change(s)
}
