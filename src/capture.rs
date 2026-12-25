#[derive(Clone)]
pub struct ScreenCapture {
    pub vx: i32,
    pub vy: i32,
    pub width: i32,
    pub height: i32,
    /// Top-down 32-bit BGRA pixels (alpha set to 255).
    pub bgra: Vec<u8>,
    /// Monitor rectangles in capture-local pixel coordinates.
    pub monitors: Vec<MonitorRect>,
    pub cursor_x: i32,
    pub cursor_y: i32,
}

pub fn encode_bgra_to_png(bgra: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    use std::io::Write;
    let wi = w as usize;
    let hi = h as usize;
    let row_bytes = wi.checked_mul(4).ok_or("png row overflow")?;
    let expected = row_bytes.checked_mul(hi).ok_or("png size overflow")?;
    if w == 0 || h == 0 || bgra.len() < expected {
        return Err("invalid BGRA buffer dimensions".to_string());
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        let mut stream = writer.stream_writer().map_err(|e| e.to_string())?;
        let mut row_rgba = vec![0u8; row_bytes];
        for y in 0..hi {
            let src = &bgra[y * row_bytes..(y + 1) * row_bytes];
            for (spx, dpx) in src.as_chunks::<4>().0.iter().zip(row_rgba.as_chunks_mut::<4>().0) {
                dpx[0] = spx[2];
                dpx[1] = spx[1];
                dpx[2] = spx[0];
                dpx[3] = 255;
            }
            stream.write_all(&row_rgba).map_err(|e| e.to_string())?;
        }
        stream.finish().map_err(|e| e.to_string())?;
    }
    Ok(out)
}

