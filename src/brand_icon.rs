/// Shared pure-Rust procedural generator for the **Tayf (طيف)** brand mark.
/// Visual identity: an obsidian-glass squircle housing a luminous spectral prism —
/// three harmonious refracted light ribbons (cyan `#7DCFFF`, indigo `#7AA2F7`, violet `#BB9AF7`)
/// fanning cleanly from a soft pearl prism core.
///
/// Used identically by:
/// - `build.rs` (embedded Windows `.exe` icon resource at 16/32/48/64/128 px)
/// - `daemon.rs` (system tray `HICON` at 32 px)
/// - `settings_ui.rs` (Settings window icon + sidebar brand mark at 64 px)
///
/// Returns straight (unpremultiplied) RGBA bytes of length `size * size * 4`.
pub fn generate_brand_icon_rgba(size: u32) -> Vec<u8> {
    let s = size.max(1) as usize;
    let sf = s as f32;
    let mut out = vec![0u8; s * s * 4];
    let aa = 1.35 / sf;

    let ribbon_dist = |u: f32, v: f32, y_end: f32, bow: f32| -> f32 {
        // Parametric cubic-like smooth arc from prism core (0.24, 0.50) to (0.80, y_end)
        let t = ((u - 0.24) / 0.56).clamp(0.0, 1.0);
        let smooth_t = t * t * (3.0 - 2.0 * t);
        let cx = 0.24 + t * 0.56;
        let cy = 0.50 + (y_end - 0.50) * smooth_t + (t * std::f32::consts::PI).sin() * bow;
        let dy_dt = (y_end - 0.50) * (6.0 * t * (1.0 - t))
            + (t * std::f32::consts::PI).cos() * std::f32::consts::PI * bow;
        let slope = dy_dt / 0.56;
        let dx = u - cx;
        let dy = v - cy;
        if dx.abs() < 1e-4 {
            dy.abs() / (1.0 + slope * slope).sqrt()
        } else {
            (dx * dx + dy * dy).sqrt()
        }
    };

    for y in 0..s {
        let v = (y as f32 + 0.5) / sf;
        let py = (v - 0.5) * 2.0 / 0.90;
        for x in 0..s {
            let u = (x as f32 + 0.5) / sf;
            let px = (u - 0.5) * 2.0 / 0.90;

            // Smooth Apple/Fluent squircle silhouette
            let sd = (px.abs().powf(3.8) + py.abs().powf(3.8)).powf(1.0 / 3.8) - 1.0;
            let shape_a = (0.5 - sd / (aa * 2.1)).clamp(0.0, 1.0);
            if shape_a <= 0.001 {
                continue;
            }

            // Deep obsidian glass base (#0C0F16 -> #151A26) with subtle spectral aura behind prism
            let g_t = (u * 0.45 + v * 0.55).clamp(0.0, 1.0);
            let mut r = 13.0 + 10.0 * (1.0 - g_t);
            let mut g = 16.0 + 11.0 * (1.0 - g_t);
            let mut b = 24.0 + 16.0 * (1.0 - g_t);

            // Soft atmospheric spectrum bloom centered on the prism fan
            let d_aura = ((u - 0.52).powi(2) + (v - 0.50).powi(2)).sqrt();
            let aura = (-d_aura * d_aura * 6.5).exp() * 0.24;
            r += 110.0 * aura;
            g += 155.0 * aura;
            b += 248.0 * aura;

            // Subtle glass rim around squircle edge (brighter on top edge like Raycast obsidian glass)
            let rim_band = (1.0 - ((sd + 0.045).abs() / (0.042 + aa))).clamp(0.0, 1.0);
            let top_bias = (1.15 - v * 1.1).clamp(0.18, 1.0);
            let rim_k = rim_band * top_bias * 0.28;
            r += 210.0 * rim_k;
            g += 225.0 * rim_k;
            b += 255.0 * rim_k;

            // Three refracted Tayf (طيف) spectrum light ribbons emerging from prism core (0.24, 0.50)
            let d_top = ribbon_dist(u, v, 0.27, -0.045);
            let d_mid = ribbon_dist(u, v, 0.50, -0.012);
            let d_bot = ribbon_dist(u, v, 0.73, 0.045);

            // Taper thickness slightly along the beam so the prism origin feels sharp & energetic
            let t_u = ((u - 0.24) / 0.56).clamp(0.0, 1.0);
            let half_w = 0.036 + 0.016 * t_u;

            let c_top = ((half_w - d_top) / (aa * 1.25) + 0.5).clamp(0.0, 1.0);
            let c_mid = (((half_w * 1.12) - d_mid) / (aa * 1.25) + 0.5).clamp(0.0, 1.0);
            let c_bot = ((half_w - d_bot) / (aa * 1.25) + 0.5).clamp(0.0, 1.0);

            // Blend lower (Violet #BB9AF7), upper (Cyan #7DCFFF), then center hero (Indigo #7AA2F7 -> Pearl)
            let blend_rgb = |r: &mut f32, g: &mut f32, b: &mut f32, cr: f32, cg: f32, cb: f32, a: f32| {
                *r = *r * (1.0 - a) + cr * a;
                *g = *g * (1.0 - a) + cg * a;
                *b = *b * (1.0 - a) + cb * a;
            };
            blend_rgb(&mut r, &mut g, &mut b, 187.0, 154.0, 247.0, c_bot * 0.94); // Violet #BB9AF7
            blend_rgb(&mut r, &mut g, &mut b, 125.0, 207.0, 255.0, c_top * 0.96); // Cyan #7DCFFF
            let mid_r = 122.0 + 75.0 * (1.0 - t_u);
            let mid_g = 162.0 + 60.0 * (1.0 - t_u);
            let mid_b = 247.0 + 8.0 * (1.0 - t_u);
            blend_rgb(&mut r, &mut g, &mut b, mid_r, mid_g, mid_b, c_mid);

            // Luminous pearl prism origin jewel at (0.24, 0.50)
            let d_core = ((u - 0.24).powi(2) + (v - 0.50).powi(2)).sqrt();
            let core_cov = ((0.064 - d_core) / (aa * 1.3) + 0.5).clamp(0.0, 1.0);
            let core_glow = (-d_core * d_core * 46.0).exp() * 0.42;
            r += 190.0 * core_glow;
            g += 220.0 * core_glow;
            b += 255.0 * core_glow;
            blend_rgb(&mut r, &mut g, &mut b, 240.0, 246.0, 255.0, core_cov);

            let idx = (y * s + x) * 4;
            out[idx] = r.round().clamp(0.0, 255.0) as u8;
            out[idx + 1] = g.round().clamp(0.0, 255.0) as u8;
            out[idx + 2] = b.round().clamp(0.0, 255.0) as u8;
            out[idx + 3] = (shape_a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}
