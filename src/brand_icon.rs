/// Shared pure-Rust procedural generator for the WallFlow brand mark.
/// Used identically by:
/// - `build.rs` (embedded Windows `.exe` icon resource at 16/32/48/64 px)
/// - `daemon.rs` (system tray `HICON` at 32 px)
/// - `settings_ui.rs` (Settings window icon + sidebar brand mark at 64 px)
///
/// Returns straight (unpremultiplied) RGBA bytes of length `size * size * 4`.
pub fn generate_brand_icon_rgba(size: u32) -> Vec<u8> {
    let s = size.max(1) as usize;
    let sf = s as f32;
    let mut out = vec![0u8; s * s * 4];
    let aa = 1.4 / sf;

    for y in 0..s {
        let v = (y as f32 + 0.5) / sf;
        let py = (v - 0.5) * 2.0 / 0.90;
        for x in 0..s {
            let u = (x as f32 + 0.5) / sf;
            let px = (u - 0.5) * 2.0 / 0.90;

            // Smooth squircle silhouette
            let sd = (px.abs().powf(3.6) + py.abs().powf(3.6)).powf(1.0 / 3.6) - 1.0;
            let shape_a = (0.5 - sd / (aa * 2.2)).clamp(0.0, 1.0);
            if shape_a <= 0.001 {
                continue;
            }

            // Calm #7AA2F7 accent gradient (subtle top-left light to deep accent bottom-right)
            let t = ((u + v) * 0.5).clamp(0.0, 1.0);
            let mut r = 152.0 + (102.0 - 152.0) * t;
            let mut g = 184.0 + (142.0 - 184.0) * t;
            let mut b = 252.0 + (242.0 - 252.0) * t;

            // Subtle top-edge highlight inside the squircle
            let rim = (1.0 - (v * 2.4)).clamp(0.0, 1.0) * 0.10;
            r = (r + 255.0 * rim).min(255.0);
            g = (g + 255.0 * rim).min(255.0);
            b = (b + 255.0 * rim).min(255.0);

            // Smooth dark wave stroke (#0B0C0F) with rounded end caps
            let u_clamped = u.clamp(0.22, 0.78);
            let wave_y = 0.50 - ((u_clamped - 0.50) * 5.2).sin() * 0.165;
            // Approximate perpendicular distance to curve using local slope
            let slope = -((u_clamped - 0.50) * 5.2).cos() * 5.2 * 0.165;
            let dx = u - u_clamped;
            let dy = v - wave_y;
            let dist = if dx.abs() < 1e-5 {
                dy.abs() / (1.0 + slope * slope).sqrt()
            } else {
                (dx * dx + dy * dy).sqrt()
            };
            let half_thick = 0.068;
            let wave_cov = ((half_thick - dist) / (aa * 1.15) + 0.5).clamp(0.0, 1.0);

            r = r * (1.0 - wave_cov) + 11.0 * wave_cov;
            g = g * (1.0 - wave_cov) + 12.0 * wave_cov;
            b = b * (1.0 - wave_cov) + 15.0 * wave_cov;

            let idx = (y * s + x) * 4;
            out[idx] = r.round().clamp(0.0, 255.0) as u8;
            out[idx + 1] = g.round().clamp(0.0, 255.0) as u8;
            out[idx + 2] = b.round().clamp(0.0, 255.0) as u8;
            out[idx + 3] = (shape_a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}
