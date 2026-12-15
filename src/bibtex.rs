use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BibEntry {
    pub key: String,
    pub entry_type: String,
    pub title: String,
    pub author: String,
    pub year: String,
}

/// Parse BibTeX `.bib` content into a list of [`BibEntry`] values.
///
/// Handles braced values (including nested braces), double-quoted values,
/// and bare values (such as `year = 2024`). Meta entries (`@comment`,
/// `@preamble`, `@string`) are skipped.
pub fn parse_bib(content: &str) -> Vec<BibEntry> {
    let mut entries = Vec::new();
    let bytes = content.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] != b'@' {
            i += 1;
            continue;
        }
        i += 1; // skip '@'

        // Read entry type
        let type_start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'-')
        {
            i += 1;
        }
        let entry_type = content[type_start..i].to_ascii_lowercase();
        if entry_type.is_empty() {
            continue;
        }

        // Skip whitespace before opening delimiter
        i = skip_ws(bytes, i);
        if i >= bytes.len() {
            break;
        }
        let close_delim = match bytes[i] {
            b'{' => b'}',
            b'(' => b')',
            _ => continue,
        };
        i += 1; // skip opening delimiter

        // Skip non-citation BibTeX directives
        if matches!(entry_type.as_str(), "comment" | "preamble" | "string") {
            i = skip_balanced(bytes, i, close_delim);
            continue;
        }

        // Read citation key up to ',' or closing delimiter
        i = skip_ws(bytes, i);
        let key_start = i;
        while i < bytes.len() && bytes[i] != b',' && bytes[i] != close_delim {
            i += 1;
        }
        let key = content[key_start..i].trim().to_string();

        if i < bytes.len() && bytes[i] == b',' {
            i += 1;
        }

        let mut title = String::new();
        let mut author = String::new();
        let mut year = String::new();

        // Parse fields until matching closing delimiter
        while i < bytes.len() {
            i = skip_ws(bytes, i);
            if i >= bytes.len() {
                break;
            }
            if bytes[i] == close_delim {
                i += 1;
                break;
            }
            if bytes[i] == b',' {
                i += 1;
                continue;
            }

            // Read field name
            let name_start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'-')
            {
                i += 1;
            }
            let field_name = content[name_start..i].to_ascii_lowercase();
            i = skip_ws(bytes, i);

            if i >= bytes.len() || bytes[i] != b'=' {
                // Malformed field; advance to next comma or closing delimiter
                while i < bytes.len() && bytes[i] != b',' && bytes[i] != close_delim {
                    i += 1;
                }
                continue;
            }
            i += 1; // skip '='
            i = skip_ws(bytes, i);

            let value = parse_field_value(content, &mut i, close_delim);
            let normalized = collapse_whitespace(&value);
            match field_name.as_str() {
                "title" => title = normalized,
                "author" => author = normalized,
                "year" => year = normalized,
                _ => {}
            }
        }

        if !key.is_empty() {
            entries.push(BibEntry {
                key,
                entry_type,
                title,
                author,
                year,
            });
        }
    }

    entries
}

/// Extract unique citation keys referenced via `\cite{...}`, `\citep{...}`,
/// and `\citet{...}` in LaTeX source, preserving first-seen order.
///
/// Commented lines starting with `%` are ignored, and optional bracket
/// arguments such as `\citep[see][p. 5]{a, b}` are supported.
pub fn extract_citations(tex: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut seen = HashSet::new();

    for line in tex.lines() {
        let code = strip_tex_comment(line);
        let bytes = code.as_bytes();
        let mut i = 0;

        while i < bytes.len() {
            if bytes[i] != b'\\' {
                i += 1;
                continue;
            }
            let cmd_start = i + 1;
            let mut j = cmd_start;
            while j < bytes.len() && bytes[j].is_ascii_alphabetic() {
                j += 1;
            }
            let cmd = &code[cmd_start..j];
            if !matches!(cmd, "cite" | "citep" | "citet") {
                i = j;
                continue;
            }

            // Skip optional whitespace and optional `[...]` arguments
            let mut k = skip_ws(bytes, j);
            while k < bytes.len() && bytes[k] == b'[' {
                k += 1;
                while k < bytes.len() && bytes[k] != b']' {
                    k += 1;
                }
                if k < bytes.len() {
                    k += 1;
                }
                k = skip_ws(bytes, k);
            }

            if k < bytes.len() && bytes[k] == b'{' {
                let inner_start = k + 1;
                let mut inner_end = inner_start;
                while inner_end < bytes.len() && bytes[inner_end] != b'}' {
                    inner_end += 1;
                }
                let inner = &code[inner_start..inner_end];
                for part in inner.split(',') {
                    let trimmed = part.trim();
                    if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
                        keys.push(trimmed.to_string());
                    }
                }
                i = if inner_end < bytes.len() {
                    inner_end + 1
                } else {
                    inner_end
                };
            } else {
                i = j;
            }
        }
    }

    keys
}

