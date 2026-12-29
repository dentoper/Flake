// Keep this wire module identical to the one in the optional Flake build.
mod wire {
    use std::{
        mem::size_of,
        ptr::null_mut,
        sync::atomic::{AtomicI32, Ordering::SeqCst},
    };
    use windows_sys::Win32::{
        Foundation::*,
        Security::{Authorization::*, *},
        System::{Memory::*, SystemInformation::GetTickCount64, Threading::*},
    };
    pub const CATCH: i32 = 1;
    pub const MAN: i32 = 2;
    pub const LIGHTS: i32 = 4;
    pub const PLOW: i32 = 8;
    pub const ROLL: i32 = 16;
    pub const SPLASH: i32 = 32;
    const VERSION: i32 = 0x42460101;
    const BYTES: usize = 64;
    fn now() -> i32 {
        unsafe { (GetTickCount64() / 16) as i32 }
    }

    pub struct Link {
        view: MEMORY_MAPPED_VIEW_ADDRESS,
        handle: HANDLE,
        side: usize,
    }
    impl Drop for Link {
        fn drop(&mut self) {
            self.words(self.side)[1].store(0, SeqCst);
            unsafe {
                UnmapViewOfFile(self.view);
                CloseHandle(self.handle);
            }
        }
    }
    impl Link {
        pub fn open(side: usize) -> Option<Self> {
            if side > 1 {
                return None;
            }
            unsafe {
                let mut token = null_mut();
                if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                    return None;
                }
                let mut user = [0usize; 32];
                let mut length = 0;
                let ok = GetTokenInformation(
                    token,
                    TokenUser,
                    user.as_mut_ptr().cast(),
                    size_of::<[usize; 32]>() as _,
                    &mut length,
                );
                CloseHandle(token);
                if ok == 0 {
                    return None;
                }
                let sid = (*(user.as_ptr().cast::<TOKEN_USER>())).User.Sid;
                let mut copy = null_mut();
                if ConvertSidToStringSidW(sid, &mut copy) == 0 {
                    return None;
                }
                let mut len = 0;
                while *copy.add(len) != 0 {
                    len += 1
                }
                let id = String::from_utf16_lossy(std::slice::from_raw_parts(copy, len));
                LocalFree(copy.cast());
                let rules: Vec<u16> = format!("O:{id}D:P(A;;GA;;;{id})\0")
                    .encode_utf16()
                    .collect();
                let mut acl = null_mut();
                if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    rules.as_ptr(),
                    SDDL_REVISION_1,
                    &mut acl,
                    null_mut(),
                ) == 0
                {
                    return None;
                }
                let sa = SECURITY_ATTRIBUTES {
                    nLength: size_of::<SECURITY_ATTRIBUTES>() as _,
                    lpSecurityDescriptor: acl,
                    bInheritHandle: 0,
                };
                let app = if cfg!(test) {
                    format!("test.{}", std::process::id())
                } else {
                    "v1".into()
                };
                let name: Vec<u16> = format!("Local\\Buddy.Flake.{app}.{id}\0")
                    .encode_utf16()
                    .collect();
                let handle = CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    &sa,
                    PAGE_READWRITE,
                    0,
                    BYTES as u32,
                    name.as_ptr(),
                );
                LocalFree(acl);
                if handle.is_null() {
                    return None;
                }
                let mut owner = null_mut();
                let mut sd = null_mut();
                let owned = GetSecurityInfo(
                    handle,
                    SE_KERNEL_OBJECT,
                    OWNER_SECURITY_INFORMATION,
                    &mut owner,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    &mut sd,
                ) == ERROR_SUCCESS
                    && !owner.is_null()
                    && EqualSid(sid, owner) != 0;
                if !sd.is_null() {
                    LocalFree(sd);
                }
                if !owned {
                    CloseHandle(handle);
                    return None;
                }
                let view = MapViewOfFile(handle, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, BYTES);
                if view.Value.is_null() {
                    CloseHandle(handle);
                    return None;
                }
                Some(Self { view, handle, side })
            }
        }
        // One writer per direction. Discard a concurrent or interrupted frame without spinning.
        fn words(&self, index: usize) -> &[AtomicI32; 8] {
            assert!(index < 2);
            unsafe { &*self.view.Value.cast::<[AtomicI32; 8]>().add(index) }
        }
        pub fn send(&self, data: [i32; 5]) {
            let w = self.words(self.side);
            let odd = w[0].load(SeqCst).wrapping_add(1) | 1;
            w[0].store(odd, SeqCst);
            w[1].store(VERSION, SeqCst);
            w[2].store(now(), SeqCst);
            for (dst, n) in w[3..].iter().zip(data) {
                dst.store(n, SeqCst)
            }
            w[0].store(odd.wrapping_add(1), SeqCst);
        }
        pub fn read(&self) -> Option<(i32, [i32; 5])> {
            let w = self.words(1 - self.side);
            let seq = w[0].load(SeqCst);
            if seq & 1 != 0
                || w[1].load(SeqCst) != VERSION
                || now().wrapping_sub(w[2].load(SeqCst)) as u32 > 31
            {
                return None;
            }
            let data = std::array::from_fn(|i| w[3 + i].load(SeqCst));
            (w[0].load(SeqCst) == seq).then_some((seq, data))
        }
        #[cfg(test)]
        pub fn corrupt(&self, index: usize) {
            self.words(self.side)[index].store(-1, SeqCst)
        }
    }
}

