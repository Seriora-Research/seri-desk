use serde_json::Value;

/// Pure fault-isolated tracker for OpenAI Responses API refusal events.
///
/// Precedence matches `seri-agent`'s `refusal.ts` exactly:
/// `item_parts > done > completed_parts > deltas`.
/// Malformed JSON is swallowed silently so parser errors never fabricate refusals.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RefusalTracker {
    deltas: String,
    saw_delta: bool,
    done: Option<String>,
    item_parts: Vec<String>,
    saw_item: bool,
    completed_parts: Vec<String>,
    saw_completed: bool,
}

impl RefusalTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn observe_sse_data(&mut self, raw_data: &str) {
        let payload = raw_data.trim();
        if payload.is_empty() || payload == "[DONE]" {
            return;
        }
        let Ok(value) = serde_json::from_str::<Value>(payload) else {
            return;
        };
        self.observe_event(&value);
    }

    pub fn observe_event(&mut self, event: &Value) {
        let Some(obj) = event.as_object() else {
            return;
        };
        let Some(event_type) = obj.get("type").and_then(Value::as_str) else {
            return;
        };

        match event_type {
            "response.refusal.delta" => {
                if let Some(delta) = obj.get("delta").and_then(Value::as_str) {
                    self.saw_delta = true;
                    self.deltas.push_str(delta);
                }
            }
            "response.refusal.done" => {
                if let Some(refusal) = obj.get("refusal").and_then(Value::as_str) {
                    self.done = Some(refusal.to_string());
                }
            }
            "response.content_part.added" => {
                let Some(refusal) = obj.get("part").and_then(refusal_field) else {
                    return;
                };
                if refusal.trim().is_empty() || self.done.is_some() {
                    return;
                }
                self.done = Some(refusal.to_string());
            }
            "response.content_part.done" => {
                let Some(refusal) = obj.get("part").and_then(refusal_field) else {
                    return;
                };
                if self.done.is_some() {
                    return;
                }
                self.done = Some(refusal.to_string());
            }
            "response.output_item.done" => {
                let Some(item) = obj.get("item").and_then(Value::as_object) else {
                    return;
                };
                if item.get("type").and_then(Value::as_str) != Some("message") {
                    return;
                }
                let Some((texts, saw)) = item.get("content").map(refusal_strings) else {
                    return;
                };
                if !saw {
                    return;
                }
                self.saw_item = true;
                self.item_parts.extend(texts);
            }
            "response.completed" | "response.incomplete" => {
                let Some(output) = obj
                    .get("response")
                    .and_then(Value::as_object)
                    .and_then(|resp| resp.get("output"))
                    .and_then(Value::as_array)
                else {
                    return;
                };
                let mut texts = Vec::new();
                let mut saw = false;
                for item in output {
                    let Some(item_obj) = item.as_object() else {
                        continue;
                    };
                    if item_obj.get("type").and_then(Value::as_str) != Some("message") {
                        continue;
                    }
                    let Some((found_texts, found_saw)) =
                        item_obj.get("content").map(refusal_strings)
                    else {
                        continue;
                    };
                    if found_saw {
                        saw = true;
                        texts.extend(found_texts);
                    }
                }
                if saw {
                    self.saw_completed = true;
                    self.completed_parts = texts;
                }
            }
            _ => {}
        }
    }

    pub fn finish(&self) -> Option<String> {
        if !self.item_parts.is_empty() {
            return Some(self.item_parts.join("\n"));
        }
        if let Some(done) = self
            .done
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            return Some(done.to_string());
        }
        if !self.completed_parts.is_empty() {
            return Some(self.completed_parts.join("\n"));
        }
        let deltas = self.deltas.trim();
        if !deltas.is_empty() {
            return Some(deltas.to_string());
        }
        if self.saw_item || self.done.is_some() || self.saw_completed || self.saw_delta {
            return Some(String::new());
        }
        None
    }
}

fn refusal_field(part: &Value) -> Option<&str> {
    let obj = part.as_object()?;
    if obj.get("type").and_then(Value::as_str) != Some("refusal") {
        return None;
    }
    obj.get("refusal").and_then(Value::as_str)
}

