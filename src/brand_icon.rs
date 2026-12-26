/// Shared pure-Rust procedural generator for the **Tayf (طيف)** brand mark.
/// Visual identity: **Spectral Cascade** — a precision obsidian-glass squircle framing three
/// layered floating gallery cards (tilted orchid-violet and aurora-teal side cards behind a
/// crisp sapphire hero card with a sweeping luminous spectral aurora arc and true circular orb).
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
    let aa = (1.15 / sf).max(0.0035);

    // Signed distance to a rotated rounded rectangle centered at (cx, cy) with half-extents (hx, hy)
    let rbox_sdf = |u: f32, v: f32, cx: f32, cy: f32, hx: f32, hy: f32, rad: f32, angle: f32| -> (f32, f32, f32) {
        let dx = u - cx;
        let dy = v - cy;
        let ca = angle.cos();
        let sa = angle.sin();
        let lx = dx * ca + dy * sa;
        let ly = -dx * sa + dy * ca;
        let qx = lx.abs() - (hx - rad);
        let qy = ly.abs() - (hy - rad);
        let out_d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
        let in_d = qx.max(qy).min(0.0);
        let sd = out_d + in_d - rad;
        let lu = (lx / (hx * 2.0) + 0.5).clamp(0.0, 1.0);
        let lv = (ly / (hy * 2.0) + 0.5).clamp(0.0, 1.0);
        (sd, lu, lv)
    };

    let blend_rgb = |r: &mut f32, g: &mut f32, b: &mut f32, cr: f32, cg: f32, cb: f32, a: f32| {
        let a = a.clamp(0.0, 1.0);
        *r = *r * (1.0 - a) + cr * a;
        *g = *g * (1.0 - a) + cg * a;
        *b = *b * (1.0 - a) + cb * a;
    };

    for y in 0..s {
        let v = (y as f32 + 0.5) / sf;
        let py = (v - 0.5) * 2.0 / 0.92;
        for x in 0..s {
            let u = (x as f32 + 0.5) / sf;
            let px = (u - 0.5) * 2.0 / 0.92;

            // Precision Apple/Fluent squircle container
            let sd_sq = (px.abs().powf(4.2) + py.abs().powf(4.2)).powf(1.0 / 4.2) - 1.0;
            let shape_a = (0.5 - sd_sq / (aa * 2.2)).clamp(0.0, 1.0);
            if shape_a <= 0.001 {
                continue;
            }

            // Deep inky midnight obsidian glass base (#080A10 -> #121726)
            let diag = (u * 0.40 + v * 0.60).clamp(0.0, 1.0);
            let mut r = 8.0 + 12.0 * (1.0 - diag);
            let mut g = 10.0 + 15.0 * (1.0 - diag);
            let mut b = 16.0 + 23.0 * (1.0 - diag);

            // Subtle dual-tone atmospheric spectral backlight behind the cards
            let d_gl = ((u - 0.28).powi(2) + (v - 0.45).powi(2)).sqrt();
            let gl = (-d_gl * d_gl * 7.5).exp() * 0.20;
            r += 155.0 * gl;
            g += 82.0 * gl;
            b += 248.0 * gl;

            let d_gr = ((u - 0.72).powi(2) + (v - 0.55).powi(2)).sqrt();
            let gr = (-d_gr * d_gr * 7.5).exp() * 0.18;
            r += 42.0 * gr;
            g += 190.0 * gr;
            b += 248.0 * gr;

            // Razor-crisp 1.5px glass rim around squircle edge (zero pillowing)
            let rim_w = (0.015_f32).max(aa * 1.4);
            let rim_band = (1.0 - ((sd_sq + rim_w * 0.85).abs() / rim_w)).clamp(0.0, 1.0);
            let top_bias = (1.25 - v * 1.25).clamp(0.14, 1.0);
            blend_rgb(&mut r, &mut g, &mut b, 215.0, 228.0, 255.0, rim_band * top_bias * 0.26);

            // ---- 1. Left tilted spectral card (Orchid-Violet -> Magenta, -15 deg) ----
            let (sd_l, lu_l, lv_l) = rbox_sdf(u, v, 0.295, 0.535, 0.145, 0.225, 0.048, -0.25);
            let cov_l = (0.5 - sd_l / aa).clamp(0.0, 1.0);
            let sh_l = (-sd_l.max(0.0) * 24.0).exp() * 0.42;
            blend_rgb(&mut r, &mut g, &mut b, 2.0, 3.0, 7.0, sh_l * (1.0 - cov_l));
            if cov_l > 0.001 {
                let cr = 96.0 + 132.0 * (1.0 - lv_l) + 22.0 * lu_l;
                let cg = 46.0 + 78.0 * (1.0 - lv_l) + 12.0 * (1.0 - lu_l);
                let cb = 196.0 + 52.0 * (1.0 - lv_l);
                blend_rgb(&mut r, &mut g, &mut b, cr, cg, cb, cov_l * 0.96);
                // Crisp thin hairline edge
                let edge_w = (0.0055_f32).max(aa * 1.1);
                let edge_l = (1.0 - ((sd_l + edge_w * 0.7).abs() / edge_w)).clamp(0.0, 1.0) * cov_l;
                blend_rgb(&mut r, &mut g, &mut b, 250.0, 228.0, 255.0, edge_l * 0.36);
            }

            // ---- 2. Right tilted spectral card (Aurora Sky -> Emerald Teal, +15 deg) ----
            let (sd_r, lu_r, lv_r) = rbox_sdf(u, v, 0.705, 0.535, 0.145, 0.225, 0.048, 0.25);
            let cov_r = (0.5 - sd_r / aa).clamp(0.0, 1.0);
            let sh_r = (-sd_r.max(0.0) * 24.0).exp() * 0.42;
            blend_rgb(&mut r, &mut g, &mut b, 2.0, 3.0, 7.0, sh_r * (1.0 - cov_r));
            if cov_r > 0.001 {
                let cr = 16.0 + 48.0 * (1.0 - lv_r);
                let cg = 136.0 + 96.0 * (1.0 - lv_r) + 14.0 * lu_r;
                let cb = 198.0 + 52.0 * (1.0 - lv_r) - 28.0 * lv_r;
                blend_rgb(&mut r, &mut g, &mut b, cr, cg, cb, cov_r * 0.96);
                let edge_w = (0.0055_f32).max(aa * 1.1);
                let edge_r = (1.0 - ((sd_r + edge_w * 0.7).abs() / edge_w)).clamp(0.0, 1.0) * cov_r;
                blend_rgb(&mut r, &mut g, &mut b, 215.0, 252.0, 255.0, edge_r * 0.38);
            }

            // ---- 3. Center Hero Wallpaper Card (crisp upright floating hero) ----
            let (sd_c, lu_c, lv_c) = rbox_sdf(u, v, 0.50, 0.495, 0.196, 0.286, 0.056, 0.0);
            let cov_c = (0.5 - sd_c / aa).clamp(0.0, 1.0);
            // Tight crisp floating drop shadow separating hero from side cards
            let sh_c = (-sd_c.max(0.0) * 18.0).exp() * 0.68;
            blend_rgb(&mut r, &mut g, &mut b, 2.0, 4.0, 9.0, sh_c * (1.0 - cov_c));

            if cov_c > 0.001 {
                // Rich luminous zenith-to-twilight sky (#6CC5FF -> #4B78F5 -> #24368A)
                let sky_t = (lv_c * 0.88 + (1.0 - lu_c) * 0.12).clamp(0.0, 1.0);
                let mut hr = 28.0 + 78.0 * (1.0 - sky_t).powf(1.25);
                let mut hg = 62.0 + 150.0 * (1.0 - sky_t).powf(1.05);
                let mut hb = 165.0 + 90.0 * (1.0 - sky_t);

                // Sweeping diagonal spectral aurora ribbon ("طيف") curving across the mid-lower card
                let aurora_y = 0.62 - 0.15 * lu_c + 0.065 * ((lu_c * 4.4 - 0.6).sin());
                let d_aur = lv_c - aurora_y;
                // Luminous spectral cyan-pearl ribbon sheen riding the ridge
                let aur_ribbon = (-d_aur * d_aur * 85.0).exp();
                blend_rgb(&mut hr, &mut hg, &mut hb, 185.0, 240.0, 255.0, aur_ribbon * 0.78);

                // Sculpted twilight mountain ridge below the aurora ribbon
                let ridge1_cov = (d_aur / (aa * 1.9) + 0.5).clamp(0.0, 1.0);
                let r1_r = 22.0 + 38.0 * (1.0 - lv_c);
                let r1_g = 30.0 + 54.0 * (1.0 - lv_c);
                let r1_b = 76.0 + 84.0 * (1.0 - lv_c);
                blend_rgb(&mut hr, &mut hg, &mut hb, r1_r, r1_g, r1_b, ridge1_cov * 0.96);

                // Deep foreground obsidian-indigo silhouette sweeping opposite direction for dynamic motion
                let fg_y = 0.72 + 0.11 * lu_c - 0.045 * ((lu_c * 3.8 + 0.9).sin());
                let d_fg = lv_c - fg_y;
                let fg_cov = (d_fg / (aa * 1.8) + 0.5).clamp(0.0, 1.0);
                blend_rgb(&mut hr, &mut hg, &mut hb, 11.0, 14.0, 30.0, fg_cov * 0.96);
                let fg_rim = (-d_fg * d_fg * 160.0).exp() * 0.55;
                blend_rgb(&mut hr, &mut hg, &mut hb, 178.0, 148.0, 255.0, fg_rim);

                // True screen-space circular luminous pearl sun/moon orb at (0.575, 0.355)
                let d_orb = ((u - 0.578).powi(2) + (v - 0.352).powi(2)).sqrt();
                let orb_glow = (-d_orb * d_orb * 165.0).exp() * 0.44;
                blend_rgb(&mut hr, &mut hg, &mut hb, 232.0, 248.0, 255.0, orb_glow);
                let orb_cov = ((0.046 - d_orb) / aa + 0.5).clamp(0.0, 1.0);
                blend_rgb(&mut hr, &mut hg, &mut hb, 250.0, 253.0, 255.0, orb_cov);

                blend_rgb(&mut r, &mut g, &mut b, hr, hg, hb, cov_c);

                // Razor-crisp 1.5px specular glass frame around center hero card (zero pillowing!)
                let edge_w = (0.0055_f32).max(aa * 1.15);
                let edge_c = (1.0 - ((sd_c + edge_w * 0.72).abs() / edge_w)).clamp(0.0, 1.0) * cov_c;
                let top_hi = (1.25 - lv_c * 0.92).clamp(0.28, 1.0);
                blend_rgb(&mut r, &mut g, &mut b, 242.0, 248.0, 255.0, edge_c * top_hi * 0.65);
            }

            let idx = (y * s + x) * 4;
            out[idx] = r.round().clamp(0.0, 255.0) as u8;
            out[idx + 1] = g.round().clamp(0.0, 255.0) as u8;
            out[idx + 2] = b.round().clamp(0.0, 255.0) as u8;
            out[idx + 3] = (shape_a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}