use super::*;
use wire::*;
#[derive(Default)]
pub struct Bridge {
    link: Option<Link>,
    retry: f32,
    seq: i32,
    prev: Option<(f32, f32)>,
    track: Option<f32>,
    next_roll: f32,
    next_catch: f32,
}
impl Bridge {
    fn drop_ball(&mut self, e: &mut Engine) -> bool {
        if let Some(b) = e.buddy_roll.take() {
            e.balls.push(b);
            self.next_roll = e.time + 15.;
            return true;
        }
        false
    }
    pub fn tick(&mut self, e: &mut Engine, s: &Settings) -> bool {
        if self.link.is_none() && e.time >= self.retry {
            self.link = Link::open(1);
            self.retry = e.time + 3.;
        }
        let Some((seq, [x, y, size, _, _])) =
            self.link
                .as_ref()
                .and_then(Link::read)
                .filter(|(_, [x, y, size, _, _])| {
                    (-65536..=65536).contains(x)
                        && (-65536..=65536).contains(y)
                        && (80..=320).contains(size)
                })
        else {
            self.prev = None;
            self.track = None;
            self.seq = 0;
            return self.drop_ball(e);
        };
        if seq == self.seq {
            return false;
        }
        self.seq = seq;
        let reply = if s.paused {
            self.prev = None;
            self.drop_ball(e);
            [0; 5]
        } else {
            self.scene(e, s, x as f32, y as f32, size as f32)
        };
        if let Some(link) = &self.link {
            link.send(reply);
        }
        true
    }
    fn scene(&mut self, e: &mut Engine, s: &Settings, x: f32, y: f32, n: f32) -> [i32; 5] {
        let (px, py) = self.prev.replace((x, y)).unwrap_or((x, y));
        let Some(i) = e.monitors.iter().position(|m| {
            x >= m.left as f32
                && x < m.right as f32
                && y >= m.top as f32
                && y <= m.bottom as f32 + 1.
        }) else {
            self.drop_ball(e);
            return [0; 5];
        };
        let m = e.monitors[i];
        let mut flags = 0;
        let mut target = (x, y);
        if s.garland != 0 {
            if let Some(r) = e.drifts.iter().map(|d| d.rect).find(|r| {
                x >= r.left as f32 && x < r.right as f32 && (r.top as f32 - y).abs() < 2. * n
            }) {
                flags |= LIGHTS;
                target = (
                    (x + 0.55 * n * (e.time * 1.6).sin()).clamp(r.left as f32, r.right as f32),
                    r.top as f32 - 10.,
                );
            }
        }
        if e.time >= self.next_catch {
            if let Some(f) = e.flakes.iter_mut().find(|f| {
                f.monitor == i
                    && (f.x - x).abs() < n * 0.23
                    && (f.y - y + n * 0.62).abs() < n * 0.085
            }) {
                flags |= CATCH;
                target = (f.x, f.y);
                *f = Flake::new(i, m, &mut e.rand, false);
                self.next_catch = e.time + 0.5;
            }
        }
        if let Some(man) = e
            .snowmen
            .iter()
            .find(|man| !man.broken && (man.x - x).abs() < 1.25 * n && (man.y - y).abs() < 0.45 * n)
        {
            flags |= MAN;
            target = (man.x, man.top());
        }
        let p = e.plows[i];
        if p.active && (p.x - x).abs() <= n * 0.7 + 80. && y >= m.floor as f32 - 80. {
            flags |= PLOW;
            target = (p.x, m.floor as f32 - 25.);
        }
        let movement = (x - px).abs();
        let walking = (0.5..=32.).contains(&movement) && (y - py).abs() <= 2.;
        let mut depth = 0.;
        let bins = if (m.floor as f32 - y).abs() <= 2. {
            Some((&mut e.bottom[i], m.left))
        } else if s.window_drifts {
            e.drifts
                .iter_mut()
                .find(|d| {
                    x >= d.rect.left as f32
                        && x < d.rect.right as f32
                        && (d.rect.top as f32 - y).abs() <= 2.
                })
                .map(|d| (&mut d.heights, d.rect.left))
        } else {
            None
        };
        if let Some((bins, left)) = bins {
            let j = ((x - left as f32) as usize) / BIN;
            if let Some(height) = bins.get_mut(j) {
                depth = *height;
                if depth >= 1. && walking && self.track.is_none_or(|old| (old - x).abs() > n * 0.09)
                {
                    *height *= 0.36;
                    self.track = Some(x);
                }
                if depth >= 3. && y - py > 3. && y - py < 80. {
                    *height *= 0.55;
                    flags |= SPLASH;
                }
            }
        }
        let mut rolling = false;
        if walking
            && depth >= 1.
            && e.time >= self.next_roll
            && e.balls.len() < 48
            && flags & PLOW == 0
        {
            let at = x + (x - px).signum() * n * 0.28;
            let old = e.buddy_roll.as_ref().map_or(0., |b| b.radius);
            let r = e.collect(at, y - 1., old, s);
            if r > old && r > 0. {
                e.buddy_roll = Some(Ball {
                    x: at,
                    y: y - r,
                    radius: r,
                    shape: s.shape,
                    vy: 0.,
                });
                flags |= ROLL;
                rolling = r < n * 0.14;
            }
        }
        if !rolling {
            self.drop_ball(e);
        }
        [
            depth.round() as i32,
            flags,
            (target.0 - x) as i32,
            (target.1 - y) as i32,
            0,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spend_real_snow() {
        let mut e = Engine::new(vec![
            Monitor {
                left: -1920,
                right: 0,
                bottom: 1080,
                floor: 1032,
                ..Default::default()
            },
            Monitor {
                left: 0,
                right: 1920,
                bottom: 1080,
                floor: 1032,
                ..Default::default()
            },
        ]);
        let s = Settings::default();
        let mut bridge = Bridge::default();
        let peer = Link::open(0).expect("mock Buddy");
        assert!(!bridge.tick(&mut e, &s));
        peer.send([-150, 1032, 160, 0, 0]);
        assert!(bridge.tick(&mut e, &s));
        peer.send([-144, 1032, 160, 0, 0]);
        bridge.tick(&mut e, &s);
        assert!(e.buddy_roll.is_none());
        e.bottom[0].fill(20.);
        let before = e.bottom[0].iter().sum::<f32>();
        peer.send([-140, 1032, 160, 0, 0]);
        bridge.tick(&mut e, &s);
        assert_eq!(peer.read().unwrap().1[0], 20);
        assert!(e.buddy_roll.is_some());
        assert!(e.bottom[0].iter().sum::<f32>() < before);
        peer.send([50, 1032, 160, 0, 0]);
        bridge.tick(&mut e, &s);
        assert_eq!(e.balls.len(), 1);
        assert_eq!(peer.read().unwrap().1[0], 0);
        e.plows[1].active = true;
        e.plows[1].x = 110.;
        peer.send([50, 1032, 160, 0, 0]);
        bridge.tick(&mut e, &s);
        assert_ne!(peer.read().unwrap().1[1] & PLOW, 0);
        peer.send([50, 1032, 160, 0, 0]);
        peer.corrupt(1);
        assert!(!bridge.tick(&mut e, &s));
        e.clear();
        assert!(e.balls.is_empty() && e.buddy_roll.is_none());
    }
}
