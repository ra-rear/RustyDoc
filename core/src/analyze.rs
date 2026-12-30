use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::office;

pub fn sanitize(name: &str) -> String {
    let trimmed = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
    let base = if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        "file"
    } else {
        trimmed
    };
    let cleaned: String = base
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '\0' => '_',
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect();
    if cleaned.is_empty() {
        "file".into()
    } else {
        cleaned
    }
}

pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let mut candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(name);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file").to_string();
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    for i in 1..10000 {
        let n = if ext.is_empty() {
            format!("{} ({})", stem, i)
        } else {
            format!("{} ({}).{}", stem, i, ext)
        };
        candidate = dir.join(n);
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{}-{}", rand_suffix(), name))
}

fn rand_suffix() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{:x}", n & 0xffff_ffff)
}

fn read_text(path: &Path, cap: u64) -> (String, bool) {
    let mut file = match File::open(path) {
        Ok(f) => f,
        Err(_) => return (String::new(), false),
    };
    let mut buf = Vec::new();
    let _ = file.by_ref().take(cap).read_to_end(&mut buf);
    let truncated = buf.len() as u64 >= cap;
    let text = match String::from_utf8(buf) {
        Ok(t) => t,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    };
    (text, truncated)
}

fn looks_text(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return true;
    }
    if bytes.contains(&0) {
        return false;
    }
    let printable = bytes
        .iter()
        .filter(|b| **b == b'\n' || **b == b'\r' || **b == b'\t' || (0x20..0x7f).contains(*b) || **b >= 0x80)
        .count();
    printable * 100 / bytes.len() > 92
}

fn is_text_ext(ext: &str) -> bool {
    matches!(
        ext,
        "txt" | "log" | "json" | "xml" | "yaml" | "yml" | "toml" | "ini" | "cfg" | "conf"
            | "csv" | "tsv" | "css" | "scss" | "js" | "jsx" | "ts" | "tsx" | "rs" | "kt" | "kts"
            | "java" | "py" | "rb" | "go" | "c" | "h" | "cpp" | "hpp" | "cc" | "cs" | "php" | "sh"
            | "bash" | "zsh" | "bat" | "ps1" | "gradle" | "properties" | "sql" | "srt" | "vtt"
            | "nfo" | "m3u" | "env" | "lock" | "diff" | "patch" | "pro" | "gitignore"
    )
}

pub fn analyze(path: &str) -> Value {
    let p = Path::new(path);
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    let mut out = json!({"kind": "unknown", "name": name, "size": size, "ext": ext});

    match ext.as_str() {
        "zip" => {
            out["kind"] = json!("zip");
            out["entries"] = Value::Array(office::zip_entries(p));
        }
        "epub" => {
            out["kind"] = json!("epub");
            out["html"] = json!(office::epub_html(p)
                .unwrap_or_else(|e| format!("<p class='err'>{}</p>", office::html_escape(&e))));
        }
        "tar" => {
            out["kind"] = json!("archive");
            out["archiveType"] = json!("tar");
            out["entries"] = Value::Array(office::tar_entries(p));
        }
        "tgz" => {
            out["kind"] = json!("archive");
            out["archiveType"] = json!("tgz");
            out["entries"] = Value::Array(office::tar_entries(p));
        }
        "gz" if name.to_ascii_lowercase().ends_with(".tar.gz") => {
            out["kind"] = json!("archive");
            out["archiveType"] = json!("tar.gz");
            out["entries"] = Value::Array(office::tar_entries(p));
        }
        "7z" => {
            out["kind"] = json!("archive");
            out["archiveType"] = json!("7z");
            out["entries"] = Value::Array(office::sevenz_entries(p));
        }
        "rar" => {
            out["kind"] = json!("archive");
            out["archiveType"] = json!("rar");
            out["error"] = json!("RAR extraction is not supported in this lightweight build yet.");
            out["entries"] = json!([]);
        }
        "docx" | "docm" | "dotx" => {
            out["kind"] = json!("docx");
            out["html"] = json!(office::docx_html(p)
                .unwrap_or_else(|e| format!("<p class='err'>{}</p>", office::html_escape(&e))));
        }
        "xlsx" | "xlsm" => {
            out["kind"] = json!("xlsx");
            out["html"] = json!(office::xlsx_html(p)
                .unwrap_or_else(|e| format!("<p class='err'>{}</p>", office::html_escape(&e))));
        }
        "pptx" | "ppsx" | "pptm" => {
            out["kind"] = json!("pptx");
            out["html"] = json!(office::pptx_html(p)
                .unwrap_or_else(|e| format!("<p class='err'>{}</p>", office::html_escape(&e))));
        }
        "md" | "markdown" => {
            let (text, truncated) = read_text(p, 8 * 1024 * 1024);
            out["kind"] = json!("markdown");
            out["text"] = json!(text);
            out["truncated"] = json!(truncated);
        }
        "html" | "htm" => {
            let (text, truncated) = read_text(p, 8 * 1024 * 1024);
            out["kind"] = json!("html");
            out["text"] = json!(text);
            out["truncated"] = json!(truncated);
        }
        "json" => {
            let (text, truncated) = read_text(p, 8 * 1024 * 1024);
            let pretty = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| serde_json::to_string_pretty(&v).ok())
                .unwrap_or_else(|| text.clone());
            out["kind"] = json!("text");
            out["language"] = json!("json");
            out["text"] = json!(pretty);
            out["truncated"] = json!(truncated);
        }
        _ if is_text_ext(&ext) => {
            let (text, truncated) = read_text(p, 8 * 1024 * 1024);
            out["kind"] = json!("text");
            out["language"] = json!(ext);
            out["text"] = json!(text);
            out["truncated"] = json!(truncated);
        }
        _ => {
            let mut head = [0u8; 512];
            let n = File::open(p).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
            if looks_text(&head[..n]) {
                let (text, truncated) = read_text(p, 8 * 1024 * 1024);
                out["kind"] = json!("text");
                out["text"] = json!(text);
                out["truncated"] = json!(truncated);
            }
        }
    }
    out
}
