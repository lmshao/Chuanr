//! Hex parsing, EOL helpers, encoding, RX line buffering, and highlight helpers.

use chrono::{Local, Timelike};
use encoding_rs::{Encoding, GBK, UTF_8};

pub const LOG_FONT_DEFAULT: u32 = 13;
pub const LOG_FONT_MIN: u32 = 10;
pub const LOG_FONT_MAX: u32 = 20;
/// Default `[log].max_lines` in `chuanr.toml` (24 h @ 10 lines/s).
pub const MAX_LOG_LINES: usize = 864_000;
/// Default approximate heap budget for stored log entries (mebibytes); see `[log]` in `chuanr.toml`.
pub const MAX_LOG_MEMORY_MB: usize = 500;
/// Default `[log].max_render_lines` in `chuanr.toml`.
pub const MAX_LOG_RENDER_LINES: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EolMode {
    None,
    Lf,
    Cr,
    Crlf,
}

impl EolMode {
    pub const ALL: [Self; 4] = [Self::None, Self::Lf, Self::Cr, Self::Crlf];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Lf => "LF",
            Self::Cr => "CR",
            Self::Crlf => "CRLF",
        }
    }

    pub fn bytes(self) -> &'static [u8] {
        match self {
            Self::None => b"",
            Self::Lf => b"\n",
            Self::Cr => b"\r",
            Self::Crlf => b"\r\n",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextEncoding {
    #[default]
    Utf8,
    Gbk,
}

impl TextEncoding {
    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Gbk => "GBK",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::Utf8 => Self::Gbk,
            Self::Gbk => Self::Utf8,
        }
    }

    fn encoding(self) -> &'static Encoding {
        match self {
            Self::Utf8 => UTF_8,
            Self::Gbk => GBK,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HlColor {
    Red,
    Amber,
    Green,
    Blue,
    Purple,
}

impl HlColor {
    pub const ALL: [Self; 5] = [
        Self::Red,
        Self::Amber,
        Self::Green,
        Self::Blue,
        Self::Purple,
    ];

    pub fn dot(self) -> u32 {
        match self {
            Self::Red => 0xC50F1F,
            Self::Amber => 0xBC4B09,
            Self::Green => 0x107C10,
            Self::Blue => 0x0F6CBD,
            Self::Purple => 0x744DA9,
        }
    }

    pub fn bg(self) -> u32 {
        match self {
            Self::Red => 0xFDE7E9,
            Self::Amber => 0xFFF4CE,
            Self::Green => 0xDFF6DD,
            Self::Blue => 0xEBF3FC,
            Self::Purple => 0xF3EDF7,
        }
    }

    pub fn fg(self) -> u32 {
        match self {
            Self::Red => 0xA4262C,
            Self::Amber => 0x8A3707,
            Self::Green => 0x0B5A0B,
            Self::Blue => 0x0F548C,
            Self::Purple => 0x5B3A8C,
        }
    }

    pub fn border(self) -> u32 {
        match self {
            Self::Red => 0xF1B0B7,
            Self::Amber => 0xF2D08B,
            Self::Green => 0xA7E0A5,
            Self::Blue => 0xB4D6FA,
            Self::Purple => 0xD4C2E8,
        }
    }
}

#[derive(Debug, Clone)]
pub struct HlRule {
    pub word: String,
    pub color: HlColor,
    pub enabled: bool,
}

pub fn now_stamp() -> String {
    let d = Local::now();
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        d.hour(),
        d.minute(),
        d.second(),
        d.timestamp_subsec_millis()
    )
}

