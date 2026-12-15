use super::theme::{SYN_AMP, SYN_BRACE, SYN_CMD, SYN_COMMENT, SYN_MATH, TEXT_PRIMARY};

/// Tokenize a single LaTeX line into contiguous byte ranges `(start, end, rgb_hex)`.
pub(super) fn tokenize_latex_line(line: &str) -> Vec<(usize, usize, u32)> {
    if line.is_empty() {
        return Vec::new();
    }
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut in_math = false;

    while i < len {
        let b = bytes[i];
        // Comment to end of line
        if b == b'%' {
            out.push((i, len, SYN_COMMENT));
            break;
        }
        // Control sequence / escaped char
        if b == b'\\' {
            let start = i;
            i += 1;
            if i < len {
                if bytes[i].is_ascii_alphabetic() {
                    while i < len && bytes[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    if i < len && bytes[i] == b'*' {
                        i += 1;
                    }
                } else {
                    let ch_len = line[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
                    i += ch_len;
                }
            }
            out.push((start, i, SYN_CMD));
            continue;
        }
        // Inline/display math delimiter
        if b == b'$' {
            let start = i;
            i += 1;
            if i < len && bytes[i] == b'$' {
                i += 1;
            }
            in_math = !in_math;
            out.push((start, i, SYN_MATH));
            continue;
        }
        // Braces and brackets
        if matches!(b, b'{' | b'}' | b'[' | b']') {
            out.push((i, i + 1, SYN_BRACE));
            i += 1;
            continue;
        }
        // Alignment tab / non-breaking space
        if matches!(b, b'&' | b'~') {
            out.push((i, i + 1, SYN_AMP));
            i += 1;
            continue;
        }
        // Plain text run (up to next special byte)
        let start = i;
        while i < len {
            let c = bytes[i];
            if matches!(
                c,
                b'%' | b'\\' | b'$' | b'{' | b'}' | b'[' | b']' | b'&' | b'~'
            ) {
                break;
            }
            let ch_len = line[i..]
                .chars()
                .next()
                .map(|ch| ch.len_utf8())
                .unwrap_or(1);
            i += ch_len;
        }
        let color = if in_math { SYN_MATH } else { TEXT_PRIMARY };
        out.push((start, i, color));
    }

    out
}
