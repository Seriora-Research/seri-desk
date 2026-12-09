use std::collections::VecDeque;

pub const DEFAULT_MAX_TOOL_RESULT_UTF16: usize = 30_000;

pub fn omission_marker(omitted: usize) -> String {
    format!("\n[... omitted {omitted} chars ...]\n")
}

pub fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

pub fn cap_from_bounded_windows(
    head_source: &str,
    tail_source: &str,
    total_utf16_units: usize,
    max_utf16_units: usize,
) -> String {
    let half = max_utf16_units / 2;
    if half == 0 {
        return omission_marker(total_utf16_units);
    }

    let mut head_end_byte = 0;
    let mut head_utf16 = 0;
    for (byte_idx, ch) in head_source.char_indices() {
        let units = ch.len_utf16();
        if head_utf16 + units > half {
            break;
        }
        head_utf16 += units;
        head_end_byte = byte_idx + ch.len_utf8();
    }

    let mut tail_start_byte = tail_source.len();
    let mut tail_utf16 = 0;
    for (byte_idx, ch) in tail_source.char_indices().rev() {
        let units = ch.len_utf16();
        if tail_utf16 + units > half {
            break;
        }
        tail_utf16 += units;
        tail_start_byte = byte_idx;
    }

    let omitted = total_utf16_units.saturating_sub(head_utf16 + tail_utf16);
    let head = &head_source[..head_end_byte];
    let tail = &tail_source[tail_start_byte..];
    format!("{head}{}{tail}", omission_marker(omitted))
}

pub fn cap_head_tail(text: &str, max_utf16_units: usize) -> String {
    let total = utf16_len(text);
    if total <= max_utf16_units {
        return text.to_string();
    }
    cap_from_bounded_windows(text, text, total, max_utf16_units)
}

pub fn cap_tool_result(text: &str) -> String {
    cap_head_tail(text, DEFAULT_MAX_TOOL_RESULT_UTF16)
}

#[derive(Debug)]
pub struct BoundedHeadTailSink {
    max_utf16: usize,
    half: usize,
    total_utf16: usize,
    full: Option<String>,
    head: String,
    head_utf16: usize,
    head_done: bool,
    tail: VecDeque<char>,
    tail_utf16: usize,
    pending_utf8: Vec<u8>,
}

impl BoundedHeadTailSink {
    pub fn new(max_utf16: usize) -> Self {
        Self {
            max_utf16,
            half: max_utf16 / 2,
            total_utf16: 0,
            full: Some(String::new()),
            head: String::new(),
            head_utf16: 0,
            head_done: false,
            tail: VecDeque::new(),
            tail_utf16: 0,
            pending_utf8: Vec::new(),
        }
    }

    pub fn push_bytes(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }

        let mut combined;
        let slice = if self.pending_utf8.is_empty() {
            bytes
        } else {
            combined = std::mem::take(&mut self.pending_utf8);
            combined.extend_from_slice(bytes);
            combined.as_slice()
        };

        let mut cursor = slice;
        while !cursor.is_empty() {
            match std::str::from_utf8(cursor) {
                Ok(valid) => {
                    self.push_str(valid);
                    break;
                }
                Err(err) => {
                    let valid_up_to = err.valid_up_to();
                    if valid_up_to > 0 {
                        let valid = std::str::from_utf8(&cursor[..valid_up_to])
                            .expect("prefix up to valid_up_to is valid UTF-8");
                        self.push_str(valid);
                    }
                    match err.error_len() {
                        Some(invalid_len) => {
                            self.push_str("\u{FFFD}");
                            cursor = &cursor[valid_up_to + invalid_len..];
                        }
                        None => {
                            self.pending_utf8.extend_from_slice(&cursor[valid_up_to..]);
                            break;
                        }
                    }
                }
            }
        }
    }

    pub fn push_str(&mut self, text: &str) {
        for ch in text.chars() {
            let units = ch.len_utf16();
            self.total_utf16 = self.total_utf16.saturating_add(units);

            if self.total_utf16 <= self.max_utf16 {
                if let Some(full) = &mut self.full {
                    full.push(ch);
                }
            } else {
                self.full = None;
            }

            if !self.head_done {
                if self.head_utf16 + units <= self.half {
                    self.head.push(ch);
                    self.head_utf16 += units;
                } else {
                    self.head_done = true;
                }
            }

            if self.half > 0 {
                self.tail.push_back(ch);
                self.tail_utf16 += units;
                while self.tail_utf16 > self.half {
                    let Some(front) = self.tail.pop_front() else {
                        break;
                    };
                    self.tail_utf16 -= front.len_utf16();
                }
            }
        }
    }

    pub fn finish(mut self) -> String {
        if !self.pending_utf8.is_empty() {
            self.pending_utf8.clear();
            self.push_str("\u{FFFD}");
        }
        if let Some(full) = self.full {
            return full;
        }
        let tail: String = self.tail.into_iter().collect();
        cap_from_bounded_windows(&self.head, &tail, self.total_utf16, self.max_utf16)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_text_unchanged_when_within_utf16_limit() {
        let text = "hello café 🚀";
        assert_eq!(utf16_len(text), 13);
        assert_eq!(cap_head_tail(text, 13), text);
        assert_eq!(cap_head_tail(text, 100), text);
    }

    #[test]
    fn preserves_head_and_tail_without_splitting_multibyte_or_surrogate_pairs() {
        let text = "a🚀b🚀c";
        // UTF-16 lengths: 'a'(1) '🚀'(2) 'b'(1) '🚀'(2) 'c'(1) = 7
        assert_eq!(utf16_len(text), 7);

        // max = 4 => half = 2: head fits only 'a' (1+2=3 > 2), tail fits only 'c' (1+2=3 > 2).
        let capped = cap_head_tail(text, 4);
        assert_eq!(capped, "a\n[... omitted 5 chars ...]\nc");

        // max = 6 => half = 3: head fits "a🚀" (3), tail fits "🚀c" (3), omitted = 1 ('b').
        let capped_exact = cap_head_tail(text, 6);
        assert_eq!(capped_exact, "a🚀\n[... omitted 1 chars ...]\n🚀c");

        // Boundary where only supplementary chars sit at the edges with half = 1.
        let emoji_edges = "🚀x🚀";
        assert_eq!(
            cap_head_tail(emoji_edges, 2),
            "\n[... omitted 5 chars ...]\n"
        );
    }

    #[test]
    fn handles_zero_and_one_limits_without_panicking() {
        assert_eq!(cap_head_tail("abcdef", 0), "\n[... omitted 6 chars ...]\n");
        assert_eq!(cap_head_tail("abcdef", 1), "\n[... omitted 6 chars ...]\n");
    }

    #[test]
    fn bounded_head_tail_sink_matches_cap_head_tail_across_arbitrary_byte_splits() {
        let payload = format!("HEAD-é-🚀-{}-TAIL-ü-🎉", "x".repeat(500));
        let mut sink = BoundedHeadTailSink::new(40);
        for chunk in payload.as_bytes().chunks(3) {
            sink.push_bytes(chunk);
        }
        assert_eq!(sink.finish(), cap_head_tail(&payload, 40));
    }

    #[test]
    fn bounded_head_tail_sink_returns_full_text_below_cap() {
        let payload = "short output 🚀";
        let mut sink = BoundedHeadTailSink::new(100);
        for chunk in payload.as_bytes().chunks(2) {
            sink.push_bytes(chunk);
        }
        assert_eq!(sink.finish(), payload);
    }
}
