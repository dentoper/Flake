use super::*;
use std::path::PathBuf;
use windows_sys::Win32::System::{Registry::*, WindowsProgramming::*};
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
fn path() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        .join("Flake")
        .join("settings.ini")
}
pub fn autostart(on: bool) -> bool {
    unsafe {
        let run = wide(RUN);
        let key = wide("Flake");
        if !on {
            return matches!(
                RegDeleteKeyValueW(HKEY_CURRENT_USER, run.as_ptr(), key.as_ptr()),
                0 | ERROR_FILE_NOT_FOUND
            );
        }
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let value = wide(&format!("\"{}\" --startup", exe.display()));
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            run.as_ptr(),
            key.as_ptr(),
            REG_SZ,
            value.as_ptr().cast(),
            (value.len() * 2) as u32,
        ) == 0
    }
}
pub fn load() -> Settings {
    unsafe {
        let mut s = read(&path());
        s.autostart = RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN).as_ptr(),
            wide("Flake").as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        ) == 0;
        s
    }
}
fn read(p: &std::path::Path) -> Settings {
    unsafe {
        let file = wide(&p.to_string_lossy());
        let section = wide("Flake");
        let int = |k: &str, d| {
            GetPrivateProfileIntW(section.as_ptr(), wide(k).as_ptr(), d, file.as_ptr())
        };
        let mut buf = [0u16; 32768];
        let n = GetPrivateProfileStringW(
            section.as_ptr(),
            wide("CustomPlowImage").as_ptr(),
            null(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            file.as_ptr(),
        );
        Settings {
            weather: int("Weather", 1).clamp(0, 2),
            wind: int("WindPct", 15).clamp(-100, 100) as f32 / 100.,
            window_drifts: int("WindowDrifts", 1) != 0,
            max_drift: int("MaxDriftHeight", 24).clamp(8, 60) as f32,
            garland: int("Garland", 2).clamp(0, 2),
            snowball_size: int("SnowballSizePct", 100).clamp(50, 200) as f32 / 100.,
            shape: int("SnowballShape", 0).clamp(0, 2),
            plow_enabled: int("PlowEnabled", 1) != 0,
            plow_type: int("PlowType", 0).clamp(0, 4),
            image: String::from_utf16_lossy(&buf[..n as usize]),
            remove_bg: int("CustomImageRemoveBg", 1) != 0,
            wallpaper: int("Wallpaper", 0).clamp(0, 2),
            first_run: int("FirstRun", 1) != 0,
            ..Settings::default()
        }
    }
}
pub fn save(s: &Settings) -> std::io::Result<()> {
    write(&path(), s)
}
fn write(p: &std::path::Path, s: &Settings) -> std::io::Result<()> {
    use std::fs;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING};
    let data=format!("[Flake]\r\nPaused=0\r\nWeather={}\r\nWindPct={}\r\nWindowDrifts={}\r\nGarland={}\r\nPlowEnabled={}\r\nPlowType={}\r\nCustomImageRemoveBg={}\r\nWallpaper={}\r\nCustomPlowImage={}\r\nMaxDriftHeight={}\r\nSnowballSizePct={}\r\nSnowballShape={}\r\nFirstRun={}\r\n",s.weather,(s.wind*100.).round(),s.window_drifts as u8,s.garland,s.plow_enabled as u8,s.plow_type,s.remove_bg as u8,s.wallpaper,s.image,s.max_drift.round(),(s.snowball_size*100.).round(),s.shape,s.first_run as u8);
    let tmp = p.with_extension("tmp");
    fs::create_dir_all(p.parent().unwrap())?;
    let bytes = if data.is_ascii() {
        data.into_bytes()
    } else {
        "\u{feff}"
            .encode_utf16()
            .chain(data.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect()
    };
    fs::write(&tmp, bytes)?;
    if unsafe {
        MoveFileExW(
            wide(&tmp.to_string_lossy()).as_ptr(),
            wide(&p.to_string_lossy()).as_ptr(),
            MOVEFILE_REPLACE_EXISTING,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}
#[test]
fn round_trip() {
    let p = std::env::temp_dir().join(format!("flake-test-{}.ini", std::process::id()));
    let mut s = Settings {
        wind: -0.29,
        image: "C:\\снег.png".into(),
        paused: true,
        mode: 2,
        ..Default::default()
    };
    write(&p, &s).unwrap();
    s.paused = false;
    s.mode = 0;
    assert_eq!(s, read(&p));
    std::fs::remove_file(p).unwrap();
}
