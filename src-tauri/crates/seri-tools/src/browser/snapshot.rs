use std::collections::{HashMap, HashSet};

use serde_json::Value;

const INTERACTIVE_ROLES: &[&str] = &[
    "button",
    "link",
    "textbox",
    "searchbox",
    "combobox",
    "checkbox",
    "radio",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "tab",
    "switch",
    "option",
    "slider",
    "spinbutton",
    "listbox",
];

const LANDMARK_OR_TEXT_ROLES: &[&str] = &[
    "heading",
    "main",
    "navigation",
    "banner",
    "contentinfo",
    "region",
    "dialog",
    "alertdialog",
    "alert",
    "status",
    "form",
    "article",
    "table",
    "row",
    "cell",
    "listitem",
    "StaticText",
    "statictext",
    "paragraph",
    "img",
];

#[derive(Debug)]
struct ParsedAxNode {
    ignored: bool,
    role: String,
    name: String,
    value: Option<String>,
    placeholder: Option<String>,
    flags: Vec<&'static str>,
    backend_dom_node_id: Option<i64>,
    child_ids: Vec<String>,
}

fn extract_ax_properties(raw: &Value) -> (Option<String>, Vec<&'static str>) {
    let mut placeholder: Option<String> = None;
    let mut flags: Vec<&'static str> = Vec::new();
    let Some(props) = raw.get("properties").and_then(Value::as_array) else {
        return (placeholder, flags);
    };
    for prop in props {
        let Some(prop_name) = prop.get("name").and_then(Value::as_str) else {
            continue;
        };
        let prop_val = prop.get("value");
        match prop_name {
            "placeholder" => {
                let s = ax_str(prop_val);
                if !s.is_empty() {
                    placeholder = Some(s);
                }
            }
            "checked" => {
                let s = ax_str(prop_val);
                if s == "true" {
                    flags.push("checked");
                } else if s == "mixed" {
                    flags.push("mixed");
                }
            }
            "selected" if ax_str(prop_val) == "true" => {
                flags.push("selected");
            }
            "expanded" if ax_str(prop_val) == "true" => {
                flags.push("expanded");
            }
            "disabled" if ax_str(prop_val) == "true" => {
                flags.push("disabled");
            }
            "required" if ax_str(prop_val) == "true" => {
                flags.push("required");
            }
            "focused" if ax_str(prop_val) == "true" => {
                flags.push("focused");
            }
            _ => {}
        }
    }
    (placeholder, flags)
}

fn ax_str(val: Option<&Value>) -> String {
    let Some(v) = val else {
        return String::new();
    };
    if let Some(s) = v.as_str() {
        return s.trim().to_string();
    }
    if let Some(s) = v.get("value").and_then(Value::as_str) {
        return s.trim().to_string();
    }
    if let Some(n) = v.get("value").and_then(Value::as_i64) {
        return n.to_string();
    }
    if let Some(b) = v.get("value").and_then(Value::as_bool) {
        return b.to_string();
    }
    String::new()
}

fn compact_inline(text: &str, max_chars: usize) -> String {
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        return collapsed;
    }
    let truncated: String = collapsed
        .chars()
        .take(max_chars.saturating_sub(1))
        .collect();
    format!("{truncated}…")
}

