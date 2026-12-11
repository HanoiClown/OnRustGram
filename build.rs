use std::fs;
use std::path::Path;

/// Generates a crisp 32x32 BMP-backed Windows `.ico` for OnRustGram (Telegram blue gradient circle
/// with white paper-plane & Rust-orange wing accent) if not already present, then embeds it into
/// the Windows binary via `winres`.
fn write_onrustgram_ico(path: &Path) -> std::io::Result<()> {
    const W: usize = 32;
    const H: usize = 32;
    let mut bgra = vec![0u8; W * H * 4];

    for y in 0..H {
        for x in 0..W {
            let fx = (x as f32 + 0.5) / W as f32;
            let fy = (y as f32 + 0.5) / H as f32;
            let dx = fx - 0.5;
            let dy = fy - 0.5;
            let dist = (dx * dx + dy * dy).sqrt();

            let (r, g, b, a) = if dist <= 0.47 {
                // Smooth circular Telegram blue gradient (#2AABEE -> #1E88C7)
                let t = ((fx + fy) * 0.5).clamp(0.0, 1.0);
                let mut cr = (42.0 * (1.0 - t) + 28.0 * t) as u8;
                let mut cg = (171.0 * (1.0 - t) + 132.0 * t) as u8;
                let mut cb = (238.0 * (1.0 - t) + 196.0 * t) as u8;

                // Subtle Rust-orange outer ring highlight
                if dist > 0.415 {
                    cr = 232;
                    cg = 112;
                    cb = 56;
                }

                // Crisp white Telegram paper-plane polygon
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

            // ICO BMP rows are stored bottom-up in BGRA order
            let row = H - 1 - y;
            let idx = (row * W + x) * 4;
            bgra[idx] = b;
            bgra[idx + 1] = g;
            bgra[idx + 2] = r;
            bgra[idx + 3] = a;
        }
    }

    let and_mask = vec![0u8; (W / 8) * H];
    let dib_header_size: u32 = 40;
    let image_size: u32 = dib_header_size + bgra.len() as u32 + and_mask.len() as u32;
    let image_offset: u32 = 6 + 16;

    let mut ico = Vec::with_capacity(image_offset as usize + image_size as usize);
    // ICONDIR
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type = ICO
    ico.extend_from_slice(&1u16.to_le_bytes()); // count = 1
    // ICONDIRENTRY
    ico.push(W as u8);
    ico.push(H as u8);
    ico.push(0); // color count
    ico.push(0); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // planes
    ico.extend_from_slice(&32u16.to_le_bytes()); // bpp
    ico.extend_from_slice(&image_size.to_le_bytes());
    ico.extend_from_slice(&image_offset.to_le_bytes());
    // BITMAPINFOHEADER
    ico.extend_from_slice(&dib_header_size.to_le_bytes());
    ico.extend_from_slice(&(W as i32).to_le_bytes());
    ico.extend_from_slice(&((H * 2) as i32).to_le_bytes()); // XOR + AND height
    ico.extend_from_slice(&1u16.to_le_bytes()); // planes
    ico.extend_from_slice(&32u16.to_le_bytes()); // bitcount
    ico.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    ico.extend_from_slice(&(bgra.len() as u32).to_le_bytes());
    ico.extend_from_slice(&0i32.to_le_bytes());
    ico.extend_from_slice(&0i32.to_le_bytes());
    ico.extend_from_slice(&0u32.to_le_bytes());
    ico.extend_from_slice(&0u32.to_le_bytes());
    ico.extend_from_slice(&bgra);
    ico.extend_from_slice(&and_mask);

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, ico)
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

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/onrustgram.ico");

    let ico_path = Path::new("assets/onrustgram.ico");
    if !ico_path.exists() {
        let _ = write_onrustgram_ico(ico_path);
    }

    #[cfg(windows)]
    {
        if ico_path.exists() {
            let mut res = winres::WindowsResource::new();
            res.set_icon("assets/onrustgram.ico");
            res.set("ProductName", "OnRustGram Desktop");
            res.set(
                "FileDescription",
                "OnRustGram — Pure Rust Telegram Client (GPLv3)",
            );
            res.set("LegalCopyright", "GNU GPLv3 — OnRustGram Contributors");
            if let Err(e) = res.compile() {
                println!("cargo:warning=winres icon embedding skipped: {e}");
            }
        }
    }
}
