use flate2::read::GzDecoder;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Result of a reverse SyncTeX lookup (PDF coordinates -> source file & line).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SynctexHit {
    pub file: String,
    pub line: u32,
}

#[derive(Debug, Clone)]
struct SynctexNode {
    tag: u32,
    line: u32,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    d: f64,
    is_leaf: bool,
}

/// Find the `.synctex.gz` (or `.synctex`) file corresponding to `output_pdf`.
pub fn find_synctex_file(output_pdf: &Path) -> Option<PathBuf> {
    let stem = output_pdf.file_stem()?.to_string_lossy();
    let dir = output_pdf.parent()?;
    let gz = dir.join(format!("{stem}.synctex.gz"));
    if gz.exists() {
        return Some(gz);
    }
    let plain = dir.join(format!("{stem}.synctex"));
    if plain.exists() {
        return Some(plain);
    }
    None
}

/// Read a `.synctex.gz` or plain `.synctex` file into a UTF-8 string (lossy).
fn read_synctex_text(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let is_gz = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("gz"))
        .unwrap_or(false);
    let mut bytes = Vec::new();
    if is_gz {
        GzDecoder::new(file).read_to_end(&mut bytes).ok()?;
    } else {
        let mut f = file;
        f.read_to_end(&mut bytes).ok()?;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Reverse lookup: given a PDF `page` (1-indexed) and coordinates `(x_pt, y_pt)` in
/// PDF big points (origin at top-left, as used by PDF.js & `synctex edit`), find the
/// closest source file and line from `synctex_path`.
pub fn lookup_edit(
    synctex_path: &Path,
    project_root: &Path,
    page: u32,
    x_pt: f64,
    y_pt: f64,
) -> Option<SynctexHit> {
    let text = read_synctex_text(synctex_path)?;
    let hit = lookup_edit_from_text(&text, page, x_pt, y_pt)?;
    let rel_file = normalize_to_project_rel(&hit.file, project_root);
    Some(SynctexHit {
        file: rel_file,
        line: hit.line,
    })
}

/// Core parser separated for unit testing.
pub fn lookup_edit_from_text(
    text: &str,
    target_page: u32,
    x_pt: f64,
    y_pt: f64,
) -> Option<SynctexHit> {
    let mut inputs: HashMap<u32, String> = HashMap::new();
    let mut unit: f64 = 1.0;
    let mut mag: f64 = 1000.0;
    let mut x_offset: f64 = 0.0;
    let mut y_offset: f64 = 0.0;

    let mut in_content = false;
    let mut current_page: u32 = 0;
    let mut prev_x: f64 = 0.0;
    let mut prev_y: f64 = 0.0;
    let mut nodes: Vec<SynctexNode> = Vec::new();

    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if !in_content {
            if let Some(rest) = line.strip_prefix("Input:") {
                if let Some((tag_s, path_s)) = rest.split_once(':') {
                    if let Ok(tag) = tag_s.trim().parse::<u32>() {
                        inputs.insert(tag, path_s.trim().to_string());
                    }
                }
            } else if let Some(rest) = line.strip_prefix("Unit:") {
                if let Ok(v) = rest.trim().parse::<f64>() {
                    unit = v;
                }
            } else if let Some(rest) = line.strip_prefix("Magnification:") {
                if let Ok(v) = rest.trim().parse::<f64>() {
                    mag = v;
                }
            } else if let Some(rest) = line.strip_prefix("X Offset:") {
                if let Ok(v) = rest.trim().parse::<f64>() {
                    x_offset = v;
                }
            } else if let Some(rest) = line.strip_prefix("Y Offset:") {
                if let Ok(v) = rest.trim().parse::<f64>() {
                    y_offset = v;
                }
            } else if line == "Content:" {
                in_content = true;
            }
            continue;
        }

        if line.starts_with("Postamble:") || line.starts_with("Post scriptum:") {
            break;
        }

        if let Some(rest) = line.strip_prefix('{') {
            if let Ok(p) = rest.trim().parse::<u32>() {
                current_page = p;
                prev_x = 0.0;
                prev_y = 0.0;
            }
            continue;
        }
        if line.starts_with('}') {
            if current_page == target_page && !nodes.is_empty() {
                break;
            }
            current_page = 0;
            continue;
        }

        if current_page != target_page {
            continue;
        }

        let first = match line.as_bytes().first() {
            Some(b) => *b as char,
            None => continue,
        };

        let is_leaf = matches!(first, 'h' | 'v' | 'x' | 'k' | 'g' | '$');
        let is_box = matches!(first, '(' | '[');
        if !is_leaf && !is_box {
            continue;
        }

        if let Some(mut node) = parse_record(&line[1..], prev_x, prev_y, is_leaf) {
            prev_x = node.x;
            prev_y = node.y;
            if node.line > 0 && inputs.contains_key(&node.tag) {
                // Convert SyncTeX units to PDF big points (bp)
                // Standard: sp * (unit * mag / 1000) / (65536 * 72.27 / 72)
                let scale = (unit * mag / 1000.0) / 65781.76;
                node.x = (node.x + x_offset) * scale;
                node.y = (node.y + y_offset) * scale;
                node.w *= scale;
                node.h *= scale;
                node.d *= scale;
                nodes.push(node);
            }
        }
    }

    if nodes.is_empty() {
        return None;
    }

    // 1. Prefer leaf/smallest node whose bounding box contains (x_pt, y_pt)
    let mut best_inside: Option<(&SynctexNode, f64, bool)> = None;
    for n in &nodes {
        let top = n.y - n.h.max(0.0);
        let bottom = n.y + n.d.max(0.0);
        let left = n.x;
        let right = n.x + n.w.max(0.0);
        if x_pt >= left - 4.0 && x_pt <= right + 4.0 && y_pt >= top - 4.0 && y_pt <= bottom + 4.0 {
            let area = (right - left).max(1.0) * (bottom - top).max(1.0);
            let better = match best_inside {
                None => true,
                Some((_, best_area, best_leaf)) => {
                    (n.is_leaf && !best_leaf) || (n.is_leaf == best_leaf && area < best_area)
                }
            };
            if better {
                best_inside = Some((n, area, n.is_leaf));
            }
        }
    }

    let chosen = if let Some((n, _, _)) = best_inside {
        n
    } else {
        // 2. Otherwise choose the nearest node (preferring vertical proximity slightly)
        nodes.iter().min_by(|a, b| {
            let da = node_dist_sq(a, x_pt, y_pt);
            let db = node_dist_sq(b, x_pt, y_pt);
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        })?
    };

    let file = inputs.get(&chosen.tag)?.clone();
    Some(SynctexHit {
        file,
        line: chosen.line,
    })
}

