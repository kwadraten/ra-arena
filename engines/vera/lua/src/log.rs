pub const STEP_BYTES: usize = 4096;
pub const MATCH_BYTES: usize = 1024 * 1024;
pub const MAX_ERROR_MESSAGE_CHARS: usize = 480;

#[derive(Debug)]
pub struct StepLog {
    match_remaining: usize,
    step_remaining: usize,
    lines: Vec<String>,
    pub active: bool,
    pub truncated: bool,
}

impl Default for StepLog {
    fn default() -> Self {
        Self::new()
    }
}

impl StepLog {
    pub fn new() -> Self {
        Self {
            match_remaining: MATCH_BYTES,
            step_remaining: 0,
            lines: Vec::new(),
            active: false,
            truncated: false,
        }
    }

    pub fn begin(&mut self) {
        self.step_remaining = STEP_BYTES;
        self.truncated = false;
        self.active = true;
        self.lines.clear();
    }

    pub fn end(&mut self) -> Option<Vec<String>> {
        self.active = false;
        if self.lines.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut self.lines))
        }
    }

    pub fn add_parts(&mut self, parts: &[String]) {
        if !self.active || self.truncated {
            return;
        }
        let avail = self.step_remaining.min(self.match_remaining);
        if avail == 0 {
            self.truncated = true;
            return;
        }
        let capacity = avail - 1; // include one byte per line, even for an empty call
        let mut used = 0usize;
        let mut line = String::new();
        for (i, text) in parts.iter().enumerate() {
            if self.truncated {
                break;
            }
            if i != 0 {
                if used == capacity {
                    self.truncated = true;
                    break;
                }
                line.push('\t');
                used += 1;
            }
            for ch in text.chars() {
                let len = ch.len_utf8();
                if used + len > capacity {
                    self.truncated = true;
                    break;
                }
                line.push(ch);
                used += len;
            }
        }
        self.lines.push(line);
        self.step_remaining -= used + 1;
        self.match_remaining -= used + 1;
    }
}

pub fn sanitize_error_text(text: &str, max_chars: usize) -> String {
    if text.is_empty() {
        return "error".to_string();
    }
    let mut cleaned = String::with_capacity(text.len());
    let mut last_space = false;
    for ch in text.chars() {
        if ch.is_control() {
            if !last_space {
                cleaned.push(' ');
                last_space = true;
            }
            continue;
        }
        cleaned.push(ch);
        last_space = ch == ' ';
    }
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return "error".to_string();
    }

    let mut out = String::with_capacity(trimmed.len());
    let mut first = true;
    for word in trimmed.split(' ').filter(|w| !w.is_empty()) {
        if !first {
            out.push(' ');
        }
        first = false;
        if looks_like_path(word) {
            out.push_str("[path]");
        } else {
            out.push_str(word);
        }
    }

    if out.chars().count() <= max_chars {
        out
    } else {
        out.chars().take(max_chars).collect()
    }
}

fn looks_like_path(word: &str) -> bool {
    let bytes = word.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }
    if word.starts_with('/') || word.starts_with("\\\\") {
        return true;
    }
    (word.contains('\\') || word.contains('/')) && word.contains('.')
}
