// Decode `data`, produce a ≤300×500 JPEG thumbnail at `dest`, return
// (scan_width, scan_height, thumb_width, thumb_height) on success.
pub fn generate_thumb(data: &[u8], dest: &std::path::Path) -> Option<(u32, u32, u32, u32)> {
    let img = image::load_from_memory(data).ok()?;
    let (sw, sh) = (img.width(), img.height());
    let thumb = img.thumbnail(300, 500);
    let (tw, th) = (thumb.width(), thumb.height());
    thumb.save(dest).ok()?;
    Some((sw, sh, tw, th))
}

// If `filename` already exists in `scans_dir`, generate a new name that sorts
// immediately after it by appending 'b'..'z' before the extension.
pub fn resolve_scan_filename(scans_dir: &std::path::Path, filename: &str) -> String {
    if !scans_dir.join(filename).exists() {
        return filename.to_string();
    }
    let p = std::path::Path::new(filename);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(filename);
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
    let dot_ext = if ext.is_empty() { String::new() } else { format!(".{ext}") };
    for c in b'b'..=b'z' {
        let candidate = format!("{stem}{}{dot_ext}", c as char);
        if !scans_dir.join(&candidate).exists() {
            return candidate;
        }
    }
    format!("{stem}_dup{dot_ext}")
}

/// Crop `bbox` out of the scan at `src` and write it to `dest` as JPEG.
///
/// The bbox is in the scan's own pixels, which is what hOCR records, so no
/// scaling is involved -- the only arithmetic is the margin and the clamp to
/// the edges of the page.
///
/// `margin` is a fraction of the crop's own size, added on every side. A hOCR
/// box is drawn tight around the ink, which on a figure tends to shave off the
/// frame rule and on a photograph cuts the last row of pixels, so a little air
/// is wanted; 0.02 is two percent.
///
/// Returns the size written, or a message saying what went wrong. A caller that
/// cannot produce the picture still produces the text: an image missing from a
/// compiled section is worth reporting and not worth failing over.
pub fn crop_to_jpeg(
    src: &std::path::Path,
    bbox: [i32; 4],
    margin: f32,
    dest: &std::path::Path,
) -> Result<(u32, u32), String> {
    let data = std::fs::read(src).map_err(|e| format!("{}: {e}", src.display()))?;
    let img = image::load_from_memory(&data)
        .map_err(|e| format!("{} is not an image we can read: {e}", src.display()))?;

    let (page_w, page_h) = (img.width() as i32, img.height() as i32);
    let [x0, y0, x1, y1] = bbox;
    let (w, h) = ((x1 - x0).max(1), (y1 - y0).max(1));
    let (pad_x, pad_y) = (
        (w as f32 * margin).round() as i32,
        (h as f32 * margin).round() as i32,
    );

    let left = (x0 - pad_x).clamp(0, page_w.saturating_sub(1).max(0));
    let top = (y0 - pad_y).clamp(0, page_h.saturating_sub(1).max(0));
    let right = (x1 + pad_x).clamp(left + 1, page_w.max(left + 1));
    let bottom = (y1 + pad_y).clamp(top + 1, page_h.max(top + 1));

    let cropped = img.crop_imm(
        left as u32,
        top as u32,
        (right - left) as u32,
        (bottom - top) as u32,
    );
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    cropped
        .to_rgb8()
        .save(dest)
        .map_err(|e| format!("could not write {}: {e}", dest.display()))?;
    Ok((cropped.width(), cropped.height()))
}
