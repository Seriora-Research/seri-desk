use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum YamlValue {
    Scalar(String),
    List(Vec<String>),
}

impl YamlValue {
    pub(crate) fn as_non_empty_str(&self) -> Option<&str> {
        match self {
            Self::Scalar(value) => {
                let trimmed = value.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                }
            }
            Self::List(_) => None,
        }
    }

    pub(crate) fn as_bool(&self) -> Option<bool> {
        let value = self.as_non_empty_str()?;
        if value.eq_ignore_ascii_case("true") {
            Some(true)
        } else if value.eq_ignore_ascii_case("false") {
            Some(false)
        } else {
            None
        }
    }
}

pub(crate) fn strip_bom(raw: &str) -> &str {
    raw.strip_prefix('\u{feff}').unwrap_or(raw)
}

pub(crate) fn extract_frontmatter(raw: &str) -> Option<(&str, &str)> {
    let text = strip_bom(raw);
    let first_line_end = text.find('\n')?;
    let first_line = text[..first_line_end].trim_end_matches('\r');
    if first_line.trim_end_matches([' ', '\t']) != "---" {
        return None;
    }

    let rest = &text[first_line_end + 1..];
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        if bare.trim_end_matches([' ', '\t']) == "---" {
            let front = &rest[..offset];
            let body = &rest[offset + line.len()..];
            return Some((front, body));
        }
        offset += line.len();
    }

    let tail = &rest[offset..];
    if tail.trim_end_matches([' ', '\t', '\r']) == "---" {
        return Some((&rest[..offset], ""));
    }

    None
}

pub(crate) fn parse_yaml_mapping(front: &str) -> Result<HashMap<String, YamlValue>, String> {
    let mut map: HashMap<String, YamlValue> = HashMap::new();
    let mut active_list_key: Option<String> = None;

    for (line_idx, raw_line) in front.lines().enumerate() {
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        let is_indented = line.starts_with(' ') || line.starts_with('\t');
        if let Some(after_dash) = trimmed.strip_prefix('-') {
            if after_dash.is_empty() || after_dash.starts_with([' ', '\t']) {
                let Some(key) = active_list_key.as_ref() else {
                    return Err(format!(
                        "line {}: frontmatter must be a key-value mapping, not a list",
                        line_idx + 1
                    ));
                };
                let cleaned = unquote_yaml(after_dash.trim());
                if let Some(YamlValue::List(items)) = map.get_mut(key) {
                    if !cleaned.is_empty() {
                        items.push(cleaned);
                    }
                }
                continue;
            }
        }
        if is_indented {
            return Err(format!("line {}: unexpected indentation", line_idx + 1));
        }

        let Some((raw_key, raw_val)) = trimmed.split_once(':') else {
            return Err(format!("line {}: expected `key: value`", line_idx + 1));
        };
        let key = raw_key.trim().to_ascii_lowercase();
        if key.is_empty() {
            return Err(format!("line {}: empty key", line_idx + 1));
        }
        let val = raw_val.trim();

        if val.is_empty() {
            map.insert(key.clone(), YamlValue::List(Vec::new()));
            active_list_key = Some(key);
        } else if val.starts_with('[') && val.ends_with(']') {
            let inner = &val[1..val.len() - 1];
            let items = split_inline_yaml_list(inner);
            map.insert(key, YamlValue::List(items));
            active_list_key = None;
        } else {
            map.insert(key, YamlValue::Scalar(unquote_yaml(val)));
            active_list_key = None;
        }
    }

    Ok(map)
}

pub(crate) fn split_brace_aware_patterns(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut brace_depth = 0usize;

    for ch in raw.chars() {
        match ch {
            '{' => {
                brace_depth += 1;
                current.push(ch);
            }
            '}' => {
                brace_depth = brace_depth.saturating_sub(1);
                current.push(ch);
            }
            ',' if brace_depth == 0 => {
                let item = unquote_yaml(current.trim());
                if !item.is_empty() {
                    out.push(item);
                }
                current.clear();
            }
            _ => current.push(ch),
        }
    }

    let item = unquote_yaml(current.trim());
    if !item.is_empty() {
        out.push(item);
    }
    out
}

fn split_inline_yaml_list(inner: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut brace_depth = 0usize;
    let mut quote: Option<char> = None;

    for ch in inner.chars() {
        if let Some(q) = quote {
            current.push(ch);
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => {
                quote = Some(ch);
                current.push(ch);
            }
            '{' => {
                brace_depth += 1;
                current.push(ch);
            }
            '}' => {
                brace_depth = brace_depth.saturating_sub(1);
                current.push(ch);
            }
            ',' if brace_depth == 0 => {
                let item = unquote_yaml(current.trim());
                if !item.is_empty() {
                    out.push(item);
                }
                current.clear();
            }
            _ => current.push(ch),
        }
    }

    let item = unquote_yaml(current.trim());
    if !item.is_empty() {
        out.push(item);
    }
    out
}

pub(crate) fn unquote_yaml(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed[1..trimmed.len() - 1].to_string()
    } else {
        trimmed.to_string()
    }
}
