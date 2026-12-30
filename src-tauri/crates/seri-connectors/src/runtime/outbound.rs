use std::sync::Arc;
use std::time::{Duration, Instant};

use seri_storage::redact::redact_outbound_egress;
use tokio_util::sync::CancellationToken;

use crate::error::ConnectorError;
use crate::traits::{
    ChannelAdapter, ChannelFormattingProfile, ChannelSession, ConnectorContext, OutboundMessage,
    OutboundTarget, SentMessageReceipt,
};

const DEFAULT_MAX_CHUNK_CHARS: usize = 3_900;

/// Splits text into chunks <= `max_chars` (by Unicode scalar count) while preserving fenced
/// code blocks across chunk boundaries (closing ``` at chunk end and reopening ```lang in next).
pub fn split_markdown_chunks(text: &str, max_chars: usize) -> Vec<String> {
    let limit = max_chars.max(256);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.chars().count() <= limit {
        return vec![trimmed.to_string()];
    }

    let mut chunks: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut current_chars = 0usize;
    let mut active_fence: Option<String> = None;

    for raw_line in trimmed.split('\n') {
        let line = raw_line;
        let line_trimmed = line.trim_start();
        let fence_toggle = line_trimmed
            .strip_prefix("```")
            .map(|rest| rest.trim().to_string());

        let reserve_close = if active_fence.is_some() { 5 } else { 0 };
        let needed = line.chars().count() + usize::from(!current.is_empty()) + reserve_close;

        if !current.is_empty() && current_chars + needed > limit {
            if active_fence.is_some() {
                current.push_str("\n```");
            }
            chunks.push(current);
            current = String::new();
            current_chars = 0;
            if let Some(lang) = &active_fence {
                let reopen = if lang.is_empty() {
                    "```".to_string()
                } else {
                    format!("```{lang}")
                };
                current_chars = reopen.chars().count();
                current.push_str(&reopen);
            }
        }

        // If a single line itself exceeds limit, hard-slice it on char boundaries.
        if line.chars().count() + reserve_close > limit {
            let mut slice_buf = String::new();
            let mut slice_len = 0usize;
            let hard_cap = limit.saturating_sub(reserve_close + 8).max(64);
            for ch in line.chars() {
                if slice_len >= hard_cap {
                    if !current.is_empty() {
                        current.push('\n');
                    }
                    current.push_str(&slice_buf);
                    if active_fence.is_some() {
                        current.push_str("\n```");
                    }
                    chunks.push(current);
                    current = String::new();
                    current_chars = 0;
                    if let Some(lang) = &active_fence {
                        let reopen = format!("```{lang}");
                        current_chars = reopen.chars().count();
                        current.push_str(&reopen);
                    }
                    slice_buf.clear();
                    slice_len = 0;
                }
                slice_buf.push(ch);
                slice_len += 1;
            }
            if !slice_buf.is_empty() {
                if !current.is_empty() {
                    current.push('\n');
                    current_chars += 1;
                }
                current.push_str(&slice_buf);
                current_chars += slice_len;
            }
        } else {
            if !current.is_empty() {
                current.push('\n');
                current_chars += 1;
            }
            current.push_str(line);
            current_chars += line.chars().count();
        }

        if let Some(lang) = fence_toggle {
            if active_fence.is_some() {
                active_fence = None;
            } else {
                active_fence = Some(lang);
            }
        }
    }

    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

/// Scrubs outbound text through `seri-storage`'s mandatory Outbound DLP redactor.
pub fn sanitize_outbound_text(text: &str, known_literals: &[String]) -> String {
    redact_outbound_egress(text, known_literals).text
}

/// Deterministic post-run delivery helper for any connector implementing `ChannelAdapter`.
/// Applies mandatory Outbound DLP, splits text according to the adapter's formatting profile,
/// and sends each chunk via `ChannelAdapter::send_proactive`.
pub async fn deliver_proactive_message(
    adapter: &dyn ChannelAdapter,
    ctx: &ConnectorContext,
    target: &OutboundTarget,
    text: &str,
    known_literals: &[String],
    cancel: CancellationToken,
) -> Result<Vec<SentMessageReceipt>, ConnectorError> {
    let sanitized = sanitize_outbound_text(text, known_literals);
    let profile = adapter.formatting_profile();
    let max_chars = if profile.max_message_chars == 0 {
        DEFAULT_MAX_CHUNK_CHARS
    } else {
        profile.max_message_chars
    };
    let chunks = split_markdown_chunks(&sanitized, max_chars);
    if chunks.is_empty() {
        return Ok(Vec::new());
    }
    let mut receipts = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        let receipt = adapter
            .send_proactive(ctx, target, OutboundMessage::plain(chunk), cancel.clone())
            .await?;
        receipts.push(receipt);
    }
    Ok(receipts)
}

