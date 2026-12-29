use crate::{action, change, model::Settings, settings, wide};
use std::{cell::RefCell, mem::zeroed, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::GetDpiForSystem, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const W: i32 = 804;
const H: i32 = 568;
const CLEAR_NOTICE: usize = 1;
const BG: u32 = 0x0e1726;
const CARD: u32 = 0x192638;
const SLOT: u32 = 0x293b51;
const TEXT: u32 = 0xf1f6fc;
const DIM: u32 = 0xb0c3d9;
const ICE: u32 = 0x80e0f6;
const INK: u32 = 0x062536;
const TABS: [&str; 5] = ["Снегопад", "Снежки", "Уборка", "Возможности", "Как играть"];

#[derive(Clone, Copy, PartialEq)]
enum Cmd {
    Tab(usize),
    Pause,
    Weather(i32),
    Wind,
    Drifts,
    Height,
    Garland(i32),
    Scene(i32),
    Startup,
    Mode(i32),
    Size,
    Shape(i32),
    AutoPlow,
    Plow(i32),
    RemoveBg,
    Action(i32),
}

#[derive(Clone, Copy)]
struct Hit {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    cmd: Cmd,
}

impl Hit {
    fn slider(self) -> bool {
        matches!(self.cmd, Cmd::Wind | Cmd::Height | Cmd::Size)
    }
    fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

#[derive(Default)]
struct Ui {
    tab: usize,
    hits: Vec<Hit>,
    drag: Option<Hit>,
    focus: Option<usize>,
    cleared: bool,
}
thread_local! { static STATE:RefCell<Ui> = RefCell::new(Ui::default()); }

fn color(c: u32) -> u32 {
    c.swap_bytes() >> 8
}

struct Canvas<'a> {
    dc: HDC,
    state: &'a mut Ui,
    fonts: [HFONT; 5],
}

impl Canvas<'_> {
    fn rect(&self, x: i32, y: i32, w: i32, h: i32, r: i32, c: u32) {
        unsafe {
            SetDCBrushColor(self.dc, color(c));
            RoundRect(self.dc, x, y, x + w, y + h, r * 2, r * 2);
        }
    }

    fn label(&self, x: i32, y: i32, w: i32, h: i32, text: &str, font: usize, c: u32, center: bool) {
        unsafe {
            SelectObject(self.dc, self.fonts[font]);
            SetTextColor(self.dc, color(c));
            let mut r = RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };
            DrawTextW(
                self.dc,
                wide(text).as_ptr(),
                -1,
                &mut r,
                DT_NOPREFIX
                    | DT_SINGLELINE
                    | DT_VCENTER
                    | DT_END_ELLIPSIS
                    | if center { DT_CENTER } else { DT_LEFT },
            );
        }
    }

    fn hit(&mut self, x: i32, y: i32, w: i32, h: i32, cmd: Cmd) {
        if self.state.focus == Some(self.state.hits.len()) {
            let r = RECT {
                left: x - 2,
                top: y - 2,
                right: x + w + 2,
                bottom: y + h + 2,
            };
            unsafe {
                DrawFocusRect(self.dc, &r);
            }
        }
        self.state.hits.push(Hit { x, y, w, h, cmd });
    }

    fn button(&mut self, x: i32, y: i32, w: i32, t: &str, on: bool, cmd: Cmd) {
        self.rect(x, y, w, 36, 9, if on { ICE } else { SLOT });
        self.label(x, y, w, 36, t, 1, if on { INK } else { TEXT }, true);
        self.hit(x, y, w, 36, cmd);
    }

    fn shovel(&mut self, x: i32, y: i32, w: i32) {
        let label = if self.state.cleared {
            "Снег убран"
        } else {
            "Лопата · убрать всё"
        };
        self.button(x, y, w, label, self.state.cleared, Cmd::Action(1));
    }

    fn group(&mut self, y: i32, key: &str, items: &[&str], v: i32, cmd: fn(i32) -> Cmd) {
        self.label(240, y, 149, 36, key, 2, TEXT, false);
        let width = 372 / items.len() as i32;
        for (i, t) in items.iter().enumerate() {
            let i = i as i32;
            self.button(390 + i * width, y, width - 6, t, v == i, cmd(i));
        }
    }

    fn toggle(&mut self, y: i32, t: &str, on: bool, cmd: Cmd) {
        self.label(240, y, 450, 36, t, 2, TEXT, false);
        self.rect(710, y + 6, 46, 24, 12, if on { ICE } else { 0x49607b });
        self.rect(
            if on { 735 } else { 713 },
            y + 9,
            18,
            18,
            9,
            if on { INK } else { TEXT },
        );
        self.hit(240, y, 516, 36, cmd);
    }

    fn slider(&mut self, y: i32, t: &str, v: f32, readout: &str, cmd: Cmd) {
        self.label(240, y, 148, 36, t, 2, TEXT, false);
        self.rect(398, y + 15, 280, 6, 3, 0x3e5671);
        let dx = (280. * v.clamp(0., 1.)).round() as i32;
        if dx > 1 {
            self.rect(398, y + 15, dx, 6, 3, ICE);
        }
        self.rect(389 + dx, y + 9, 18, 18, 9, TEXT);
        self.label(687, y, 72, 36, readout, 1, ICE, true);
        self.hit(389, y, 298, 36, cmd);
    }

    fn polygon(&self, c: u32, points: &[(i32, i32)]) {
        let v: Vec<_> = points.iter().map(|&(x, y)| POINT { x, y }).collect();
        unsafe {
            SetDCBrushColor(self.dc, color(c));
            Polygon(self.dc, v.as_ptr(), v.len() as i32);
        }
    }

    fn sky(&self) {
        self.rect(0, 0, 196, H, 0, 0x142238);
        for i in 0..68 {
            let d = 2 + i % 3;
            self.rect(
                4 + (i * 83) % 185,
                333 + (i * i * 31 + 71 * i) % 155,
                d,
                d,
                2,
                if d == 4 { 0xb7e6ff } else { 0x6087a7 },
            );
        }
        self.rect(107, 360, 57, 57, 29, 0x25445d);
        self.rect(114, 367, 43, 43, 22, 0xc0eafb);
        self.polygon(
            0x365778,
            &[
                (0, 432),
                (35, 396),
                (103, 460),
                (152, 416),
                (196, 448),
                (196, H),
                (0, H),
            ],
        );
        self.polygon(
            0x88afca,
            &[
                (4, 428),
                (35, 396),
                (63, 422),
                (39, 411),
                (36, 419),
                (28, 414),
            ],
        );
        self.polygon(
            0x1e3e5a,
            &[
                (0, 473),
                (47, 433),
                (85, 473),
                (134, 442),
                (196, 484),
                (196, H),
                (0, H),
            ],
        );
        self.polygon(
            0x2d5872,
            &[
                (0, 495),
                (72, 469),
                (156, 479),
                (196, 460),
                (196, H),
                (0, H),
            ],
        );
        for (x, y, h) in [
            (12, 513, 60),
            (36, 521, 89),
            (62, 522, 53),
            (79, 508, 41),
            (145, 496, 45),
            (169, 491, 73),
            (189, 487, 50),
        ] {
            for j in 0..3 {
                let r = h * (15 + j * 3) / 100;
                let b = y - h * (2 - j) / 4;
                self.polygon(0x102c41, &[(x - r, b), (x, b - h / 2), (x + r, b)]);
            }
        }
        self.polygon(
            0x5886a0,
            &[
                (0, 497),
                (67, 516),
                (143, 521),
                (196, 514),
                (196, H),
                (0, H),
            ],
        );
        self.polygon(
            0x9dc9dc,
            &[(0, 550), (117, 510), (196, 482), (196, H), (0, H)],
        );
        self.polygon(
            0xc5e6f4,
            &[(0, 544), (68, 536), (196, 560), (196, H), (0, H)],
        );
    }

    fn page(&mut self, s: &Settings) {
        use Cmd::*;
        let page = self.state.tab;
        self.state.hits.clear();
        self.rect(0, 0, W, H, 0, BG);
        self.sky();
        self.label(16, 16, 42, 49, "❄", 4, ICE, true);
        self.label(64, 16, 86, 49, "Flake", 4, TEXT, false);
        self.label(143, 20, 45, 46, "3.3", 0, DIM, false);
        for (i, t) in TABS.iter().enumerate() {
            let y = 87 + 43 * i as i32;
            if i == page {
                self.rect(12, y, 172, 38, 10, 0x254559);
                self.rect(12, y + 9, 4, 20, 2, ICE);
            }
            self.label(
                29,
                y,
                150,
                38,
                t,
                2,
                if page == i { ICE } else { TEXT },
                false,
            );
            self.hit(12, y, 172, 38, Tab(i));
        }
        self.label(220, 18, 300, 46, TABS[page], 4, TEXT, false);
        self.rect(529, 37, 9, 9, 5, if s.paused { 0xffcc79 } else { 0x74e0bd });
        self.label(
            545,
            23,
            93,
            36,
            if s.paused {
                "На паузе"
            } else {
                "Снег идёт"
            },
            0,
            DIM,
            false,
        );
        self.button(
            640,
            23,
            140,
            if s.paused {
                "Продолжить"
            } else {
                "Пауза"
            },
            s.paused,
            Pause,
        );
        match page {
            0 => {
                self.rect(220, 80, 560, 130, 16, CARD);
                self.group(
                    100,
                    "Интенсивность",
                    &["Лёгкий", "Ровный", "Метель"],
                    s.weather,
                    Weather,
                );
                let wind = (s.wind * 100.).round() as i32;
                self.slider(
                    155,
                    "Ветер",
                    (s.wind + 1.) / 2.,
                    &format!("{wind:+}%"),
                    Wind,
                );
                self.rect(220, 224, 560, 183, 16, CARD);
                self.toggle(243, "Сугробы на окнах", s.window_drifts, Drifts);
                self.slider(
                    297,
                    "Высота сугроба",
                    (s.max_drift - 8.) / 52.,
                    &format!("{:.0} пкс", s.max_drift),
                    Height,
                );
                self.group(
                    351,
                    "Гирлянда",
                    &["Выкл.", "Мигание", "Волна"],
                    s.garland,
                    Garland,
                );
                self.rect(220, 421, 560, 127, 16, CARD);
                self.group(
                    439,
                    "Живые обои",
                    &["Выкл.", "Домик в лесу", "Крыльцо"],
                    s.wallpaper,
                    Scene,
                );
                self.toggle(
                    493,
                    "Запускать Flake вместе с Windows",
                    s.autostart,
                    Startup,
                );
            }
            1 => {
                self.rect(220, 80, 560, 149, 16, CARD);
                self.group(
                    100,
                    "Режим мыши",
                    &["Сквозной", "Варежка", "Снежки"],
                    s.mode,
                    Mode,
                );
                let hint = match s.mode {
                    1 => [
                        "Ведите курсором по сугробу, чтобы смахнуть снег.",
                        "Клики по окнам по-прежнему работают.",
                    ],
                    2 => [
                        "Зажмите левую кнопку на сугробе над окном или панелью задач.",
                        "Катите по снегу. В воздухе снежок не растёт. Для выхода — Esc.",
                    ],
                    _ => [
                        "Клики проходят сквозь снежинки к приложениям.",
                        "Выберите «Варежка» или «Снежки», чтобы поиграть.",
                    ],
                };
                for (i, t) in hint.iter().enumerate() {
                    self.label(240, 153 + 25 * i as i32, 515, 24, t, 0, DIM, false);
                }
                self.rect(220, 243, 560, 131, 16, CARD);
                self.group(
                    262,
                    "Форма",
                    &["Круглый", "Кристалл", "Пушистый"],
                    s.shape,
                    Shape,
                );
                self.slider(
                    318,
                    "Размер снежка",
                    (s.snowball_size - 0.5) / 1.5,
                    &format!("{:.0}%", s.snowball_size * 100.),
                    Size,
                );
                self.rect(220, 388, 560, 160, 16, CARD);
                self.label(240, 404, 510, 28, "Соберите снеговика", 3, TEXT, false);
                self.label(
                    240,
                    440,
                    515,
                    26,
                    "Положите один снежок на другой. Сверху можно добавить третий.",
                    0,
                    DIM,
                    false,
                );
                self.button(240, 489, 228, "Как играть", false, Tab(4));
                self.shovel(484, 489, 272);
            }
            2 => {
                self.rect(220, 80, 560, 142, 16, CARD);
                self.toggle(97, "Автоматическая уборка", s.plow_enabled, AutoPlow);
                self.label(
                    240,
                    134,
                    510,
                    25,
                    "Снегоуборщик выезжает, когда над панелью задач наметает сугроб.",
                    0,
                    DIM,
                    false,
                );
                self.button(240, 169, 244, "Выехать сейчас", true, Action(2));
                self.shovel(500, 169, 256);
                self.rect(220, 236, 560, 161, 16, CARD);
                self.label(240, 249, 510, 28, "Снегоуборщик", 3, TEXT, false);
                for (i, t) in [
                    "Трактор",
                    "Ретро-трактор",
                    "Снегоход",
                    "Пингвин с лопатой",
                    "Своя картинка",
                ]
                .iter()
                .enumerate()
                {
                    let i = i as i32;
                    let (x, y, w) = if i < 3 {
                        (240 + i * 175, 289, 166)
                    } else {
                        (240 + (i - 3) * 262, 338, 254)
                    };
                    self.button(x, y, w, t, s.plow_type == i, Plow(i));
                }
                self.rect(220, 411, 560, 137, 16, CARD);
                self.button(240, 430, 190, "Выбрать картинку…", false, Action(3));
                let filename = std::path::Path::new(&s.image)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("PNG, JPG или BMP");
                self.label(447, 430, 305, 36, filename, 0, DIM, false);
                self.toggle(
                    484,
                    "Убирать однотонный фон картинки",
                    s.remove_bg,
                    RemoveBg,
                );
            }
            _ => self.guide(page == 4),
        }
    }
    fn guide(&mut self, help: bool) {
        let sections = if help {
            [
                (
                    "Пауза     Ctrl + Alt + P",
                    &[
                        "Нажмите снежинку в трее или используйте сочетание клавиш.",
                        "В сквозном режиме клики проходят через снег к приложениям.",
                    ][..],
                ),
                (
                    "Варежка     Ctrl + Alt + M",
                    &[
                        "Проведите мышью по сугробу. Чтобы убрать всё разом,",
                        "откройте «Уборка» и нажмите «Лопата».",
                    ],
                ),
                (
                    "Снежки     Ctrl + Alt + S",
                    &[
                        "Зажмите левую кнопку на сугробе над окном или панелью задач.",
                        "Катите по снегу. В воздухе снежок можно только переносить.",
                        "Сложите два или три шара. Правой кнопкой можно снять снежок.",
                        "Перетащите снеговика. Если уронить его с высоты, он разобьётся",
                        "и исчезнет через три секунды. Для выхода — Esc или Ctrl + Alt + S.",
                    ],
                ),
            ]
        } else {
            [
                (
                    "Снег на рабочем столе",
                    &[
                        "Выберите лёгкий снег или метель, задайте силу ветра.",
                        "Снег копится над панелью задач и на верхней кромке окон.",
                        "При перемещении окна сугроб остаётся на нём.",
                    ][..],
                ),
                (
                    "Свет и живые обои",
                    &[
                        "Гирлянды на окнах мигают или светятся волной.",
                        "Добавьте крыльцо или домик в лесу поверх своих обоев.",
                    ],
                ),
                (
                    "Игры и уборка",
                    &[
                        "Скатайте снежки разных форм и соберите снеговика.",
                        "Смахните снег варежкой или вызовите снегоуборщик.",
                        "Вместо трактора можно выбрать пингвина или своё фото.",
                        "Автоуборка запускается, когда внизу накопится снег.",
                    ],
                ),
            ]
        };
        let mut y = 80;
        for (t, lines) in sections {
            let h = 58 + lines.len() as i32 * 23;
            self.rect(220, y, 560, h, 15, CARD);
            self.label(240, y + 8, 516, 31, t, 3, ICE, false);
            for (i, line) in lines.iter().enumerate() {
                self.label(240, y + 41 + i as i32 * 23, 516, 23, line, 0, TEXT, false);
            }
            y += h + 12;
        }
        self.button(220, 511, 220, "К настройкам снега", true, Cmd::Tab(0));
        self.button(563, 511, 217, "Завершить Flake", false, Cmd::Action(4));
    }
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let target = BeginPaint(hwnd, &mut ps);
    let mut r = zeroed();
    GetClientRect(hwnd, &mut r);
    let dc = CreateCompatibleDC(target);
    let bmp = CreateCompatibleBitmap(target, r.right, r.bottom);
    if !dc.is_null() && !bmp.is_null() {
        let old = SelectObject(dc, bmp);
        let saved = SaveDC(dc);
        SetMapMode(dc, MM_ANISOTROPIC);
        SetWindowExtEx(dc, W, H, null_mut());
        SetViewportExtEx(dc, r.right, r.bottom, null_mut());
        SelectObject(dc, GetStockObject(DC_BRUSH));
        SelectObject(dc, GetStockObject(NULL_PEN));
        SetBkMode(dc, TRANSPARENT as i32);
        let fonts = [(15, 400), (15, 600), (16, 500), (18, 600), (29, 700)].map(|(h, weight)| {
            CreateFontW(
                -h,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as _,
                0,
                0,
                CLEARTYPE_QUALITY as _,
                0,
                wide("Segoe UI").as_ptr(),
            )
        });
        let s = settings();
        STATE.with_borrow_mut(|state| Canvas { dc, state, fonts }.page(&s));
        RestoreDC(dc, saved);
        for f in fonts {
            DeleteObject(f);
        }
        BitBlt(target, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old);
    }
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(hwnd, &ps);
}