pub fn parse_hex_payload(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',' && *c != '-')
        .collect();
    if cleaned.is_empty() {
        return Err("Empty HEX payload".into());
    }
    if cleaned.len() % 2 != 0 {
        return Err("HEX length must be even".into());
    }
    if !cleaned.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Invalid HEX character".into());
    }
    (0..cleaned.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&cleaned[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

pub fn bytes_to_text(bytes: &[u8], encoding: TextEncoding) -> String {
    let (cow, _, _) = encoding.encoding().decode(bytes);
    cow.replace("\r\n", "\n").replace('\r', "\n")
}

pub fn text_to_bytes(text: &str, encoding: TextEncoding) -> Vec<u8> {
    let (cow, _, _) = encoding.encoding().encode(text);
    cow.into_owned()
}

pub fn bytes_to_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Split buffered RX bytes into complete lines terminated by LF or CR/LF.
pub fn take_complete_lines(buf: &mut Vec<u8>) -> Vec<Vec<u8>> {
    let mut lines = Vec::new();
    let mut i = 0;
    while i < buf.len() {
        if buf[i] == 0x0a {
            lines.push(buf.drain(..i).collect());
            buf.remove(0);
            i = 0;
        } else if buf[i] == 0x0d {
            if i + 1 >= buf.len() {
                break;
            }
            let skip = if buf[i + 1] == 0x0a { 2 } else { 1 };
            lines.push(buf.drain(..i).collect());
            buf.drain(..skip);
            i = 0;
        } else {
            i += 1;
        }
    }
    lines
}

pub fn flush_rx_pending(pending: &mut Vec<u8>) -> Option<Vec<u8>> {
    if pending.is_empty() {
        return None;
    }
    let mut bytes = std::mem::take(pending);
    if bytes.last() == Some(&0x0d) {
        bytes.pop();
    }
    if bytes.is_empty() {
        None
    } else {
        Some(bytes)
    }
}

/// Split `text` into plain/highlighted segments for the enabled rules.
pub fn highlight_segments(
    text: &str,
    rules: &[HlRule],
    case_sensitive: bool,
) -> Vec<(String, Option<HlColor>)> {
    let active: Vec<&HlRule> = rules
        .iter()
        .filter(|r| r.enabled && !r.word.trim().is_empty())
        .collect();
    if active.is_empty() {
        return vec![(text.to_string(), None)];
    }

    #[derive(Clone, Copy)]
    struct Hit {
        start: usize,
        end: usize,
        color: HlColor,
    }

    let mut hits: Vec<Hit> = Vec::new();
    for rule in &active {
        let needle = rule.word.as_str();
        if needle.is_empty() {
            continue;
        }
        if case_sensitive {
            let mut from = 0;
            while let Some(rel) = text[from..].find(needle) {
                let start = from + rel;
                let end = start + needle.len();
                hits.push(Hit {
                    start,
                    end,
                    color: rule.color,
                });
                from = end;
            }
        } else {
            let lower = text.to_lowercase();
            let needle_l = needle.to_lowercase();
            let mut from = 0;
            while let Some(rel) = lower[from..].find(&needle_l) {
                let start = from + rel;
                let end = start + needle.len().min(text.len() - start);
                // Align to char boundaries in original text.
                let start = floor_char_boundary(text, start);
                let end = ceil_char_boundary(text, end);
                if start < end {
                    hits.push(Hit {
                        start,
                        end,
                        color: rule.color,
                    });
                }
                from = end.max(from + 1);
            }
        }
    }

    if hits.is_empty() {
        return vec![(text.to_string(), None)];
    }

    hits.sort_by_key(|h| (h.start, h.end));
    let mut merged: Vec<Hit> = Vec::new();
    for hit in hits {
        if let Some(last) = merged.last_mut() {
            if hit.start < last.end {
                // Prefer earlier rule; skip overlapping later hits.
                continue;
            }
        }
        merged.push(hit);
    }

    let mut out = Vec::new();
    let mut cursor = 0;
    for hit in merged {
        if hit.start > cursor {
            out.push((text[cursor..hit.start].to_string(), None));
        }
        out.push((text[hit.start..hit.end].to_string(), Some(hit.color)));
        cursor = hit.end;
    }
    if cursor < text.len() {
        out.push((text[cursor..].to_string(), None));
    }
    out
}

fn floor_char_boundary(s: &str, mut i: usize) -> usize {
    if i >= s.len() {
        return s.len();
    }
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn ceil_char_boundary(s: &str, mut i: usize) -> usize {
    if i >= s.len() {
        return s.len();
    }
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}
