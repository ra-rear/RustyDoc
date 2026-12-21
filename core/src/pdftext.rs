use std::collections::HashMap;
use std::io::Read;

use serde_json::{json, Value};

/// Extracts a rough text layer from a PDF for find-in-document.
///
/// This is intentionally small: it walks PDF objects, inflates Flate streams
/// and reads text-showing operators (Tj/TJ/'/"). It does not decode font CMaps,
/// so non-ASCII text can be garbled, and page numbers are the order of content
/// streams rather than the page tree.
pub fn extract_pages(path: &str) -> Vec<Value> {
    let data = match std::fs::read(path) {
        Ok(d) => d,
        Err(_) => return Vec::new(),
    };
    let objects = parse_objects(&data);
    let mut streams: Vec<(u32, String)> = Vec::new();
    for (num, body) in &objects {
        if let Some(raw) = stream_data(body) {
            let decoded = decode_stream(body, &raw);
            if contains(&decoded, b"BT") {
                let text = cleanup(&extract_text(&decoded));
                if !text.trim().is_empty() {
                    streams.push((*num, text));
                }
            }
        }
    }
    streams.sort_by_key(|(n, _)| *n);
    streams
        .iter()
        .enumerate()
        .map(|(i, (_, text))| json!({"page": i + 1, "text": text}))
        .collect()
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    find(hay, needle).is_some()
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

fn rfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    hay.windows(needle.len()).rposition(|w| w == needle)
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n' | 0x0c | 0)
}

/// Collects `N 0 obj ... endobj` bodies keyed by object number.
fn parse_objects(data: &[u8]) -> HashMap<u32, Vec<u8>> {
    let mut map = HashMap::new();
    let mut i = 0;
    while i < data.len() {
        let Some(pos) = find(&data[i..], b" obj") else { break };
        let p = i + pos;
        let mut q = p;
        while q > 0 && is_space(data[q - 1]) {
            q -= 1;
        }
        let gen_end = q;
        while q > 0 && data[q - 1].is_ascii_digit() {
            q -= 1;
        }
        let gen_start = q;
        while q > 0 && is_space(data[q - 1]) {
            q -= 1;
        }
        let num_end = q;
        while q > 0 && data[q - 1].is_ascii_digit() {
            q -= 1;
        }
        let num_start = q;
        let _ = (gen_start, gen_end);
        if num_start < num_end {
            if let Ok(num) = std::str::from_utf8(&data[num_start..num_end])
                .unwrap_or("")
                .parse::<u32>()
            {
                let body_start = p + 4;
                let body_end = find(&data[body_start..], b"endobj")
                    .map(|e| body_start + e)
                    .unwrap_or(data.len());
                map.insert(num, data[body_start..body_end].to_vec());
                i = body_end.saturating_add(6);
                continue;
            }
        }
        i = p + 4;
    }
    map
}

fn stream_data(body: &[u8]) -> Option<Vec<u8>> {
    let sp = find(body, b"stream")?;
    let mut start = sp + 6;
    if body.get(start) == Some(&b'\r') {
        start += 1;
    }
    if body.get(start) == Some(&b'\n') {
        start += 1;
    }
    let ep = rfind(body, b"endstream")?;
    if ep > start {
        Some(body[start..ep].to_vec())
    } else {
        None
    }
}

fn decode_stream(body: &[u8], raw: &[u8]) -> Vec<u8> {
    let dict_end = find(body, b"stream").unwrap_or(body.len());
    let dict = &body[..dict_end];
    if contains(dict, b"/FlateDecode") {
        let mut out = Vec::new();
        let mut decoder = flate2::read::ZlibDecoder::new(raw);
        if decoder.read_to_end(&mut out).is_ok() {
            return out;
        }
    }
    raw.to_vec()
}

fn extract_text(content: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < content.len() {
        match content[i] {
            b'(' => {
                let (s, next) = read_literal(content, i);
                out.push_str(&s);
                i = next;
            }
            b'<' if content.get(i + 1) != Some(&b'<') => {
                let (s, next) = read_hex(content, i);
                out.push_str(&s);
                i = next;
            }
            c if c.is_ascii_alphabetic() => {
                let start = i;
                while i < content.len() && content[i].is_ascii_alphabetic() {
                    i += 1;
                }
                match &content[start..i] {
                    b"Td" | b"TD" | b"T*" | b"ET" | b"'" | b"\"" => out.push('\n'),
                    _ => {}
                }
            }
            c if c == b'-' || c.is_ascii_digit() => {
                let mut j = i;
                if content[j] == b'-' {
                    j += 1;
                }
                while j < content.len() && (content[j].is_ascii_digit() || content[j] == b'.') {
                    j += 1;
                }
                if let Ok(num) = std::str::from_utf8(&content[i..j])
                    .unwrap_or("0")
                    .parse::<f64>()
                {
                    if num < -180.0 {
                        out.push(' ');
                    }
                }
                i = j;
            }
            _ => i += 1,
        }
    }
    out
}

fn read_literal(data: &[u8], start: usize) -> (String, usize) {
    let mut out = String::new();
    let mut i = start + 1;
    let mut depth = 1;
    while i < data.len() {
        let c = data[i];
        match c {
            b'\\' => {
                i += 1;
                if i >= data.len() {
                    break;
                }
                match data[i] {
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'b' => out.push('\u{8}'),
                    b'f' => out.push('\u{c}'),
                    b'(' => out.push('('),
                    b')' => out.push(')'),
                    b'\\' => out.push('\\'),
                    b'\n' => {}
                    b'\r' => {
                        if data.get(i + 1) == Some(&b'\n') {
                            i += 1;
                        }
                    }
                    d @ b'0'..=b'7' => {
                        let mut v = (d - b'0') as u32;
                        let mut k = 0;
                        while k < 2 && i + 1 < data.len() && (b'0'..=b'7').contains(&data[i + 1]) {
                            i += 1;
                            v = v * 8 + (data[i] - b'0') as u32;
                            k += 1;
                        }
                        out.push(char::from_u32(v).unwrap_or('?'));
                    }
                    other => out.push(other as char),
                }
                i += 1;
            }
            b'(' => {
                depth += 1;
                out.push('(');
                i += 1;
            }
            b')' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    break;
                }
                out.push(')');
            }
            _ => {
                out.push(c as char);
                i += 1;
            }
        }
    }
    (out, i)
}

fn read_hex(data: &[u8], start: usize) -> (String, usize) {
    let mut out = String::new();
    let mut i = start + 1;
    let mut hi: Option<u8> = None;
    while i < data.len() && data[i] != b'>' {
        if let Some(d) = (data[i] as char).to_digit(16) {
            match hi {
                None => hi = Some(d as u8),
                Some(h) => {
                    let byte = h * 16 + d as u8;
                    out.push(byte as char);
                    hi = None;
                }
            }
        }
        i += 1;
    }
    (out, (i + 1).min(data.len()))
}

fn cleanup(text: &str) -> String {
    let mut out = String::new();
    let mut blank = 0;
    for line in text.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.trim().to_string()
}
