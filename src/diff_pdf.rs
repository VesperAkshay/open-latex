use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::compiler;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffReport {
    pub reference_pdf: String,
    pub candidate_pdf: String,
    pub page: u32,
    pub similarity: f64,      // 0.0 to 1.0 (1.0 = identical)
    pub diff_pixel_ratio: f64,
    pub width: u32,
    pub height: u32,
    pub diff_image: Option<String>,
    pub summary: String,
}

/// Render a PDF page to an RGB binary PPM (`P6`) file using `pdftoppm` and return bytes.
fn render_page_ppm(pdf: &Path, page: u32, out_prefix: &Path) -> Result<PathBuf> {
    let pdftoppm = compiler::find_binary("pdftoppm")
        .context("pdftoppm not found. Install poppler-utils (e.g. `sudo apt install poppler-utils` or `brew install poppler`) to compute visual PDF diffs.")?;
    let p = page.to_string();
    let status = Command::new(pdftoppm)
        .args(["-r", "120", "-singlefile", "-f", &p, "-l", &p])
        .arg(pdf)
        .arg(out_prefix)
        .status()
        .context("Failed to spawn pdftoppm")?;
    if !status.success() {
        bail!("pdftoppm failed with exit status {status}");
    }
    let ppm = out_prefix.with_extension("ppm");
    if !ppm.exists() {
        bail!("Expected PPM output at {}", ppm.display());
    }
    Ok(ppm)
}

/// Minimal pure-Rust binary PPM (P6) parser (no extra image crates required).
fn read_ppm_p6(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let data = fs::read(path)?;
    let mut idx = 0;

    let read_token = |bytes: &[u8], i: &mut usize| -> Option<String> {
        // Skip whitespace and '#' comments
        while *i < bytes.len() {
            let b = bytes[*i];
            if b.is_ascii_whitespace() {
                *i += 1;
            } else if b == b'#' {
                while *i < bytes.len() && bytes[*i] != b'\n' {
                    *i += 1;
                }
            } else {
                break;
            }
        }
        let start = *i;
        while *i < bytes.len() && !bytes[*i].is_ascii_whitespace() && bytes[*i] != b'#' {
            *i += 1;
        }
        if *i > start {
            String::from_utf8(bytes[start..*i].to_vec()).ok()
        } else {
            None
        }
    };

    let magic = read_token(&data, &mut idx).context("Missing PPM magic")?;
    if magic != "P6" {
        bail!("Unsupported PPM format '{magic}' (expected P6)");
    }
    let width: u32 = read_token(&data, &mut idx)
        .context("Missing PPM width")?
        .parse()?;
    let height: u32 = read_token(&data, &mut idx)
        .context("Missing PPM height")?
        .parse()?;
    let maxval: u32 = read_token(&data, &mut idx)
        .context("Missing PPM maxval")?
        .parse()?;
    if maxval != 255 {
        bail!("Unsupported PPM maxval {maxval} (expected 255)");
    }
    // Single whitespace byte separates header from binary RGB payload
    if idx < data.len() && data[idx].is_ascii_whitespace() {
        idx += 1;
    }
    let expected = (width as usize) * (height as usize) * 3;
    if data.len() < idx + expected {
        bail!("Truncated PPM pixel payload");
    }
    Ok((width, height, data[idx..idx + expected].to_vec()))
}

fn write_ppm_p6(path: &Path, width: u32, height: u32, rgb: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let header = format!("P6\n{width} {height}\n255\n");
    let mut out = Vec::with_capacity(header.len() + rgb.len());
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(rgb);
    fs::write(path, out)?;
    Ok(())
}

fn write_bmp_24(path: &Path, width: u32, height: u32, rgb: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let row_stride = ((width * 3 + 3) / 4) * 4;
    let img_size = row_stride * height;
    let file_size = 54 + img_size;
    let mut out = Vec::with_capacity(file_size as usize);
    // BMP file header (14 bytes)
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&file_size.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    // DIB BITMAPINFOHEADER (40 bytes)
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&24u16.to_le_bytes()); // 24-bit BGR
    out.extend_from_slice(&0u32.to_le_bytes()); // uncompressed
    out.extend_from_slice(&img_size.to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    let pad = (row_stride - width * 3) as usize;
    // BMP rows are stored bottom-to-top in BGR order
    for y in (0..height).rev() {
        for x in 0..width {
            let i = ((y * width + x) as usize) * 3;
            out.push(rgb[i + 2]);
            out.push(rgb[i + 1]);
            out.push(rgb[i]);
        }
        for _ in 0..pad {
            out.push(0);
        }
    }
    fs::write(path, out)?;
    Ok(())
}