/// Converts CDP `Accessibility.getFullAXTree` `nodes` into a compact, token-bounded text tree
/// with sequential short refs (`[e1]`, `[e2]`, ...) mapped to `backendDOMNodeId`.
pub fn build_ax_snapshot(
    ax_nodes: &[Value],
    max_chars: usize,
) -> (String, HashMap<String, i64>, usize, bool) {
    let mut by_id: HashMap<String, ParsedAxNode> = HashMap::with_capacity(ax_nodes.len());
    let mut all_child_ids: HashSet<String> = HashSet::new();
    let mut order: Vec<String> = Vec::with_capacity(ax_nodes.len());

    for raw in ax_nodes {
        let Some(node_id) = raw.get("nodeId").and_then(Value::as_str) else {
            continue;
        };
        let ignored = raw.get("ignored").and_then(Value::as_bool).unwrap_or(false);
        let role = ax_str(raw.get("role"));
        let name = ax_str(raw.get("name"));
        let value = {
            let v = ax_str(raw.get("value"));
            (!v.is_empty()).then_some(v)
        };
        let (placeholder, flags) = extract_ax_properties(raw);
        let backend_dom_node_id = raw.get("backendDOMNodeId").and_then(Value::as_i64);
        let child_ids: Vec<String> = raw
            .get("childIds")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        for cid in &child_ids {
            all_child_ids.insert(cid.clone());
        }
        order.push(node_id.to_string());
        by_id.insert(
            node_id.to_string(),
            ParsedAxNode {
                ignored,
                role,
                name,
                value,
                placeholder,
                flags,
                backend_dom_node_id,
                child_ids,
            },
        );
    }

    let roots: Vec<String> = order
        .iter()
        .filter(|id| !all_child_ids.contains(*id))
        .cloned()
        .collect();

    struct AxWalkState<'a> {
        by_id: &'a HashMap<String, ParsedAxNode>,
        visited: HashSet<String>,
        lines: Vec<String>,
        ref_map: HashMap<String, i64>,
        next_ref: usize,
        total_chars: usize,
        max_chars: usize,
        truncated: bool,
    }

    impl AxWalkState<'_> {
        fn visit(&mut self, node_id: &str, depth: usize) {
            if self.truncated || !self.visited.insert(node_id.to_string()) {
                return;
            }
            let Some(node) = self.by_id.get(node_id) else {
                return;
            };

            let role_lower = node.role.to_ascii_lowercase();
            let is_interactive = !node.ignored
                && node.backend_dom_node_id.is_some()
                && INTERACTIVE_ROLES.contains(&role_lower.as_str());
            let is_meaningful = !node.ignored
                && (!node.name.is_empty()
                    || node.value.is_some()
                    || (is_interactive && node.placeholder.is_some()))
                && (is_interactive
                    || LANDMARK_OR_TEXT_ROLES
                        .iter()
                        .any(|r| r.eq_ignore_ascii_case(&node.role)));

            let next_depth = if is_meaningful {
                let indent = "  ".repeat(depth.min(6));
                let ref_tag = if is_interactive {
                    let id = format!("e{}", self.next_ref);
                    self.next_ref += 1;
                    if let Some(backend_id) = node.backend_dom_node_id {
                        self.ref_map.insert(id.clone(), backend_id);
                    }
                    format!("[{id}] ")
                } else {
                    String::new()
                };

                let name_part = if node.name.is_empty() {
                    String::new()
                } else {
                    format!(" \"{}\"", compact_inline(&node.name, 140))
                };
                let val_part = match &node.value {
                    Some(v) if v != &node.name => format!(" value=\"{}\"", compact_inline(v, 80)),
                    _ => String::new(),
                };
                let placeholder_part = match &node.placeholder {
                    Some(p) if p != &node.name && node.value.is_none() => {
                        format!(" placeholder=\"{}\"", compact_inline(p, 60))
                    }
                    _ => String::new(),
                };
                let flags_part = if node.flags.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", node.flags.join(", "))
                };
                let line = format!(
                    "{indent}{ref_tag}{}{name_part}{val_part}{placeholder_part}{flags_part}",
                    node.role
                );
                let line_len = line.len() + 1;
                if self.total_chars + line_len > self.max_chars {
                    self.truncated = true;
                    return;
                }
                self.total_chars += line_len;
                self.lines.push(line);
                depth + 1
            } else {
                depth
            };

            // Avoid emitting redundant StaticText child that just repeats a button/link/heading name.
            let skip_duplicate_static_text =
                is_meaningful && !node.name.is_empty() && role_lower != "statictext";

            for child_id in &node.child_ids {
                if skip_duplicate_static_text {
                    if let Some(child) = self.by_id.get(child_id) {
                        if child.role.eq_ignore_ascii_case("StaticText")
                            && child.name.trim() == node.name.trim()
                        {
                            continue;
                        }
                    }
                }
                self.visit(child_id, next_depth);
                if self.truncated {
                    return;
                }
            }
        }
    }

    let mut state = AxWalkState {
        by_id: &by_id,
        visited: HashSet::new(),
        lines: Vec::new(),
        ref_map: HashMap::new(),
        next_ref: 1,
        total_chars: 0,
        max_chars,
        truncated: false,
    };

    for root_id in roots {
        state.visit(&root_id, 0);
        if state.truncated {
            break;
        }
    }

    if state.truncated {
        state
            .lines
            .push("[snapshot truncated to fit context budget]".to_string());
    }

    let element_count = state.ref_map.len();
    let tree = if state.lines.is_empty() {
        "(empty accessibility tree)".to_string()
    } else {
        state.lines.join("\n")
    };
    (tree, state.ref_map, element_count, state.truncated)
}
