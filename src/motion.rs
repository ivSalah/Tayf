//! Shared motion physics & easing engine for WallFlow.
//!
//! Every interactive motion in the app (Open, Scroll momentum & settle, Hover lift, Peek,
//! Color/Style morph, Monitor Throw, Surprise Me spin, Dismiss) runs through one unified
//! analytical critically damped spring (`Spring1D`) with mathematically guaranteed zero
//! overshoot (`zeta = 1.0`), full frame-rate independence across 60–240+ Hz, and seamless
//! mid-flight interruptibility from live `(pos, vel)`.

/// Analytical frame-rate-independent critically damped spring (`zeta = 1.0`, zero overshoot).
#[derive(Debug, Clone, Copy)]
pub struct Spring1D {
    pub pos: f32,
    pub vel: f32,
    pub target: f32,
    pub omega: f32,
}

impl Spring1D {
    pub const fn new(initial: f32, omega: f32) -> Self {
        Self {
            pos: initial,
            vel: 0.0,
            target: initial,
            omega,
        }
    }

    /// Retargets mid-flight while preserving exact live `(pos, vel)` for seamless interruptibility.
    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    /// Immediately snaps to `value` with zero velocity (used for `reduce_motion` or hard resets).
    pub fn snap(&mut self, value: f32) {
        self.pos = value;
        self.target = value;
        self.vel = 0.0;
    }

    /// Advances the spring analytically by `dt` seconds with guaranteed zero overshoot.
    pub fn step(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.1);
        if dt <= 0.0 {
            return;
        }
        let x = self.pos - self.target;
        let omega = self.omega.max(0.1);

        // Enforce the critical non-overshoot separatrix so x(t) never crosses 0 for any initial vel.
        let mut v = self.vel;
        if (x < 0.0 && v > -omega * x) || (x > 0.0 && v < -omega * x) {
            v = -omega * x;
        }
        let e = (-omega * dt).exp();
        let v_plus_wx = v + omega * x;
        let new_x = (x + v_plus_wx * dt) * e;
        let new_v = (v - omega * v_plus_wx * dt) * e;
        if new_x.abs() < 0.0003 && new_v.abs() < 0.001 {
            self.pos = self.target;
            self.vel = 0.0;
        } else {
            self.pos = self.target + new_x;
            self.vel = new_v;
        }
    }

    pub fn is_settled(&self) -> bool {
        (self.pos - self.target).abs() < 0.0004 && self.vel.abs() < 0.002
    }
}

/// Critically damped 3-channel RGB color spring for smooth continuous accent blending.
#[derive(Debug, Clone, Copy)]
pub struct SpringColor {
    pub r: Spring1D,
    pub g: Spring1D,
    pub b: Spring1D,
}

impl SpringColor {
    pub const fn new(rgb: [f32; 4], omega: f32) -> Self {
        Self {
            r: Spring1D::new(rgb[0], omega),
            g: Spring1D::new(rgb[1], omega),
            b: Spring1D::new(rgb[2], omega),
        }
    }

    pub fn set_target(&mut self, rgb: [f32; 4]) {
        self.r.set_target(rgb[0]);
        self.g.set_target(rgb[1]);
        self.b.set_target(rgb[2]);
    }

    pub fn step(&mut self, dt: f32) {
        self.r.step(dt);
        self.g.step(dt);
        self.b.step(dt);
    }

    pub fn rgba(&self) -> [f32; 4] {
        [self.r.pos, self.g.pos, self.b.pos, 1.0]
    }

    pub fn is_settled(&self) -> bool {
        self.r.is_settled() && self.g.is_settled() && self.b.is_settled()
    }
}

/// Cubic ease-out curve for crisp non-overshooting fades.
pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

