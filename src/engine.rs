#[path = "bridge.rs"]
pub mod bridge;
use crate::model::*;
use std::f32::consts::TAU;

pub const BIN: usize = 4;
const BRUSH: f32 = 52.;

/// One generator per scene, no locking in the frame loop.
struct Random(u32);
impl Random {
    fn range(&mut self, a: f32, b: f32) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        a + (b - a) * ((self.0 >> 8) as f32 / 16777216.)
    }
}

pub struct Flake {
    pub monitor: usize,
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub alpha: f32,
    pub angle: f32,
    vx: f32,
    vy: f32,
    depth: f32,
    fall: f32,
    spin: f32,
    phase: f32,
}
impl Flake {
    fn new(monitor: usize, m: Monitor, rand: &mut Random, scatter: bool) -> Self {
        let depth = rand.range(0.45, 1.);
        Self {
            monitor,
            x: rand.range(m.left as f32, m.right as f32),
            y: if scatter {
                rand.range(m.top as f32, m.floor as f32)
            } else {
                m.top as f32 - rand.range(2., 36.)
            },
            radius: depth * rand.range(1.5, 4.6),
            alpha: 0.45 + depth * 0.5,
            angle: rand.range(0., TAU),
            phase: rand.range(0., TAU),
            spin: rand.range(-2.2, 2.2),
            depth,
            fall: rand.range(0.8, 1.4) * (0.65 + 0.45 * depth),
            vx: 0.,
            vy: 0.,
        }
    }
}
pub struct Drift {
    pub rect: Window,
    pub heights: Vec<f32>,
}
pub struct Particle {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub life: f32,
    vx: f32,
    vy: f32,
}
pub struct Smoke {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub alpha: f32,
    vx: f32,
    vy: f32,
}
#[derive(Default, Clone, Copy)]
pub struct Plow {
    pub active: bool,
    pub x: f32,
    pub dir: f32,
    pub phase: f32,
    cooldown: f32,
}
impl Plow {
    fn start(&mut self, m: Monitor, dir: f32) {
        self.dir = dir;
        self.active = true;
        self.x = if dir > 0. {
            m.left as f32 - 110.
        } else {
            m.right as f32 + 110.
        };
    }
}
pub struct Ball {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub shape: i32,
    vy: f32,
}
pub struct Snowman {
    pub x: f32,
    pub y: f32,
    pub r1: f32,
    pub r2: f32,
    pub r3: f32,
    pub layers: i32,
    pub scarf: i32,
    pub shape: i32,
    pub broken: bool,
    pub fade: f32,
    vy: f32,
    held: bool,
}
impl Snowman {
    fn top(&self) -> f32 {
        self.y - 2. * self.r1 - 1.6 * self.r2 - if self.layers == 3 { 1.6 * self.r3 } else { 0. }
    }
    fn hit(&self, x: f32, y: f32) -> bool {
        !self.broken
            && (x - self.x).abs() <= self.r1 + 10.
            && y <= self.y + 8.
            && y >= self.top() - 12.
    }
}
pub struct Engine {
    pub monitors: Vec<Monitor>,
    pub flakes: Vec<Flake>,
    pub drifts: Vec<Drift>,
    pub bottom: Vec<Vec<f32>>,
    pub plows: Vec<Plow>,
    pub particles: Vec<Particle>,
    pub balls: Vec<Ball>,
    pub rolling: Option<Ball>,
    pub buddy_roll: Option<Ball>,
    pub snowmen: Vec<Snowman>,
    pub smoke: Vec<Smoke>,
    pub time: f32,
    pub cursor: (f32, f32),
    rand: Random,
    smoke_timer: f32,
    cleared: bool,
}