fn node_dist_sq(n: &SynctexNode, x_pt: f64, y_pt: f64) -> f64 {
    let cx = n.x + n.w.max(0.0) * 0.5;
    let cy = n.y - n.h.max(0.0) * 0.5 + n.d.max(0.0) * 0.5;
    let dx = cx - x_pt;
    let dy = (cy - y_pt) * 2.0; // bias toward same line/row
    dx * dx + dy * dy
}

fn parse_record(rest: &str, prev_x: f64, prev_y: f64, is_leaf: bool) -> Option<SynctexNode> {
    let mut parts = rest.split(':');
    let link = parts.next()?;
    let coords = parts.next()?;
    let dims = parts.next();

    let mut link_parts = link.split(',');
    let tag = link_parts.next()?.parse::<u32>().ok()?;
    let line = link_parts.next()?.parse::<u32>().ok()?;

    let (x_s, y_s) = coords.split_once(',')?;
    let x = if x_s == "=" {
        prev_x
    } else {
        x_s.parse::<f64>().ok()?
    };
    let y = if y_s == "=" {
        prev_y
    } else {
        y_s.parse::<f64>().ok()?
    };

    let (mut w, mut h, mut d) = (0.0, 0.0, 0.0);
    if let Some(ds) = dims {
        let mut dp = ds.split(',');
        if let Some(ws) = dp.next() {
            w = ws.parse::<f64>().unwrap_or(0.0);
        }
        if let Some(hs) = dp.next() {
            h = hs.parse::<f64>().unwrap_or(0.0);
        }
        if let Some(dds) = dp.next() {
            d = dds.parse::<f64>().unwrap_or(0.0);
        }
    }

    Some(SynctexNode {
        tag,
        line,
        x,
        y,
        w,
        h,
        d,
        is_leaf,
    })
}

fn normalize_to_project_rel(raw_file: &str, project_root: &Path) -> String {
    let path = Path::new(raw_file);
    if path.is_absolute() {
        let root_canon =
            fs::canonicalize(project_root).unwrap_or_else(|_| project_root.to_path_buf());
        let file_canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if let Ok(rel) = file_canon.strip_prefix(&root_canon) {
            return rel.to_string_lossy().replace('\\', "/");
        }
    }
    raw_file
        .strip_prefix("./")
        .unwrap_or(raw_file)
        .replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    const SAMPLE_SYNCTEX: &str = "\
SyncTeX Version:1
Input:1:/tmp/proj/./main.tex
Input:2:/tmp/proj/sections/intro.tex
Output:main.pdf
Magnification:1000
Unit:1
X Offset:0
Y Offset:0
Content:
{1
[1,1:0,0:30000000,40000000,0
h1,12:4736286,6578176:15000000,786432,196608
x1,12:6000000,6578176
h2,25:4736286,19734528:15000000,786432,196608
]
}
Postamble:
";

    #[test]
    fn parses_synctex_hit_by_coordinates() {
        // y=100pt => 6578176 sp, x=100pt => 6578176 sp -> hits main.tex line 12
        let hit1 = lookup_edit_from_text(SAMPLE_SYNCTEX, 1, 100.0, 100.0).unwrap();
        assert_eq!(hit1.line, 12);
        assert!(hit1.file.ends_with("main.tex"));

        // y=300pt => 19734528 sp -> hits intro.tex line 25
        let hit2 = lookup_edit_from_text(SAMPLE_SYNCTEX, 1, 100.0, 300.0).unwrap();
        assert_eq!(hit2.line, 25);
        assert!(hit2.file.ends_with("intro.tex"));
    }

    #[test]
    fn reads_gzipped_synctex_file() {
        let dir =
            std::env::temp_dir().join(format!("open_latex_synctex_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let gz_path = dir.join("main.synctex.gz");
        let f = File::create(&gz_path).unwrap();
        let mut enc = GzEncoder::new(f, Compression::default());
        enc.write_all(SAMPLE_SYNCTEX.as_bytes()).unwrap();
        enc.finish().unwrap();

        let hit = lookup_edit(&gz_path, &dir, 1, 100.0, 300.0).unwrap();
        assert_eq!(hit.line, 25);
        let _ = fs::remove_dir_all(&dir);
    }
}
