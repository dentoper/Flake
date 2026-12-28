#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Monitor {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub floor: i32,
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Window {
    pub id: usize,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub own: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub paused: bool,
    pub weather: i32,
    pub wind: f32,
    pub window_drifts: bool,
    pub max_drift: f32,
    pub garland: i32,
    pub mode: i32,
    pub snowball_size: f32,
    pub shape: i32,
    pub plow_enabled: bool,
    pub plow_type: i32,
    pub image: String,
    pub remove_bg: bool,
    pub wallpaper: i32,
    pub autostart: bool,
    pub first_run: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            paused: false,
            weather: 1,
            wind: 0.15,
            window_drifts: true,
            max_drift: 24.,
            garland: 2,
            mode: 0,
            snowball_size: 1.,
            shape: 0,
            plow_enabled: true,
            plow_type: 0,
            image: String::new(),
            remove_bg: true,
            wallpaper: 0,
            autostart: false,
            first_run: true,
        }
    }
}