fn activate(hwnd: HWND, hit: Hit, x: Option<i32>, step: i32) {
    use Cmd::*;
    let mut s = settings();
    let scale = |v: f32, min: f32, max: f32| {
        if let Some(px) = x {
            let ratio = ((px - hit.x - 9) as f32 / 280.).clamp(0., 1.);
            (min + ratio * (max - min)).round()
        } else {
            (v + step as f32).round().clamp(min, max)
        }
    };
    match hit.cmd {
        Tab(n) => {
            STATE.with_borrow_mut(|u| {
                u.tab = n;
                u.focus = None;
                u.hits.clear();
            });
            if !s.first_run {
                return;
            }
            s.first_run = false;
        }
        Pause => s.paused = !s.paused,
        Weather(i) => s.weather = i,
        Wind => s.wind = scale(s.wind * 100., -100., 100.) / 100.,
        Drifts => s.window_drifts = !s.window_drifts,
        Height => s.max_drift = scale(s.max_drift, 8., 60.),
        Garland(i) => s.garland = i,
        Scene(i) => s.wallpaper = i,
        Startup => s.autostart = !s.autostart,
        Mode(i) => s.mode = i,
        Size => s.snowball_size = scale(s.snowball_size * 100., 50., 200.) / 100.,
        Shape(i) => s.shape = i,
        AutoPlow => s.plow_enabled = !s.plow_enabled,
        Plow(4) if s.image.is_empty() => return action(3),
        Plow(i) => s.plow_type = i,
        RemoveBg => s.remove_bg = !s.remove_bg,
        Action(id) => {
            action(id);
            if id == 1 && unsafe { SetTimer(hwnd, CLEAR_NOTICE, 1500, None) } != 0 {
                STATE.with_borrow_mut(|u| u.cleared = true);
            }
            return;
        }
    }
    if s != settings() {
        change(s);
    }
}

