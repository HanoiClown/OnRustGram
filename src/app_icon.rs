/// Generates the crisp 32x32 RGBA OnRustGram brand icon used for the native window titlebar,
/// taskbar, and Windows system tray icon.
pub fn generate_rgba_icon(size: usize) -> Vec<u8> {
    let mut rgba = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let fx = (x as f32 + 0.5) / size as f32;
            let fy = (y as f32 + 0.5) / size as f32;
            let dx = fx - 0.5;
            let dy = fy - 0.5;
            let dist = (dx * dx + dy * dy).sqrt();

            let (r, g, b, a) = if dist <= 0.47 {
                let t = ((fx + fy) * 0.5).clamp(0.0, 1.0);
                let mut cr = (42.0 * (1.0 - t) + 28.0 * t) as u8;
                let mut cg = (171.0 * (1.0 - t) + 132.0 * t) as u8;
                let mut cb = (238.0 * (1.0 - t) + 196.0 * t) as u8;
                if dist > 0.415 {
                    cr = 232;
                    cg = 112;
                    cb = 56;
                }
                let in_plane = point_in_tri((fx, fy), (0.20, 0.50), (0.79, 0.27), (0.64, 0.76))
                    && !point_in_tri((fx, fy), (0.42, 0.58), (0.72, 0.34), (0.50, 0.67));
                if in_plane {
                    (255, 255, 255, 255)
                } else {
                    let aa = ((0.47 - dist) / 0.025).clamp(0.0, 1.0);
                    (cr, cg, cb, (aa * 255.0) as u8)
                }
            } else {
                (0, 0, 0, 0)
            };

            let idx = (y * size + x) * 4;
            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = a;
        }
    }
    rgba
}

pub fn viewport_icon_data() -> egui::IconData {
    egui::IconData {
        rgba: generate_rgba_icon(64),
        width: 64,
        height: 64,
    }
}

fn sign(p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)) -> f32 {
    (p1.0 - p3.0) * (p2.1 - p3.1) - (p2.0 - p3.0) * (p1.1 - p3.1)
}

fn point_in_tri(pt: (f32, f32), v1: (f32, f32), v2: (f32, f32), v3: (f32, f32)) -> bool {
    let d1 = sign(pt, v1, v2);
    let d2 = sign(pt, v2, v3);
    let d3 = sign(pt, v3, v1);
    let has_neg = (d1 < 0.0) || (d2 < 0.0) || (d3 < 0.0);
    let has_pos = (d1 > 0.0) || (d2 > 0.0) || (d3 > 0.0);
    !(has_neg && has_pos)
}
