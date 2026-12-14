use std::fs;
use std::path::Path;

fn sample_icon_pixel(x: usize, y: usize, w: usize, h: usize) -> (u8, u8, u8, u8) {
    let fx = (x as f32 + 0.5) / w as f32;
    let fy = (y as f32 + 0.5) / h as f32;
    let dx = fx - 0.5;
    let dy = fy - 0.5;
    let dist = (dx * dx + dy * dy).sqrt();

    if dist <= 0.47 {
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
            let aa = ((0.47 - dist) / 0.02).clamp(0.0, 1.0);
            (cr, cg, cb, (aa * 255.0) as u8)
        }
    } else {
        (0, 0, 0, 0)
    }
}

/// Generates a crisp 64x64 BMP-backed Windows `.ico` for OnRustGram.
fn write_onrustgram_ico(path: &Path) -> std::io::Result<()> {
    const W: usize = 64;
    const H: usize = 64;
    let mut bgra = vec![0u8; W * H * 4];

    for y in 0..H {
        for x in 0..W {
            let (r, g, b, a) = sample_icon_pixel(x, y, W, H);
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
    ico.extend_from_slice(&0u16.to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.push(W as u8);
    ico.push(H as u8);
    ico.push(0);
    ico.push(0);
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&32u16.to_le_bytes());
    ico.extend_from_slice(&image_size.to_le_bytes());
    ico.extend_from_slice(&image_offset.to_le_bytes());
    ico.extend_from_slice(&dib_header_size.to_le_bytes());
    ico.extend_from_slice(&(W as i32).to_le_bytes());
    ico.extend_from_slice(&((H * 2) as i32).to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&32u16.to_le_bytes());
    ico.extend_from_slice(&0u32.to_le_bytes());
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

/// Writes a valid 256x256 RGBA PNG (used for Linux `.desktop`/`.deb` and macOS `.icns`/`.dmg`)
/// using pure std Rust with uncompressed zlib blocks (zero build-time crate overhead).
fn write_onrustgram_png(path: &Path) -> std::io::Result<()> {
    const W: usize = 256;
    const H: usize = 256;
    let mut raw = Vec::with_capacity(H * (1 + W * 4));
    for y in 0..H {
        raw.push(0u8); // PNG filter type 0 (None)
        for x in 0..W {
            let (r, g, b, a) = sample_icon_pixel(x, y, W, H);
            raw.extend_from_slice(&[r, g, b, a]);
        }
    }

    // Wrap raw scanlines in valid uncompressed zlib stream (RFC 1950 + RFC 1951 stored blocks)
    let mut zlib = Vec::with_capacity(raw.len() + 64);
    zlib.push(0x78); // CMF
    zlib.push(0x01); // FLG (no dict, fastest)
    let mut pos = 0usize;
    while pos < raw.len() {
        let chunk_len = (raw.len() - pos).min(65535);
        let is_final = pos + chunk_len >= raw.len();
        zlib.push(if is_final { 0x01 } else { 0x00 });
        let len_u16 = chunk_len as u16;
        zlib.extend_from_slice(&len_u16.to_le_bytes());
        zlib.extend_from_slice(&(!len_u16).to_le_bytes());
        zlib.extend_from_slice(&raw[pos..pos + chunk_len]);
        pos += chunk_len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 128);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(W as u32).to_be_bytes());
    ihdr.extend_from_slice(&(H as u32).to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(6); // RGBA
    ihdr.push(0); // compression
    ihdr.push(0); // filter
    ihdr.push(0); // interlace
    push_png_chunk(&mut png, b"IHDR", &ihdr);
    push_png_chunk(&mut png, b"IDAT", &zlib);
    push_png_chunk(&mut png, b"IEND", &[]);

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, png)
}

fn push_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_buf = Vec::with_capacity(4 + data.len());
    crc_buf.extend_from_slice(kind);
    crc_buf.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_buf).to_be_bytes());
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in bytes {
        a = (a + byte as u32) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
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
    println!("cargo:rerun-if-changed=assets/onrustgram.png");

    let ico_path = Path::new("assets/onrustgram.ico");
    if !ico_path.exists() {
        let _ = write_onrustgram_ico(ico_path);
    }
    let png_path = Path::new("assets/onrustgram.png");
    if !png_path.exists() {
        let _ = write_onrustgram_png(png_path);
    }

    #[cfg(windows)]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") && ico_path.exists() {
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
