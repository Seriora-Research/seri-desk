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

const CLOSED_LIST_MAX_VISIBLE_OPTIONS: usize = 6;

fn is_pua_icon_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0xE000..=0xF8FF | 0xF0000..=0xFFFFD | 0x100000..=0x10FFFD
    )
}

fn strip_icon_glyphs(text: &str) -> String {
    text.chars()
        .map(|c| if is_pua_icon_char(c) { ' ' } else { c })
        .collect()
}

fn is_decorative_punctuation_only(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.is_empty()
        || (trimmed.chars().count() <= 2
            && trimmed
                .chars()
                .all(|c| !c.is_alphanumeric() && c != '$' && c != '€' && c != '¥' && c != '%'))
}

fn compact_inline(text: &str, max_chars: usize) -> String {
    let cleaned = strip_icon_glyphs(text);
    let collapsed: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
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
        let name = compact_inline(&ax_str(raw.get("name")), 160);
        let value = {
            let v = compact_inline(&ax_str(raw.get("value")), 100);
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
        fn push_line(&mut self, line: String) -> bool {
            let line_len = line.len() + 1;
            if self.total_chars + line_len > self.max_chars {
                self.truncated = true;
                return false;
            }
            self.total_chars += line_len;
            self.lines.push(line);
            true
        }

        fn visit(&mut self, node_id: &str, depth: usize, ancestor_label_lower: Option<&str>) {
            if self.truncated || !self.visited.insert(node_id.to_string()) {
                return;
            }
            let Some(node) = self.by_id.get(node_id) else {
                return;
            };

            let role_lower = node.role.to_ascii_lowercase();
            let is_static_text = role_lower == "statictext";
            if is_static_text {
                if is_decorative_punctuation_only(&node.name) {
                    return;
                }
                if let Some(anc) = ancestor_label_lower {
                    let needle = node.name.to_ascii_lowercase();
                    if !needle.is_empty() && anc.contains(&needle) {
                        return;
                    }
                }
            }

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

            let mut assigned_ref: Option<String> = None;
            let next_depth = if is_meaningful {
                let indent = "  ".repeat(depth.min(6));
                let ref_tag = if is_interactive {
                    let id = format!("e{}", self.next_ref);
                    self.next_ref += 1;
                    if let Some(backend_id) = node.backend_dom_node_id {
                        self.ref_map.insert(id.clone(), backend_id);
                    }
                    assigned_ref = Some(id.clone());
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
                if !self.push_line(line) {
                    return;
                }
                depth + 1
            } else {
                depth
            };

            let owned_label_lower = if is_meaningful && !node.name.is_empty() && !is_static_text {
                Some(node.name.to_ascii_lowercase())
            } else {
                None
            };
            let child_ancestor_label = owned_label_lower.as_deref().or(ancestor_label_lower);

            // Collapse long unexpanded native <select>/combobox option dumps while preserving
            // full option lists whenever the dropdown is expanded or focused.
            let is_closed_select = (role_lower == "combobox" || role_lower == "listbox")
                && !node.flags.contains(&"expanded")
                && !node.flags.contains(&"focused");
            if is_closed_select && node.child_ids.len() > CLOSED_LIST_MAX_VISIBLE_OPTIONS {
                let mut option_children: Vec<&String> = Vec::new();
                let mut other_children: Vec<&String> = Vec::new();
                for cid in &node.child_ids {
                    if let Some(child) = self.by_id.get(cid) {
                        if child.role.eq_ignore_ascii_case("option") {
                            option_children.push(cid);
                        } else {
                            other_children.push(cid);
                        }
                    }
                }
                if option_children.len() > CLOSED_LIST_MAX_VISIBLE_OPTIONS {
                    for cid in other_children {
                        self.visit(cid, next_depth, child_ancestor_label);
                        if self.truncated {
                            return;
                        }
                    }
                    let mut emitted = 0usize;
                    let mut omitted = 0usize;
                    for cid in option_children {
                        let is_selected = self
                            .by_id
                            .get(cid)
                            .is_some_and(|c| c.flags.contains(&"selected"));
                        if emitted < CLOSED_LIST_MAX_VISIBLE_OPTIONS || is_selected {
                            self.visit(cid, next_depth, child_ancestor_label);
                            if self.truncated {
                                return;
                            }
                            emitted += 1;
                        } else {
                            self.visited.insert(cid.clone());
                            omitted += 1;
                        }
                    }
                    if omitted > 0 {
                        let indent = "  ".repeat(next_depth.min(6));
                        let hint = match assigned_ref.as_deref() {
                            Some(r) => format!(
                                "{indent}... (+{omitted} more options; use browser_select on [{r}])"
                            ),
                            None => format!("{indent}... (+{omitted} more options)"),
                        };
                        let _ = self.push_line(hint);
                    }
                    return;
                }
            }

            for child_id in &node.child_ids {
                self.visit(child_id, next_depth, child_ancestor_label);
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
        state.visit(&root_id, 0, None);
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
