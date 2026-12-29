#![windows_subsystem = "windows"]
mod config;
mod engine;
mod model;
mod render;
mod tracker;
mod tray;
mod update;
const UPDATE_NAME: &str = "Flake";
mod ui;

use engine::Engine;
use model::*;
use render::Surface;
use std::{
    cell::{Cell, RefCell},
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{
        Controls::Dialogs::*,
        HiDpi::*,
        Input::KeyboardAndMouse::*,
        Shell::{NIM_ADD, NIM_DELETE, NIM_MODIFY},
        WindowsAndMessaging::*,
    },
};
thread_local! {
 static HOST:Cell<HWND>=const{Cell::new(null_mut())};
 static ICON:Cell<HICON>=const{Cell::new(null_mut())};
 static UI:Cell<HWND>=const{Cell::new(null_mut())};
 static PREFS:RefCell<Settings>=RefCell::new(Settings::default());
 static TASKBAR:Cell<u32>=const{Cell::new(0)};
 static SCENE:RefCell<Option<Scene>>=const{RefCell::new(None)};
 static DIRTY:Cell<bool>=const{Cell::new(false)};
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn settings() -> Settings {
    PREFS.with_borrow(Clone::clone)
}
fn warn(s: &str) {
    unsafe {
        MessageBoxW(
            UI.get(),
            wide(s).as_ptr(),
            wide("Flake").as_ptr(),
            MB_ICONWARNING,
        );
    }
}
fn flush() {
    if DIRTY.replace(false) && config::save(&settings()).is_err() {
        warn("Не удалось сохранить настройки Flake. Проверьте доступ к папке AppData.");
    }
}
fn change(mut s: Settings) {
    unsafe {
        let prev = settings();
        if s == prev {
            return;
        }
        if prev.autostart != s.autostart && !config::autostart(s.autostart) {
            s.autostart = prev.autostart;
            warn("Не удалось изменить автозапуск.")
        }
        let mode = s.mode;
        if mode == 2
            && prev.mode != 2
            && RegisterHotKey(HOST.get(), 4, MOD_NOREPEAT, VK_ESCAPE as u32) == 0
        {
            warn("Esc занята другим приложением. Режим снежков не включён, чтобы сохранить управление мышью.");
            return;
        }
        let refresh_tip = prev.paused != s.paused;
        PREFS.replace(s);
        if prev.mode != mode {
            if prev.mode == 2 {
                UnregisterHotKey(HOST.get(), 4);
            }
            SetWindowPos(
                UI.get(),
                if mode == 2 {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                },
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        scene(|a| {
            a.redraw = true;
            a.last_wall = None;
        });
        DIRTY.set(true);
        SetTimer(HOST.get(), 2, 400, None);
        if refresh_tip {
            tray::notify(NIM_MODIFY);
        }
        InvalidateRect(UI.get(), null(), 0);
    }
}
fn action(id: i32) {
    unsafe {
        match id {
            1 => scene(|a| {
                a.engine.clear();
                a.redraw = true
            }),
            2 => scene(|a| {
                a.engine.plow();
                a.redraw = true
            }),
            3 => {
                let mut buf = [0u16; 32768];
                let filter = wide("Изображения (*.png, *.jpg, *.bmp)\0*.png;*.jpg;*.jpeg;*.bmp\0");
                let mut of: OPENFILENAMEW = zeroed();
                of.lStructSize = size_of::<OPENFILENAMEW>() as u32;
                of.hwndOwner = UI.get();
                of.lpstrFilter = filter.as_ptr();
                of.lpstrFile = buf.as_mut_ptr();
                of.nMaxFile = buf.len() as u32;
                of.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR;
                if GetOpenFileNameW(&mut of) != 0 {
                    let path = String::from_utf16_lossy(
                        &buf[..buf.iter().position(|&x| x == 0).unwrap_or(buf.len())],
                    );
                    if !matches!(image::image_dimensions(&path), Ok((1..=8192, 1..=8192))) {
                        warn("Не удалось открыть изображение. Выберите PNG, JPEG или BMP до 8192 × 8192.");
                        return;
                    }
                    let mut s = settings();
                    s.image = path;
                    s.plow_type = 4;
                    change(s)
                }
            }
            4 => PostQuitMessage(0),
            _ => {}
        }
    }
}
const HOST_CLASS: &str = "FlakeMessageWindowClass";
const OVERLAY: &str = "FlakeOverlayWindowClass";
const INPUT: &str = "FlakeInput";
const WALL: &str = "FlakeWallpaperWindowClass";
struct Layer(HWND);
impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
unsafe fn layer(m: Monitor, name: &str) -> Option<Layer> {
    let mut flags = WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE;
    if name != INPUT {
        flags |= WS_EX_TRANSPARENT
    }
    if name != WALL {
        flags |= WS_EX_TOPMOST
    }
    let hwnd = CreateWindowExW(
        flags,
        wide(name).as_ptr(),
        null(),
        WS_POPUP,
        m.left,
        m.top,
        m.right - m.left,
        if name == INPUT { m.floor } else { m.bottom } - m.top,
        null_mut(),
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    if hwnd.is_null() {
        return None;
    }
    if name == INPUT {
        SetLayeredWindowAttributes(hwnd, 0, 1, LWA_ALPHA);
    }
    Some(Layer(hwnd))
}
struct Screen {
    overlay: Layer,
    draw: Surface,
    input: Option<Layer>,
    wall: Option<(Layer, Surface)>,
}
struct Scene {
    engine: Engine,
    buddy: engine::bridge::Bridge,
    screens: Vec<Screen>,
    last: Instant,
    last_check: Option<Instant>,
    last_wall: Option<Instant>,
    redraw: bool,
    windows: Vec<Window>,
    masks: Vec<Window>,
}
fn scene(f: impl FnOnce(&mut Scene)) {
    SCENE.with(|c| {
        if let Ok(mut a) = c.try_borrow_mut() {
            if let Some(a) = a.as_mut() {
                f(a)
            }
        }
    })
}
impl Scene {
    unsafe fn new() -> Option<Self> {
        let monitors = tracker::monitors();
        if monitors.is_empty() {
            return None;
        }
        let mut screens = Vec::new();
        for &m in &monitors {
            let overlay = layer(m, OVERLAY)?;
            ShowWindow(overlay.0, SW_SHOWNOACTIVATE);
            screens.push(Screen {
                overlay,
                draw: Surface::new(m)?,
                input: None,
                wall: None,
            });
        }
        Some(Self {
            engine: Engine::new(monitors),
            buddy: Default::default(),
            screens,
            last: Instant::now(),
            last_check: None,
            last_wall: None,
            redraw: true,
            windows: vec![],
            masks: vec![],
        })
    }
    unsafe fn tick(&mut self, s: &Settings) {
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f32().min(0.1);
        self.last = now;
        if self
            .last_check
            .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(150))
        {
            self.last_check = Some(now);
            let (w, masks) = tracker::windows(UI.get());
            if masks != self.masks {
                self.masks = masks;
                self.redraw = true;
            }
            if self.windows != w {
                self.windows = w;
                self.engine.windows(self.windows.clone());
                self.redraw = true;
            }
        }
        if s.mode == 1 {
            let mut p: POINT = zeroed();
            if GetCursorPos(&mut p) != 0 {
                self.engine.mouse_move(p.x as f32, p.y as f32, s);
            }
        }
        self.redraw |= self.buddy.tick(&mut self.engine, s);
        if !self.redraw && !self.engine.active(s) {
            return;
        }
        self.engine.update(dt, s);
        let wall_due = self
            .last_wall
            .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(100));
        if wall_due {
            self.last_wall = Some(now)
        }
        for (i, d) in self.screens.iter_mut().enumerate() {
            let m = self.engine.monitors[i];
            if s.mode == 2 && d.input.is_none() {
                d.input = layer(m, INPUT);
                if let Some(h) = &d.input {
                    ShowWindow(h.0, SW_SHOWNOACTIVATE);
                    SetWindowPos(
                        UI.get(),
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            } else if s.mode != 2 {
                d.input = None;
            }
            if s.wallpaper == 0 {
                d.wall = None
            } else if wall_due {
                if d.wall.is_none() {
                    if let (Some(h), Some(draw)) = (layer(m, WALL), Surface::new(m)) {
                        SetWindowPos(
                            h.0,
                            HWND_BOTTOM,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                        d.wall = Some((h, draw));
                    }
                }
                if let Some((h, draw)) = &mut d.wall {
                    draw.wallpaper(h.0, &self.engine, s, i)
                }
            }
            d.draw.overlay(d.overlay.0, &self.engine, s, i, &self.masks);
        }
        self.redraw = false;
    }
}
unsafe extern "system" fn input_proc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_NCHITTEST => {
            let ui = UI.get();
            let mut r = zeroed();
            let pt = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            if IsWindowVisible(ui) != 0
                && IsIconic(ui) == 0
                && GetWindowRect(ui, &mut r) != 0
                && PtInRect(&r, pt) != 0
            {
                return HTTRANSPARENT as isize;
            }
            HTCLIENT as isize
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE => {
            let mut p = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            ClientToScreen(h, &mut p);
            let (x, y) = (p.x as f32, p.y as f32);
            let s = settings();
            if msg == WM_LBUTTONDOWN {
                SetCapture(h);
            }
            if msg == WM_LBUTTONUP {
                ReleaseCapture();
            }
            scene(|a| {
                match msg {
                    WM_MOUSEMOVE => a.engine.mouse_move(x, y, &s),
                    WM_LBUTTONUP => a.engine.mouse_up(x, y, true, &s),
                    _ => a.engine.mouse_down(x, y, msg == WM_LBUTTONDOWN, &s),
                }
                a.redraw = true;
            });
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}
unsafe extern "system" fn host_proc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_TIMER if w == 1 => {
            let s = settings();
            scene(|a| a.tick(&s));
        }
        WM_TIMER if w == 2 => {
            KillTimer(h, 2);
            flush()
        }
        WM_HOTKEY => {
            let mut s = settings();
            match w {
                1 | 2 => s.mode = if s.mode == w as i32 { 0 } else { w as i32 },
                3 => s.paused = !s.paused,
                4 => s.mode = 0,
                _ => {}
            }
            change(s)
        }
        WM_COMMAND => tray::command(w & 65535),
        tray::EVENT => match l as u32 {
            WM_LBUTTONUP => tray::command(1001),
            WM_RBUTTONUP => tray::menu(),
            _ => {}
        },
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE
            if msg == WM_DISPLAYCHANGE || w == SPI_SETWORKAREA as usize =>
        {
            SetTimer(h, 3, 200, None);
        }
        WM_TIMER if w == 3 => {
            KillTimer(h, 3);
            if let Some(new) = Scene::new() {
                SCENE.replace(Some(new));
            }
        }
        WM_CLOSE => PostQuitMessage(0),
        WM_ENDSESSION if w != 0 => flush(),
        x if x == WM_APP + 102 => {
            let mut s = settings();
            s.paused = false;
            change(s);
            ui::show(UI.get());
        }
        x if x != 0 && x == TASKBAR.get() => tray::notify(NIM_ADD),
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}
unsafe fn run() {
    let mutex = CreateMutexW(
        null(),
        0,
        wide("Local\\FlakeWindowsSingleInstanceMutex").as_ptr(),
    );
    if mutex.is_null() {
        warn("Не удалось запустить Flake.");
        return;
    }
    if GetLastError() == ERROR_ALREADY_EXISTS {
        let h = FindWindowW(wide(HOST_CLASS).as_ptr(), wide("FlakeMsg").as_ptr());
        if !h.is_null() {
            let mut pid = 0;
            GetWindowThreadProcessId(h, &mut pid);
            AllowSetForegroundWindow(pid);
            PostMessageW(h, WM_APP + 102, 0, 0);
        }
        CloseHandle(mutex);
        return;
    }
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    PREFS.replace(config::load());
    TASKBAR.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
    let instance = GetModuleHandleW(null());
    for name in [HOST_CLASS, OVERLAY, WALL, INPUT] {
        let mut wc: WNDCLASSW = zeroed();
        let class = wide(name);
        wc.lpszClassName = class.as_ptr();
        wc.hInstance = instance;
        wc.lpfnWndProc = Some(match name {
            HOST_CLASS => host_proc,
            INPUT => input_proc,
            _ => DefWindowProcW,
        });
        if name == INPUT {
            wc.hbrBackground = GetStockObject(BLACK_BRUSH).cast();
            wc.hCursor = LoadCursorW(null_mut(), IDC_HAND);
        }
        if RegisterClassW(&wc) == 0 {
            warn("Не удалось создать класс окна Flake.");
            return;
        }
    }
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        wide(HOST_CLASS).as_ptr(),
        wide("FlakeMsg").as_ptr(),
        WS_POPUP,
        0,
        0,
        0,
        0,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    HOST.set(h);
    UI.set(ui::create());
    ICON.set(tray::icon());
    if h.is_null() || UI.get().is_null() {
        warn("Не удалось создать окно Flake.");
        return;
    }
    let Some(a) = Scene::new() else {
        warn("Не удалось создать слой снега.");
        return;
    };
    SCENE.replace(Some(a));
    tray::notify(NIM_ADD);
    for (id, key) in [(1, b'M'), (2, b'S'), (3, b'P')] {
        RegisterHotKey(h, id, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, key as u32);
    }
    if settings().first_run || !std::env::args_os().any(|a| a == "--startup") {
        ui::show(UI.get())
    }
    let mut msg: MSG = zeroed();
    SetPropW(h, wide("Buddy.Bridge.1").as_ptr(), 1usize as HANDLE);
    let epoch = Instant::now();
    let mut frame = 0u64;
    'app: loop {
        for _ in 0..128 {
            if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                break;
            }
            if msg.message == WM_QUIT {
                break 'app;
            }
            if update::dialog(&mut msg) {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        update::tick(false);
        let now = epoch.elapsed().as_nanos() as u64;
        let due = frame * 1_000_000_000 / 24;
        if now < due {
            MsgWaitForMultipleObjectsEx(
                0,
                std::ptr::null(),
                (due - now).div_ceil(1_000_000) as _,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
            continue;
        }
        let s = settings();
        scene(|a| a.tick(&s));
        frame = (frame + 1)
            .max(((epoch.elapsed().as_nanos() + 12_000_000) * 24 / 1_000_000_000) as u64 + 1);
    }
    flush();
    RemovePropW(h, wide("Buddy.Bridge.1").as_ptr());
    KillTimer(h, 2);
    for i in 1..=4 {
        UnregisterHotKey(h, i);
    }
    tray::notify(NIM_DELETE);
    DestroyIcon(ICON.get());
    SCENE.replace(None);
    DestroyWindow(UI.get());
    DestroyWindow(h);
    CloseHandle(mutex);
}
fn main() {
    unsafe {
        if std::env::args_os().any(|a| a == "--buddy-test") {
            test_scene()
        } else {
            run()
        }
    }
}

// An isolated, click-through scene for the integration benchmark. No UI, preferences or hotkeys.
unsafe fn test_scene() {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let name = wide(OVERLAY);
    let class = WNDCLASSW {
        lpfnWndProc: Some(DefWindowProcW),
        lpszClassName: name.as_ptr(),
        hInstance: GetModuleHandleW(null()),
        ..zeroed()
    };
    if RegisterClassW(&class) == 0 {
        return;
    }
    let Some(mut scene) = Scene::new() else {
        return;
    };
    let prefs = Settings::default();
    for row in &mut scene.engine.bottom {
        row.fill(21.);
    }
    let start = Instant::now();
    let mut frame = 0u64;
    let mut msg: MSG = zeroed();
    while start.elapsed() < Duration::from_secs(60) {
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message == WM_QUIT {
                return;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let elapsed = start.elapsed().as_nanos() as u64;
        let due = frame * 1_000_000_000 / 24;
        if elapsed < due {
            MsgWaitForMultipleObjectsEx(
                0,
                null(),
                (due - elapsed).div_ceil(1_000_000) as _,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
            continue;
        }
        frame = frame.max(elapsed * 24 / 1_000_000_000) + 1;
        scene.tick(&prefs);
    }
}