// Match the interpolated top edge used by the renderer, including one-pixel drifts.
fn scoop(bins: &mut [f32], offset: usize, depth: f32, capacity: f32) -> f32 {
    let i = offset / BIN;
    let Some(&height) = bins.get(i) else {
        return 0.;
    };
    let fraction = (offset % BIN) as f32 / BIN as f32;
    let next = bins.get(i + 1).copied().unwrap_or(height);
    if depth <= 0. || depth > (height + (next - height) * fraction).ceil() || height.max(next) < 0.2
    {
        return 0.;
    }
    let mut taken = 0.;
    for h in bins[i..]
        .iter_mut()
        .take(if fraction == 0. { 1 } else { 2 })
    {
        let amount = h.min(capacity - taken);
        *h -= amount;
        taken += amount;
    }
    taken
}

fn deposit(heights: &mut [f32], x: f32, amount: f32, max: f32) {
    let center = x as usize / BIN;
    for (i, w) in [0.3, 0.65, 1., 0.65, 0.3].into_iter().enumerate() {
        if let Some(h) = heights.get_mut((center + i).wrapping_sub(2)) {
            *h = (*h + amount * w).min(max)
        }
    }
}

fn sweep(
    heights: &mut [f32],
    origin: (i32, i32),
    x: f32,
    velocity: f32,
    plow: bool,
    particles: &mut Vec<Particle>,
    rand: &mut Random,
) {
    let radius = if plow { 24. } else { BRUSH };
    let center = x - origin.0 as f32;
    let start = (center - radius) as usize / BIN;
    let end = ((center + radius) as usize / BIN + 1).min(heights.len());
    if start >= end {
        return;
    }
    for (i, h) in heights[start..end].iter_mut().enumerate() {
        let dx = ((start + i) * BIN) as f32 + 2.;
        let removed = if plow {
            *h
        } else {
            *h * (1. - 0.55 * ((dx - center).abs() / radius).min(1.))
        };
        if removed > 1. && particles.len() < 400 {
            particles.push(Particle {
                x: origin.0 as f32 + dx,
                y: origin.1 as f32 - *h,
                radius: rand.range(1.8, 4.),
                vx: velocity + rand.range(-65., 65.),
                vy: rand.range(-130., -40.),
                life: rand.range(0.45, 0.9),
            });
        }
        *h -= removed;
    }
}

// Look for support before integration, so slow frames cannot tunnel through a ledge.
fn floor(monitors: &[Monitor], drifts: &[Drift], x: f32, y: f32) -> f32 {
    let mut floor = f32::INFINITY;
    let mut last = f32::NEG_INFINITY;
    for m in monitors {
        if x >= m.left as f32 && x < m.right as f32 {
            last = last.max(m.floor as f32);
            if y <= m.bottom as f32 {
                floor = floor.min(m.floor as f32)
            }
        }
    }
    if !floor.is_finite() {
        floor = if last.is_finite() {
            last
        } else {
            monitors.first().map_or(y, |m| m.floor as f32)
        }
    }
    for d in drifts {
        let r = d.rect;
        if x >= r.left as f32 && x < r.right as f32 && y < r.bottom as f32 {
            if y <= r.top as f32 + 0.5 {
                floor = floor.min(r.top as f32)
            } else {
                break;
            }
        }
    }
    floor
}

