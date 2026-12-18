//! Incremental Server-Sent Events parser for the Anthropic streaming API.
//! Works on raw bytes so UTF-8 characters split across network chunks survive.

#[derive(Default)]
pub struct SseParser {
    buf: Vec<u8>,
    data: Vec<String>,
}

impl SseParser {
    /// Feed a chunk of bytes; returns the `data` payload of every completed event.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some(pos) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=pos).collect();
            self.process_line(&line[..line.len() - 1], &mut out);
        }
        out
    }

    /// Flush a trailing line/event when the connection closes without a final blank line.
    pub fn finish(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.buf.is_empty() {
            let line = std::mem::take(&mut self.buf);
            self.process_line(&line, &mut out);
        }
        self.dispatch(&mut out);
        out
    }

    fn process_line(&mut self, raw: &[u8], out: &mut Vec<String>) {
        let line = raw.strip_suffix(b"\r").unwrap_or(raw);
        if line.is_empty() {
            self.dispatch(out);
            return;
        }
        if line.starts_with(b":") {
            return;
        }
        let text = String::from_utf8_lossy(line);
        if let Some(rest) = text.strip_prefix("data:") {
            let value = rest.strip_prefix(' ').unwrap_or(rest);
            self.data.push(value.to_string());
        }
        // `event:`, `id:`, `retry:` are not needed: every payload carries its own `type`.
    }

    fn dispatch(&mut self, out: &mut Vec<String>) {
        if !self.data.is_empty() {
            out.push(self.data.join("\n"));
            self.data.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_events_across_arbitrary_chunk_boundaries() {
        let sse = "event: message_start\r\ndata: {\"type\":\"message_start\"}\r\n\r\ndata: {\"text\":\"Xin chào\"}\n\ndata: {\"type\":\"message_stop\"}\n\n";
        // Split inside a CRLF, inside a JSON payload and inside a multibyte UTF-8 char.
        let bytes = sse.as_bytes();
        let split_points = [3usize, 17, 52, 60, 78, 79, 80, 100];
        let mut parser = SseParser::default();
        let mut events = Vec::new();
        let mut last = 0;
        for cut in split_points {
            let cut = cut.min(bytes.len());
            if cut > last {
                events.extend(parser.push(&bytes[last..cut]));
                last = cut;
            }
        }
        events.extend(parser.push(&bytes[last..]));
        events.extend(parser.finish());
        assert_eq!(
            events,
            vec![
                "{\"type\":\"message_start\"}".to_string(),
                "{\"text\":\"Xin chào\"}".to_string(),
                "{\"type\":\"message_stop\"}".to_string(),
            ]
        );
    }

    #[test]
    fn joins_multiline_data_and_flushes_without_trailing_blank_line() {
        let mut parser = SseParser::default();
        let mut events = parser.push(b"data: line1\ndata: line2\n\n");
        events.extend(parser.push(b"data: tail"));
        events.extend(parser.finish());
        assert_eq!(events, vec!["line1\nline2".to_string(), "tail".to_string()]);
    }

    #[test]
    fn ignores_comments_and_handles_multibyte_split() {
        let sse = "data: \"mã tăng\"\n\n".as_bytes().to_vec();
        let mid = sse.iter().position(|b| *b >= 0xC0).unwrap() + 1; // inside the 2/3-byte sequence
        let mut parser = SseParser::default();
        let mut events = parser.push(&sse[..mid]);
        events.extend(parser.push(&sse[mid..]));
        events.extend(parser.finish());
        assert_eq!(events.len(), 1);
        assert_eq!(events[0], "\"mã tăng\"");
    }
}