/// Exact parametric cubic-bezier evaluator solved with Newton-Raphson (`< 1e-6` precision).
pub fn cubic_bezier_eval(p1x: f32, p1y: f32, p2x: f32, p2y: f32, t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let ax = 3.0 * p1x - 3.0 * p2x + 1.0;
    let bx = 3.0 * p2x - 6.0 * p1x;
    let cx = 3.0 * p1x;

    let ay = 3.0 * p1y - 3.0 * p2y + 1.0;
    let by = 3.0 * p2y - 6.0 * p1y;
    let cy = 3.0 * p1y;

    let mut u = x;
    for _ in 0..8 {
        let cur_x = ((ax * u + bx) * u + cx) * u - x;
        let dx = (3.0 * ax * u + 2.0 * bx) * u + cx;
        if cur_x.abs() < 1e-6 {
            break;
        }
        if dx.abs() < 1e-6 {
            break;
        }
        u = (u - cur_x / dx).clamp(0.0, 1.0);
    }
    (((ay * u + by) * u + cy) * u).clamp(0.0, 1.0)
}

/// Exact "Expand" transition curve from the storyboard: `cubic-bezier(0.65, 0, 0.35, 1)`.
pub fn expand_bezier(t: f32) -> f32 {
    cubic_bezier_eval(0.65, 0.0, 0.35, 1.0, t)
}

/// Projects natural exponential momentum coasting target (`x_proj = x0 + v0 / lambda`)
/// so drag flicks glide cleanly onto a snapped card index with zero abrupt stop.
pub fn project_momentum_target(pos: f32, vel: f32, decay_lambda: f32) -> f32 {
    pos + vel / decay_lambda.max(0.5)
}

/// Shared physics presets matching `DESIGN_NOTES.md`.
pub const OMEGA_SCROLL: f32 = 16.5;
pub const OMEGA_OPEN: f32 = 18.0;
pub const OMEGA_CLOSE: f32 = 24.0;
pub const OMEGA_HOVER: f32 = 22.0;
pub const OMEGA_PEEK: f32 = 20.0;
pub const OMEGA_MORPH: f32 = 17.5;
pub const OMEGA_ACCENT: f32 = 10.0;
/// Surprise-me spin decay rate: x(t) = x0 * e^(-5 t) -> within half a card of a 20-card spin in ~0.7 s.
pub const SURPRISE_OMEGA: f32 = 5.0;
pub const MOMENTUM_DECAY_LAMBDA: f32 = 5.2;
pub const EXPAND_DURATION_SECS: f32 = 0.500;
pub const SOFT_RETURN_DURATION_SECS: f32 = 0.160;
pub const REDUCE_MOTION_DURATION_SECS: f32 = 0.090;