/// Rate-limit-safe streaming reply sink for bidirectional chat channels.
/// Coalesces text deltas into periodic message edits when supported, applies mandatory Outbound DLP,
/// and falls back cleanly to chunked final delivery.
pub struct OutboundReplySink {
    session: Arc<dyn ChannelSession>,
    target: OutboundTarget,
    profile: ChannelFormattingProfile,
    known_literals: Vec<String>,
    buffer: String,
    draft_message_id: Option<String>,
    last_flush: Instant,
}

impl OutboundReplySink {
    pub fn new(
        session: Arc<dyn ChannelSession>,
        target: OutboundTarget,
        profile: ChannelFormattingProfile,
        known_literals: Vec<String>,
    ) -> Self {
        Self {
            session,
            target,
            profile,
            known_literals,
            buffer: String::new(),
            draft_message_id: None,
            last_flush: Instant::now()
                .checked_sub(Duration::from_secs(10))
                .unwrap_or_else(Instant::now),
        }
    }

    pub async fn push_delta(&mut self, delta: &str, cancel: &CancellationToken) {
        if delta.is_empty() {
            return;
        }
        self.buffer.push_str(delta);

        if !self.profile.supports_streaming_edits {
            return;
        }
        let min_interval = Duration::from_millis(self.profile.min_edit_interval_ms.max(800));
        if self.last_flush.elapsed() < min_interval {
            return;
        }

        let max_chars = self.profile.max_message_chars.min(DEFAULT_MAX_CHUNK_CHARS);
        if self.buffer.chars().count() > max_chars.saturating_sub(32) {
            return;
        }

        let sanitized = sanitize_outbound_text(&self.buffer, &self.known_literals);
        let preview = format!("{sanitized} ▍");
        if let Some(msg_id) = &self.draft_message_id {
            if self
                .session
                .edit_message(
                    &self.target,
                    msg_id,
                    OutboundMessage::plain(preview),
                    cancel.clone(),
                )
                .await
                .is_ok()
            {
                self.last_flush = Instant::now();
            }
        } else if let Ok(receipt) = self
            .session
            .send_message(
                &self.target,
                OutboundMessage::plain(preview),
                cancel.clone(),
            )
            .await
        {
            self.draft_message_id = Some(receipt.external_message_id);
            self.last_flush = Instant::now();
        }
    }

    pub async fn finalize_in_place(
        &mut self,
        fallback_final_text: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<Option<String>, ConnectorError> {
        let final_raw = if self.buffer.trim().is_empty() {
            fallback_final_text.unwrap_or("").to_string()
        } else {
            std::mem::take(&mut self.buffer)
        };
        let sanitized = sanitize_outbound_text(&final_raw, &self.known_literals);
        let max_chars = self.profile.max_message_chars.min(DEFAULT_MAX_CHUNK_CHARS);
        let chunks = split_markdown_chunks(&sanitized, max_chars);
        if chunks.is_empty() {
            return Ok(self.draft_message_id.take());
        }

        let mut last_id = self.draft_message_id.take();
        for (idx, chunk) in chunks.into_iter().enumerate() {
            if idx == 0 {
                if let Some(draft_id) = &last_id {
                    if self
                        .session
                        .edit_message(
                            &self.target,
                            draft_id,
                            OutboundMessage::plain(chunk.clone()),
                            cancel.clone(),
                        )
                        .await
                        .is_ok()
                    {
                        continue;
                    }
                }
            }
            let receipt = self
                .session
                .send_message(&self.target, OutboundMessage::plain(chunk), cancel.clone())
                .await?;
            last_id = Some(receipt.external_message_id);
        }
        Ok(last_id)
    }

    pub async fn finalize(
        mut self,
        fallback_final_text: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<Option<String>, ConnectorError> {
        self.finalize_in_place(fallback_final_text, cancel).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_markdown_chunks_closes_and_reopens_fenced_code_blocks() {
        let mut body = String::from("```rust\n");
        for i in 0..40 {
            body.push_str(&format!("let line_{i} = \"hello world from seri\";\n"));
        }
        body.push_str("```");

        let chunks = split_markdown_chunks(&body, 300);
        assert!(chunks.len() >= 3);
        for chunk in &chunks {
            assert!(chunk.chars().count() <= 320);
            let fence_count = chunk.matches("```").count();
            assert_eq!(
                fence_count % 2,
                0,
                "unbalanced code fence in chunk: {chunk}"
            );
        }
        assert!(chunks[1].starts_with("```rust"));
    }

    #[test]
    fn sanitize_outbound_text_redacts_secrets_and_known_literals() {
        let literal = "my_private_connector_secret_42".to_string();
        let text = format!(
            "Here is {} and {literal}",
            concat!("lin_api_", "abcdefghijklmnopqrstuvwxyz123456")
        );
        let scrubbed = sanitize_outbound_text(&text, std::slice::from_ref(&literal));
        assert!(!scrubbed.contains("abcdefghijklmnopqrstuvwxyz"));
        assert!(!scrubbed.contains("my_private_connector_secret_42"));
        assert!(scrubbed.contains("[redacted:linear-token:"));
        assert!(scrubbed.contains("[redacted:known-secret]"));
    }
}