unsafe fn point(hwnd: HWND, lp: isize) -> (i32, i32) {
    let mut r = zeroed();
    GetClientRect(hwnd, &mut r);
    (
        lp as i16 as i32 * W / r.right.max(1),
        (lp >> 16) as i16 as i32 * H / r.bottom.max(1),
    )
}

unsafe extern "system" fn window(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        WM_PAINT => paint(hwnd),
        WM_TIMER if wp == CLEAR_NOTICE => {
            KillTimer(hwnd, CLEAR_NOTICE);
            STATE.with_borrow_mut(|u| u.cleared = false);
            InvalidateRect(hwnd, null_mut(), 0);
        }
        WM_ERASEBKGND => return 1,
        WM_CLOSE => {
            ShowWindow(hwnd, SW_HIDE);
        }
        WM_LBUTTONDOWN => {
            let (x, y) = point(hwnd, lp);
            let found = STATE.with_borrow_mut(|u| {
                u.focus = None;
                let found = u.hits.iter().copied().find(|h| h.contains(x, y));
                u.drag = found.filter(|h| h.slider());
                found
            });
            if let Some(hit) = found {
                if hit.slider() {
                    SetCapture(hwnd);
                }
                activate(hwnd, hit, Some(x), 0);
            }
            InvalidateRect(hwnd, null_mut(), 0);
        }
        WM_MOUSEMOVE => {
            if let Some(hit) = STATE.with_borrow(|u| u.drag) {
                activate(hwnd, hit, Some(point(hwnd, lp).0), 0);
                InvalidateRect(hwnd, null_mut(), 0);
            }
        }
        WM_SETCURSOR if lp as u16 == HTCLIENT as u16 => {
            let mut p = zeroed();
            GetCursorPos(&mut p);
            ScreenToClient(hwnd, &mut p);
            let (x, y) = point(hwnd, ((p.y as isize) << 16) | (p.x as u16 as isize));
            if STATE.with_borrow(|u| u.hits.iter().any(|h| h.contains(x, y))) {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                return 1;
            }
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_CAPTURECHANGED | WM_LBUTTONUP => {
            if STATE.with_borrow_mut(|u| u.drag.take().is_some()) && msg == WM_LBUTTONUP {
                ReleaseCapture();
            }
        }
        WM_KEYDOWN => {
            let key = wp as u16;
            if key == VK_ESCAPE {
                ShowWindow(hwnd, SW_HIDE);
            } else if key == VK_TAB {
                let reverse = GetKeyState(VK_SHIFT as i32) < 0;
                STATE.with_borrow_mut(|u| {
                    let len = u.hits.len();
                    if len > 0 {
                        u.focus = Some(if reverse {
                            (u.focus.unwrap_or(0) + len - 1) % len
                        } else {
                            (u.focus.unwrap_or(len - 1) + 1) % len
                        });
                    }
                });
            } else if let Some(hit) =
                STATE.with_borrow(|u| u.focus.and_then(|i| u.hits.get(i).copied()))
            {
                if hit.slider() {
                    let step = match key {
                        VK_RIGHT | VK_UP => 1,
                        VK_LEFT | VK_DOWN => -1,
                        _ => 0,
                    };
                    if step != 0 {
                        activate(hwnd, hit, None, step);
                    }
                } else if matches!(key, VK_RETURN | VK_SPACE) && lp & (1 << 30) == 0 {
                    activate(hwnd, hit, None, 0);
                }
            }
            InvalidateRect(hwnd, null_mut(), 0);
        }
        WM_DPICHANGED => {
            let r = &*(lp as *const RECT);
            SetWindowPos(
                hwnd,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            InvalidateRect(hwnd, null_mut(), 0);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

pub fn create() -> HWND {
    unsafe {
        let class = wide("FlakeSettingsWindowClass");
        let inst = GetModuleHandleW(null_mut());
        let wc = WNDCLASSW {
            hInstance: inst,
            lpfnWndProc: Some(window),
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..zeroed()
        };
        RegisterClassW(&wc);
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut work = RECT {
            left: 0,
            top: 0,
            right: GetSystemMetrics(SM_CXSCREEN),
            bottom: GetSystemMetrics(SM_CYSCREEN),
        };
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
        let aw = work.right - work.left;
        let ah = work.bottom - work.top;
        let scale = (GetDpiForSystem() as f32 / 96.)
            .min((aw - 32) as f32 / W as f32)
            .min((ah - 72) as f32 / H as f32);
        let mut r = RECT {
            left: 0,
            top: 0,
            right: (W as f32 * scale) as i32,
            bottom: (H as f32 * scale) as i32,
        };
        AdjustWindowRect(&mut r, style, 0);
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        let first = settings().first_run;
        STATE.with_borrow_mut(|u| u.tab = if first { 4 } else { 0 });
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("Flake 3.3  ·  Настройки").as_ptr(),
            style,
            work.left + (aw - w) / 2,
            work.top + (ah - h) / 2,
            w,
            h,
            null_mut(),
            null_mut(),
            inst,
            null_mut(),
        );
        if !hwnd.is_null() {
            DwmSetWindowAttribute(hwnd, 20, (&1i32 as *const i32).cast(), 4);
            DwmSetWindowAttribute(hwnd, 35, (&color(BG) as *const u32).cast(), 4);
        }
        hwnd
    }
}

pub fn show(hwnd: HWND) {
    unsafe {
        ShowWindow(
            hwnd,
            if IsIconic(hwnd) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        SetForegroundWindow(hwnd);
        InvalidateRect(hwnd, null_mut(), 0);
    }
}