fn refusal_strings(content: &Value) -> (Vec<String>, bool) {
    let Some(parts) = content.as_array() else {
        return (Vec::new(), false);
    };
    let mut texts = Vec::new();
    let mut saw = false;
    for part in parts {
        let Some(refusal) = refusal_field(part) else {
            continue;
        };
        saw = true;
        let trimmed = refusal.trim();
        if !trimmed.is_empty() {
            texts.push(trimmed.to_string());
        }
    }
    (texts, saw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precedence_prefers_item_parts_over_done_over_completed_over_deltas() {
        let mut all = RefusalTracker::new();
        all.observe_sse_data(r#"{"type":"response.refusal.delta","delta":"delta text"}"#);
        all.observe_sse_data(r#"{"type":"response.refusal.done","refusal":"done text"}"#);
        all.observe_sse_data(
            r#"{"type":"response.completed","response":{"output":[{"type":"message","content":[{"type":"refusal","refusal":"completed text"}]}]}}"#,
        );
        all.observe_sse_data(
            r#"{"type":"response.output_item.done","item":{"type":"message","content":[{"type":"refusal","refusal":"item text"}]}}"#,
        );
        assert_eq!(all.finish().as_deref(), Some("item text"));

        let mut done_beats_completed = RefusalTracker::new();
        done_beats_completed.observe_sse_data(r#"{"type":"response.refusal.delta","delta":"d"}"#);
        done_beats_completed
            .observe_sse_data(r#"{"type":"response.refusal.done","refusal":"done text"}"#);
        done_beats_completed.observe_sse_data(
            r#"{"type":"response.completed","response":{"output":[{"type":"message","content":[{"type":"refusal","refusal":"completed text"}]}]}}"#,
        );
        assert_eq!(done_beats_completed.finish().as_deref(), Some("done text"));

        let mut completed_beats_deltas = RefusalTracker::new();
        completed_beats_deltas
            .observe_sse_data(r#"{"type":"response.refusal.delta","delta":"partial"}"#);
        completed_beats_deltas.observe_sse_data(
            r#"{"type":"response.incomplete","response":{"output":[{"type":"message","content":[{"type":"refusal","refusal":"completed text"}]}]}}"#,
        );
        assert_eq!(
            completed_beats_deltas.finish().as_deref(),
            Some("completed text")
        );

        let mut deltas_only = RefusalTracker::new();
        deltas_only.observe_sse_data(r#"{"type":"response.refusal.delta","delta":"I cannot "}"#);
        deltas_only.observe_sse_data(r#"{"type":"response.refusal.delta","delta":"help."}"#);
        assert_eq!(deltas_only.finish().as_deref(), Some("I cannot help."));
    }

    #[test]
    fn empty_content_part_added_does_not_claim_refusal_but_empty_part_done_does() {
        let mut added_only = RefusalTracker::new();
        added_only.observe_sse_data(
            r#"{"type":"response.content_part.added","part":{"type":"refusal","refusal":""}}"#,
        );
        assert_eq!(added_only.finish(), None);

        let mut done_empty = RefusalTracker::new();
        done_empty.observe_sse_data(
            r#"{"type":"response.content_part.done","part":{"type":"refusal","refusal":""}}"#,
        );
        assert_eq!(done_empty.finish().as_deref(), Some(""));
    }

    #[test]
    fn malformed_json_and_non_refusal_events_are_ignored_silently() {
        let mut tracker = RefusalTracker::new();
        tracker.observe_sse_data("{not valid json");
        tracker.observe_sse_data("[DONE]");
        tracker.observe_sse_data("");
        tracker.observe_sse_data(r#"{"type":"response.output_text.delta","delta":"hello"}"#);
        assert_eq!(tracker.finish(), None);

        tracker.observe_sse_data(r#"{"type":"response.refusal.delta","delta":"nope"}"#);
        tracker.observe_sse_data("{corrupt trailing frame");
        assert_eq!(tracker.finish().as_deref(), Some("nope"));
    }
}