pub fn diff_pdfs(
    ref_pdf: &Path,
    cand_pdf: &Path,
    page: u32,
    out_diff_ppm: Option<&Path>,
) -> Result<DiffReport> {
    if !ref_pdf.exists() {
        bail!("Reference PDF not found: {}", ref_pdf.display());
    }
    if !cand_pdf.exists() {
        bail!("Candidate PDF not found: {}", cand_pdf.display());
    }

    let tmp_dir = std::env::temp_dir().join("open-latex-diff");
    fs::create_dir_all(&tmp_dir)?;
    let ref_prefix = tmp_dir.join("ref");
    let cand_prefix = tmp_dir.join("cand");

    let ref_ppm = render_page_ppm(ref_pdf, page, &ref_prefix)?;
    let cand_ppm = render_page_ppm(cand_pdf, page, &cand_prefix)?;

    let (rw, rh, rbuf) = read_ppm_p6(&ref_ppm)?;
    let (cw, ch, cbuf) = read_ppm_p6(&cand_ppm)?;

    let w = rw.min(cw);
    let h = rh.min(ch);
    let total_pixels = (w as u64) * (h as u64);
    let mut diff_pixels: u64 = 0;
    let mut abs_sum: f64 = 0.0;
    let mut diff_img = Vec::with_capacity((total_pixels as usize) * 3);

    for y in 0..h {
        for x in 0..w {
            let ri = ((y * rw + x) as usize) * 3;
            let ci = ((y * cw + x) as usize) * 3;
            let dr = (rbuf[ri] as i32 - cbuf[ci] as i32).abs();
            let dg = (rbuf[ri + 1] as i32 - cbuf[ci + 1] as i32).abs();
            let db = (rbuf[ri + 2] as i32 - cbuf[ci + 2] as i32).abs();
            let delta = (dr + dg + db) as f64 / (3.0 * 255.0);
            abs_sum += delta;

            if dr > 18 || dg > 18 || db > 18 {
                diff_pixels += 1;
                // Highlight mismatch in vivid red
                diff_img.extend_from_slice(&[235, 58, 72]);
            } else {
                // Dim grayscale background for matched pixels
                let lum = ((cbuf[ci] as u16 + cbuf[ci + 1] as u16 + cbuf[ci + 2] as u16) / 3) as u8;
                let faded = 200u8.saturating_add(lum / 5);
                diff_img.extend_from_slice(&[faded, faded, faded]);
            }
        }
    }

    let _ = fs::remove_file(&ref_ppm);
    let _ = fs::remove_file(&cand_ppm);

    let similarity = if total_pixels > 0 {
        (1.0 - (abs_sum / total_pixels as f64)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let diff_pixel_ratio = if total_pixels > 0 {
        diff_pixels as f64 / total_pixels as f64
    } else {
        1.0
    };

    let diff_image = if let Some(out_path) = out_diff_ppm {
        if out_path.extension().and_then(|e| e.to_str()) == Some("bmp") {
            write_bmp_24(out_path, w, h, &diff_img)?;
        } else {
            write_ppm_p6(out_path, w, h, &diff_img)?;
        }
        Some(out_path.display().to_string())
    } else {
        None
    };

    let summary = format!(
        "Page {page}: {:.2}% visual similarity ({:.2}% differing pixels, {w}x{h}).",
        similarity * 100.0,
        diff_pixel_ratio * 100.0
    );

    Ok(DiffReport {
        reference_pdf: ref_pdf.display().to_string(),
        candidate_pdf: cand_pdf.display().to_string(),
        page,
        similarity,
        diff_pixel_ratio,
        width: w,
        height: h,
        diff_image,
        summary,
    })
}