/// Self-test verifying shared spring frame-rate independence (60–240 Hz), zero overshoot,
/// mid-flight interruptibility, momentum projection, and `cubic-bezier(0.65, 0, 0.35, 1)` accuracy.
pub fn self_test_motion() -> Result<(), String> {
    let sim = |hz: u32, init_vel: f32, target: f32| -> Result<f32, String> {
        let mut sp = Spring1D::new(0.0, OMEGA_SCROLL);
        sp.vel = init_vel;
        sp.set_target(target);
        let dt = 1.0 / hz as f32;
        let step_250 = ((0.25 * hz as f32).round() as u32).max(1);
        let mut max_p = 0.0f32;
        let mut p250 = 0.0f32;
        for step in 1..=(hz * 2) {
            sp.step(dt);
            if sp.pos > max_p {
                max_p = sp.pos;
            }
            if step == step_250 {
                p250 = sp.pos;
            }
        }
        if max_p > target + 0.0001 {
            return Err(format!("Spring overshot target {target} at {hz}Hz (max={max_p:.6})"));
        }
        if !sp.is_settled() {
            return Err(format!("Spring did not settle at {hz}Hz (pos={:.6})", sp.pos));
        }
        Ok(p250)
    };

    let p60 = sim(60, 0.0, 1.0)?;
    let p120 = sim(120, 0.0, 1.0)?;
    let p144 = sim(144, 0.0, 1.0)?;
    let p240 = sim(240, 0.0, 1.0)?;
    if (p60 - p120).abs() > 0.0001
        || (p120 - p144).abs() > 0.0001
        || (p144 - p240).abs() > 0.0001
    {
        return Err(format!(
            "Spring frame-rate drift: 60={p60:.5}, 120={p120:.5}, 144={p144:.5}, 240={p240:.5}"
        ));
    }
    for hz in [60u32, 120, 144, 165, 240] {
        let _ = sim(hz, 80.0, 1.0)?;
        let _ = sim(hz, 45.0, 5.0)?;
    }

    // Verify mid-flight interruptibility preserves position continuity without jumping
    let mut sp = Spring1D::new(0.0, OMEGA_OPEN);
    sp.set_target(1.0);
    for _ in 0..10 {
        sp.step(1.0 / 144.0);
    }
    let mid_pos = sp.pos;
    if !(mid_pos > 0.2 && mid_pos < 0.85) {
        return Err(format!("Unexpected mid-flight spring pos={mid_pos:.4}"));
    }
    sp.set_target(0.0);
    sp.step(1.0 / 144.0);
    if (sp.pos - mid_pos).abs() > 0.12 {
        return Err("Mid-flight retarget jumped discontinuously".into());
    }

    // Verify SpringColor settles smoothly without overshoot
    let mut sc = SpringColor::new([0.1, 0.2, 0.3, 1.0], OMEGA_ACCENT);
    sc.set_target([0.8, 0.6, 0.9, 1.0]);
    for _ in 0..240 {
        sc.step(1.0 / 144.0);
    }
    if !sc.is_settled() {
        return Err("SpringColor did not settle".into());
    }

    // Verify momentum projection math & preset ordering
    let proj = project_momentum_target(2.0, 10.4, MOMENTUM_DECAY_LAMBDA);
    if (proj - 4.0).abs() > 0.01 {
        return Err(format!("project_momentum_target mismatch: {proj:.4}"));
    }
    if !(OMEGA_CLOSE > OMEGA_OPEN
        && OMEGA_HOVER > OMEGA_PEEK
        && OMEGA_MORPH > OMEGA_SCROLL
        && SOFT_RETURN_DURATION_SECS > REDUCE_MOTION_DURATION_SECS)
    {
        return Err("Motion preset constants ordering invalid".into());
    }

    // Verify cubic-bezier(0.65, 0, 0.35, 1) storyboard symmetry & control values
    let b0 = expand_bezier(0.0);
    let b30 = expand_bezier(0.30);
    let b50 = expand_bezier(0.50);
    let b70 = expand_bezier(0.70);
    let b1 = expand_bezier(1.0);
    if b0 != 0.0
        || (b50 - 0.5).abs() > 1e-4
        || b1 != 1.0
        || (b30 + b70 - 1.0).abs() > 1e-3
        || !(b30 > 0.10 && b30 < 0.25)
    {
        return Err(format!(
            "expand_bezier mismatch: b0={b0}, b30={b30:.4}, b50={b50:.4}, b70={b70:.4}, b1={b1}"
        ));
    }

    // Verify Surprise-me spin: monotonic deceleration, zero overshoot, lands within 0.02 card
    // in under 1.6 s at both 60 Hz and 180 Hz (max spin distance is 28 cards).
    for hz in [60.0_f32, 180.0] {
        let steps = 28.0_f32;
        let mut s = Spring1D::new(0.0, SURPRISE_OMEGA);
        s.set_target(steps);
        s.vel = SURPRISE_OMEGA * steps;
        let dt = 1.0 / hz;
        let mut t = 0.0_f32;
        let mut prev_pos = 0.0_f32;
        let mut prev_vel = s.vel;
        while (s.pos - s.target).abs() >= 0.02 && t < 3.0 {
            s.step(dt);
            t += dt;
            if s.pos > steps + 1e-4 || s.pos < prev_pos - 1e-5 || s.vel > prev_vel + 1e-3 {
                return Err(format!("Surprise spin not monotonic/decelerating at {hz} Hz (t={t:.3})"));
            }
            prev_pos = s.pos;
            prev_vel = s.vel;
        }
        if t >= 1.6 {
            return Err(format!("Surprise spin too slow at {hz} Hz: {t:.3}s"));
        }
    }
    Ok(())
}