impl Engine {
    pub fn new(monitors: Vec<Monitor>) -> Self {
        let bottom = monitors
            .iter()
            .map(|m| vec![0.; ((m.right - m.left).max(1) as usize).div_ceil(BIN)])
            .collect();
        Self {
            plows: vec![Plow::default(); monitors.len()],
            monitors,
            bottom,
            flakes: vec![],
            drifts: vec![],
            particles: vec![],
            balls: vec![],
            rolling: None,
            buddy_roll: None,
            snowmen: vec![],
            smoke: vec![],
            time: 0.,
            cursor: (-1e6, -1e6),
            rand: Random(0x5EED123),
            smoke_timer: 0.,
            cleared: false,
        }
    }
    pub fn windows(&mut self, windows: Vec<Window>) {
        if self
            .drifts
            .iter()
            .map(|d| d.rect)
            .eq(windows.iter().copied())
        {
            return;
        }
        for (i, rect) in windows.iter().copied().enumerate() {
            if let Some(offset) = self.drifts[i..].iter().position(|d| d.rect.id == rect.id) {
                self.drifts.swap(i, i + offset);
            } else {
                self.drifts.insert(
                    i,
                    Drift {
                        rect,
                        heights: vec![],
                    },
                );
            }
            let d = &mut self.drifts[i];
            d.rect = rect;
            let width = rect.right.saturating_sub(rect.left).clamp(1, 131072) as usize;
            d.heights.resize(width.div_ceil(BIN), 0.);
        }
        self.drifts.truncate(windows.len());
    }
    fn snowfall(&mut self, dt: f32, s: &Settings) {
        let (density, speed) = match s.weather {
            0 => (95, 38.),
            2 => (440, 95.),
            _ => (210, 52.),
        };
        let count = self.monitors.len() * density;
        self.flakes.truncate(count);
        while self.flakes.len() < count {
            let i = self.flakes.len() % self.monitors.len();
            let m = self.monitors[i];
            let mut f = Flake::new(
                i,
                m,
                &mut self.rand,
                !self.cleared && self.flakes.len() < count / 2,
            );
            if self.cleared {
                f.y = m.top as f32 - self.rand.range(24., 24. + (m.floor - m.top) as f32);
            }
            self.flakes.push(f);
        }
        self.cleared = false;
        let drag = (1. - 3. * dt).max(0.);
        for f in &mut self.flakes {
            let m = self.monitors[f.monitor];
            let old = f.y;
            f.x +=
                dt * ((s.wind * 145. + 18. * (self.time * 2.1 + f.phase).sin()) * f.depth + f.vx);
            f.y += dt * (speed * f.fall + f.vy);
            f.vx *= drag;
            f.vy *= drag;
            f.angle += dt * f.spin;
            if f.x < m.left as f32 || f.x >= m.right as f32 {
                f.x = m.left as f32
                    + (f.x - m.left as f32).rem_euclid((m.right - m.left).max(1) as f32);
            }
            if f.y >= m.floor as f32 - 2. {
                deposit(
                    &mut self.bottom[f.monitor],
                    f.x - m.left as f32,
                    0.55 * f.depth,
                    s.max_drift * 1.25,
                );
            } else {
                if !s.window_drifts {
                    continue;
                }
                let mut hit = false;
                for d in &mut self.drifts {
                    let r = d.rect;
                    if f.x < r.left as f32
                        || f.x >= r.right as f32
                        || old >= r.bottom as f32
                        || f.y < r.top as f32
                    {
                        continue;
                    }
                    // A maximized window hides lower ledges but cannot catch incoming flakes.
                    if r.top > m.top + 8 && old < r.top as f32 {
                        deposit(
                            &mut d.heights,
                            f.x - r.left as f32,
                            0.35 * f.depth,
                            s.max_drift,
                        );
                        hit = true;
                    }
                    break;
                }
                if !hit {
                    continue;
                }
            }
            *f = Flake::new(f.monitor, m, &mut self.rand, false);
        }
    }
    pub fn active(&self, s: &Settings) -> bool {
        !s.paused
            || s.mode == 1
            || s.wallpaper != 0
            || (s.garland != 0 && !self.drifts.is_empty())
            || !self.particles.is_empty()
            || self.plows.iter().any(|p| p.active)
            || self.rolling.is_some()
            || self
                .snowmen
                .iter()
                .any(|m| m.held || m.broken || m.vy != 0.)
            || self.balls.iter().any(|b| b.vy != 0.)
    }
    pub fn update(&mut self, dt: f32, s: &Settings) {
        let dt = dt.clamp(0., 0.1);
        self.time += dt;
        if !s.paused {
            self.snowfall(dt, s)
        }
        if s.mode != 2 {
            self.rolling = None;
            for man in &mut self.snowmen {
                man.held = false
            }
        }
        self.particles.retain_mut(|p| {
            p.life -= dt;
            p.x += p.vx * dt;
            p.vy += 320. * dt;
            p.y += p.vy * dt;
            p.life > 0.
        });
        for b in &mut self.balls {
            let support = floor(&self.monitors, &self.drifts, b.x, b.y + b.radius) - b.radius;
            b.vy += 640. * dt;
            b.y += b.vy * dt;
            if b.y >= support {
                b.y = support;
                b.vy = 0.
            }
        }
        for man in &mut self.snowmen {
            if man.held {
                continue;
            }
            if man.broken {
                man.fade -= dt / 3.;
                continue;
            }
            let support = floor(&self.monitors, &self.drifts, man.x, man.y);
            man.vy += 760. * dt;
            man.y += man.vy * dt;
            if man.y >= support {
                man.y = support;
                if man.vy > 480. {
                    man.broken = true;
                    for _ in 0..24 {
                        if self.particles.len() >= 400 {
                            break;
                        }
                        self.particles.push(Particle {
                            x: man.x + self.rand.range(-24., 24.),
                            y: man.y - self.rand.range(4., 40.),
                            vx: self.rand.range(-160., 160.),
                            vy: self.rand.range(-220., -50.),
                            radius: self.rand.range(2.5, 5.5),
                            life: self.rand.range(0.5, 1.),
                        })
                    }
                }
                man.vy = 0.;
            }
        }
        self.snowmen.retain(|m| m.fade > 0.);
        for (i, p) in self.plows.iter_mut().enumerate() {
            let m = self.monitors[i];
            let bins = &mut self.bottom[i];
            p.cooldown -= dt;
            if !p.active
                && s.plow_enabled
                && p.cooldown <= 0.
                && bins.iter().any(|&v| v >= (s.max_drift * 0.65).min(14.))
            {
                p.start(
                    m,
                    if self.rand.range(0., 1.) < 0.5 {
                        -1.
                    } else {
                        1.
                    },
                );
            }
            if p.active {
                p.x += dt * 165. * p.dir;
                p.phase += dt * 9.;
                sweep(
                    bins,
                    (m.left, m.floor),
                    p.x + p.dir * 42.,
                    p.dir * 100.,
                    true,
                    &mut self.particles,
                    &mut self.rand,
                );
                if p.x > m.right as f32 + 130. || p.x < m.left as f32 - 130. {
                    p.active = false;
                    p.cooldown = 4.
                }
            }
        }
        if s.wallpaper == 0 {
            self.smoke.clear();
            return;
        }
        self.smoke_timer += dt;
        if self.smoke_timer >= 0.22 {
            self.smoke_timer -= 0.22;
            self.smoke.push(Smoke {
                x: 0.,
                y: 0.,
                vx: s.wind * 28. + self.rand.range(-6., 8.),
                vy: self.rand.range(-34., -22.),
                radius: self.rand.range(6., 11.),
                alpha: 0.55,
            });
        }
        self.smoke.retain_mut(|p| {
            p.x += (p.vx + s.wind * 18.) * dt;
            p.y += p.vy * dt;
            p.radius += dt * 7.5;
            p.alpha -= dt * 0.14;
            p.alpha > 0.
        });
    }
    fn collect(&mut self, x: f32, y: f32, radius: f32, s: &Settings) -> f32 {
        // The ball's cross-section grows in proportion to snow removed, not distance travelled.
        let scale = 4. * s.snowball_size;
        let capacity = ((36. * s.snowball_size).powi(2) - radius * radius) / (scale * scale);
        if capacity <= 0. {
            return radius;
        }
        let Some(i) = self.monitors.iter().position(|m| {
            x >= m.left as f32 && x < m.right as f32 && y >= m.top as f32 && y < m.floor as f32
        }) else {
            return radius;
        };
        let m = self.monitors[i];
        let mut amount = scoop(
            &mut self.bottom[i],
            (x - m.left as f32) as usize,
            m.floor as f32 - y,
            capacity,
        );
        if amount == 0. && s.window_drifts {
            for d in &mut self.drifts {
                let r = d.rect;
                if x < r.left as f32 || x >= r.right as f32 || y >= r.bottom as f32 {
                    continue;
                }
                if y >= r.top as f32 {
                    break;
                }
                amount = scoop(
                    &mut d.heights,
                    (x - r.left as f32) as usize,
                    r.top as f32 - y,
                    capacity,
                );
                if amount > 0. {
                    break;
                }
            }
        }
        (radius * radius + amount * scale * scale).sqrt()
    }
    pub fn mouse_move(&mut self, x: f32, y: f32, s: &Settings) {
        let (px, py) = self.cursor;
        self.cursor = (x, y);
        let dx = x - px;
        let dy = y - py;
        if s.mode == 2 {
            if let Some(mut b) = self.rolling.take() {
                b.x = x;
                b.y = y;
                if dx != 0. || dy != 0. {
                    b.radius = self.collect(x, y, b.radius, s);
                }
                self.rolling = Some(b);
            } else if let Some(m) = self.snowmen.iter_mut().find(|m| m.held) {
                m.x += dx;
                m.y += dy;
            }
        }
        if s.mode != 1 || px == -1e6 || dx * dx + dy * dy < 2.25 {
            return;
        }
        let vx = dx.clamp(-60., 60.) * 6.;
        let vy = dy.clamp(-60., 60.) * 6.;
        for f in &mut self.flakes {
            let rx = f.x - x;
            let ry = f.y - y;
            let d2 = rx * rx + ry * ry;
            if d2 < BRUSH * BRUSH {
                let push = 260. * (1. / d2.max(1.).sqrt() - 1. / BRUSH);
                f.vx = vx + rx * push;
                f.vy = vy + ry * push;
            }
        }
        for d in &mut self.drifts {
            if (d.rect.top as f32 - y).abs() <= BRUSH {
                sweep(
                    &mut d.heights,
                    (d.rect.left, d.rect.top),
                    x,
                    vx,
                    false,
                    &mut self.particles,
                    &mut self.rand,
                );
            }
        }
        for (m, b) in self.monitors.iter().zip(&mut self.bottom) {
            if (m.floor as f32 - y).abs() <= BRUSH + 20. {
                sweep(
                    b,
                    (m.left, m.floor),
                    x,
                    vx,
                    false,
                    &mut self.particles,
                    &mut self.rand,
                );
            }
        }
    }
    pub fn mouse_down(&mut self, x: f32, y: f32, left: bool, s: &Settings) {
        if s.mode != 2 {
            return;
        }
        self.cursor = (x, y);
        let hit = self.snowmen.iter().rposition(|m| m.hit(x, y));
        if left {
            if let Some(i) = hit {
                self.snowmen[i].held = true;
                self.snowmen[i].vy = 0.;
            } else {
                let radius = self.collect(x, y, 0., s);
                self.rolling = (radius > 0.).then_some(Ball {
                    x,
                    y,
                    radius,
                    shape: s.shape,
                    vy: 0.,
                });
            }
        } else if let Some(i) = hit {
            let m = &mut self.snowmen[i];
            self.balls.push(Ball {
                x: x + 28.,
                y: y - 12.,
                radius: if m.layers == 3 { m.r3 } else { m.r2 },
                vy: -120.,
                shape: m.shape,
            });
            if m.layers == 3 {
                m.layers = 2
            } else {
                self.balls.push(Ball {
                    x: m.x,
                    y: m.y - m.r1,
                    radius: m.r1,
                    vy: 0.,
                    shape: m.shape,
                });
                self.snowmen.remove(i);
            }
        } else if let Some(i) = self
            .balls
            .iter()
            .rposition(|b| (x - b.x).hypot(y - b.y) < b.radius + 14.)
        {
            self.balls.remove(i);
        }
    }
    pub fn mouse_up(&mut self, x: f32, y: f32, left: bool, s: &Settings) {
        if !left || s.mode != 2 {
            return;
        }
        self.mouse_move(x, y, s);
        for m in &mut self.snowmen {
            m.held = false
        }
        let Some(b) = self.rolling.take() else { return };
        for m in &mut self.snowmen {
            if m.layers == 2
                && !m.broken
                && (m.x - x).abs() <= m.r1 + b.radius + 16.
                && (m.top() - y).abs() <= m.r2 + b.radius + 28.
            {
                m.layers = 3;
                m.r3 = b.radius.min(m.r2 * 0.85);
                return;
            }
        }
        if let Some(i) = self.balls.iter().rposition(|a| {
            let reach = a.radius + b.radius + 18.;
            (a.x - x).abs() <= reach && (a.y - y).abs() <= reach * 1.5
        }) {
            let a = self.balls.remove(i);
            let r1 = b.radius.max(a.radius);
            let r2 = b.radius.min(a.radius).clamp(r1 * 0.55, r1 * 0.82);
            self.snowmen.push(Snowman {
                x: a.x,
                y: a.y + a.radius,
                r1,
                r2,
                r3: r2 * 0.72,
                layers: 2,
                shape: b.shape,
                scarf: self.rand.range(0., 3.) as i32,
                held: false,
                broken: false,
                vy: a.vy,
                fade: 1.,
            });
        } else {
            self.balls.push(b)
        }
    }
    pub fn clear(&mut self) {
        for d in &mut self.drifts {
            d.heights.fill(0.)
        }
        for b in &mut self.bottom {
            b.fill(0.)
        }
        self.balls.clear();
        self.buddy_roll = None;
        self.rolling = None;
        self.snowmen.clear();
        self.particles.clear();
        self.flakes.clear();
        self.cleared = true;
    }
    pub fn plow(&mut self) {
        for (p, &m) in self.plows.iter_mut().zip(&self.monitors) {
            if !p.active {
                p.start(m, 1.)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scene() -> Engine {
        Engine::new(vec![
            Monitor {
                left: -1280,
                right: 0,
                top: -180,
                bottom: 540,
                floor: 500,
            },
            Monitor {
                left: 0,
                right: 1280,
                top: 0,
                bottom: 720,
                floor: 680,
            },
        ])
    }
    #[test]
    fn maximized_windows_do_not_stop_the_snow() {
        let mut e = scene();
        let mut s = Settings {
            weather: 0,
            ..Settings::default()
        };
        e.windows(vec![Window {
            id: 1,
            left: -8,
            right: 1288,
            top: -8,
            bottom: 728,
            own: false,
        }]);
        for _ in 0..1200 {
            e.update(0.03, &s)
        }
        assert_eq!(e.flakes.len(), 190);
        assert!(
            e.flakes
                .iter()
                .filter(|f| f.monitor == 1 && f.y > 10.)
                .count()
                > 70
        );
        let y = e.flakes[0].y;
        s.paused = true;
        e.update(0.05, &s);
        assert_eq!(y, e.flakes[0].y);
        s.paused = false;
        s.weather = 2;
        e.windows(vec![Window {
            id: 2,
            left: 0,
            right: 1280,
            top: 300,
            bottom: 620,
            own: true,
        }]);
        for _ in 0..250 {
            e.update(0.03, &s)
        }
        assert_eq!(e.flakes.len(), 880);
        assert!(e.drifts[0].heights.iter().any(|&v| v > 0.));
    }
    #[test]
    fn rolling_needs_snow_and_spends_it() {
        let mut e = scene();
        let s = Settings {
            mode: 2,
            ..Default::default()
        };
        e.mouse_down(12., 50., true, &s);
        e.mouse_up(16., 679., true, &s);
        assert!(e.balls.is_empty());
        e.bottom[1][4] = 1.;
        e.bottom[1][5] = 2.;
        e.mouse_down(16., 679., true, &s);
        let initial = e.rolling.as_ref().unwrap().radius;
        assert_eq!(e.bottom[1][4], 0.);
        e.mouse_move(850., 260., &s);
        assert_eq!(initial, e.rolling.as_ref().unwrap().radius);
        e.mouse_move(20., 679., &s);
        assert!(initial < e.rolling.as_ref().unwrap().radius);
        assert_eq!(e.bottom[1][5], 0.);
        e.mouse_up(850., 260., true, &s);
        e.mouse_down(16., 679., true, &s);
        assert!(e.rolling.is_none());
    }
    #[test]
    fn cannot_scoop_behind_windows_or_when_disabled() {
        let mut e = scene();
        let mut s = Settings {
            mode: 2,
            ..Default::default()
        };
        e.windows(vec![
            Window {
                id: 1,
                left: -200,
                top: 40,
                right: 0,
                bottom: 400,
                own: false,
            },
            Window {
                id: 2,
                left: -400,
                top: 200,
                right: 0,
                bottom: 400,
                own: false,
            },
        ]);
        e.drifts[1].heights.fill(2.);
        e.mouse_down(-100., 199., true, &s);
        assert!(e.rolling.is_none());
        s.window_drifts = false;
        e.mouse_down(-300., 199., true, &s);
        assert!(e.rolling.is_none());
        s.window_drifts = true;
        e.mouse_down(-300., 199., true, &s);
        assert!(e.rolling.is_some());
        assert_eq!(e.drifts[1].heights[25], 0.);
    }
    #[test]
    fn shovel_removes_falling_snow_then_restarts_above_screen() {
        let mut e = scene();
        let mut s = Settings {
            mode: 2,
            ..Default::default()
        };
        e.update(0.03, &s);
        e.bottom[1].fill(5.);
        e.mouse_down(16., 679., true, &s);
        e.clear();
        s.paused = true;
        e.update(0.03, &s);
        assert!(e.flakes.is_empty() && e.particles.is_empty() && e.rolling.is_none());
        assert!(e.bottom[1].iter().all(|&h| h == 0.));
        s.paused = false;
        e.update(0.1, &s);
        assert!(e
            .flakes
            .iter()
            .all(|f| f.y + f.radius < e.monitors[f.monitor].top as f32));
        for _ in 0..30 {
            e.update(0.1, &s)
        }
        assert!(e
            .flakes
            .iter()
            .any(|f| f.y > e.monitors[f.monitor].top as f32));
    }
    #[test]
    fn stack_drop_and_cleanup() {
        let mut e = scene();
        let s = Settings {
            mode: 2,
            ..Settings::default()
        };
        e.bottom[1].fill(10.);
        for (x, y) in [(200., 667.), (240., 650.), (280., 610.)] {
            e.mouse_down(x, 679., true, &s);
            e.mouse_up(100., y, true, &s);
            e.update(0.03, &s);
        }
        assert_eq!(e.snowmen[0].layers, 3);
        e.mouse_down(100., 650., true, &s);
        e.mouse_up(100., 50., true, &s);
        for _ in 0..45 {
            e.update(0.03, &s)
        }
        assert!(e.snowmen[0].broken);
        for _ in 0..110 {
            e.update(0.03, &s)
        }
        assert!(e.snowmen.is_empty());
    }
    #[test]
    fn manual_plow_works_when_auto_off() {
        let mut e = scene();
        let s = Settings {
            paused: true,
            plow_enabled: false,
            ..Settings::default()
        };
        e.bottom[1].fill(15.);
        e.plow();
        for _ in 0..250 {
            e.update(0.05, &s)
        }
        assert!(e.bottom[1].iter().all(|&h| h == 0.));
        assert!(!e.plows[1].active);
    }
}