/// Return citation keys referenced in `tex` that do not appear in `entries`.
pub fn find_undefined_citations(tex: &str, entries: &[BibEntry]) -> Vec<String> {
    let defined: HashSet<&str> = entries.iter().map(|e| e.key.as_str()).collect();
    extract_citations(tex)
        .into_iter()
        .filter(|key| !defined.contains(key.as_str()))
        .collect()
}

fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn skip_balanced(bytes: &[u8], mut i: usize, close_delim: u8) -> usize {
    let open_delim = if close_delim == b'}' { b'{' } else { b'(' };
    let mut depth = 1usize;
    while i < bytes.len() && depth > 0 {
        let b = bytes[i];
        if b == open_delim {
            depth += 1;
        } else if b == close_delim {
            depth -= 1;
        }
        i += 1;
    }
    i
}

fn parse_field_value(content: &str, i: &mut usize, entry_close: u8) -> String {
    let bytes = content.as_bytes();
    if *i >= bytes.len() {
        return String::new();
    }

    match bytes[*i] {
        b'{' => {
            *i += 1;
            let start = *i;
            let mut depth = 1usize;
            while *i < bytes.len() && depth > 0 {
                match bytes[*i] {
                    b'\\' if *i + 1 < bytes.len() => *i += 2,
                    b'{' => {
                        depth += 1;
                        *i += 1;
                    }
                    b'}' => {
                        depth -= 1;
                        if depth > 0 {
                            *i += 1;
                        }
                    }
                    _ => *i += 1,
                }
            }
            let val = content[start..*i].to_string();
            if *i < bytes.len() && bytes[*i] == b'}' {
                *i += 1;
            }
            val
        }
        b'"' => {
            *i += 1;
            let start = *i;
            while *i < bytes.len() {
                match bytes[*i] {
                    b'\\' if *i + 1 < bytes.len() => *i += 2,
                    b'"' => break,
                    _ => *i += 1,
                }
            }
            let val = content[start..*i].to_string();
            if *i < bytes.len() && bytes[*i] == b'"' {
                *i += 1;
            }
            val
        }
        _ => {
            let start = *i;
            while *i < bytes.len() && bytes[*i] != b',' && bytes[*i] != entry_close {
                *i += 1;
            }
            content[start..*i].trim().to_string()
        }
    }
}

fn collapse_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_tex_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == b'%' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bib_entries_with_nested_braces_quotes_and_bare_values() {
        let bib = r#"
@comment{ignore this}
@string{conf = "NeurIPS"}

@Article{vaswani2017,
  author  = {Vaswani, Ashish and Shazeer, Noam},
  title   = {Attention Is {All} You
             Need},
  year    = 2017,
}

@inproceedings{devlin2019,
  title = "BERT: Pre-training of Deep Bidirectional Transformers",
  author = "Devlin, Jacob",
  year = {2019}
}
"#;
        let entries = parse_bib(bib);
        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries[0],
            BibEntry {
                key: "vaswani2017".to_string(),
                entry_type: "article".to_string(),
                title: "Attention Is {All} You Need".to_string(),
                author: "Vaswani, Ashish and Shazeer, Noam".to_string(),
                year: "2017".to_string(),
            }
        );
        assert_eq!(entries[1].key, "devlin2019");
        assert_eq!(entries[1].entry_type, "inproceedings");
        assert_eq!(entries[1].year, "2019");
    }

    #[test]
    fn extracts_citations_and_ignores_comments() {
        let tex = r#"
As shown in \cite{a, b} and \citep[see][p. 5]{c}.
% \cite{commented_out}
Also \citet{b, d} and escaped \% \cite{e}.
"#;
        let keys = extract_citations(tex);
        assert_eq!(keys, vec!["a", "b", "c", "d", "e"]);
    }

    #[test]
    fn finds_undefined_citations() {
        let bib = r#"
@article{known1, title={One}, author={A}, year={2020}}
@book{known2, title={Two}, author={B}, year={2021}}
"#;
        let entries = parse_bib(bib);
        let tex =
            r#"See \cite{known1, missing1} and \citep{known2} and \citet{missing2, missing1}."#;
        let missing = find_undefined_citations(tex, &entries);
        assert_eq!(missing, vec!["missing1", "missing2"]);
    }
}
