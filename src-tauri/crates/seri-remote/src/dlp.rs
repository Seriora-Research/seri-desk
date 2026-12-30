use serde_json::Value;
use seri_storage::redact::redact_outbound_json;

/// Applies Seri's single outbound DLP primitive (`redact_outbound_json`) before sending
/// any RPC payload or live streaming event to a paired remote companion device.
pub fn sanitize_remote_json(value: &mut Value, known_secrets: &[String]) {
    let (sanitized, counts) = redact_outbound_json(value, known_secrets);
    if !counts.is_empty() {
        *value = sanitized;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sanitize_remote_json_redacts_pattern_and_known_secrets_recursively() {
        let mut payload = json!({
            "event": {
                "type": "text-delta",
                "text": "token is sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789 and custom-secret-val-999999"
            },
            "nested": ["ghp_123456789012345678901234567890123456"]
        });
        let known = vec!["custom-secret-val-999999".to_string()];
        sanitize_remote_json(&mut payload, &known);
        let text = payload["event"]["text"].as_str().unwrap();
        assert!(!text.contains("sk-ant-api03-"));
        assert!(!text.contains("custom-secret-val-999999"));
        assert!(!payload["nested"][0].as_str().unwrap().contains("ghp_"));
    }
}
