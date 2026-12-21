use std::fs::File;
use std::io::Read;
use std::path::Path;

use quick_xml::events::Event;
use quick_xml::Reader;
use serde_json::{json, Value};
use zip::ZipArchive;

pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn zip_entries(path: &Path) -> Vec<Value> {
    let mut out = Vec::new();
    if let Ok(file) = File::open(path) {
        if let Ok(mut archive) = ZipArchive::new(file) {
            for i in 0..archive.len() {
                if let Ok(entry) = archive.by_index(i) {
                    out.push(json!({
                        "name": entry.name(),
                        "size": entry.size(),
                        "dir": entry.is_dir(),
                    }));
                }
            }
        }
    }
    out.sort_by(|a, b| {
        let ad = a["dir"].as_bool().unwrap_or(false);
        let bd = b["dir"].as_bool().unwrap_or(false);
        bd.cmp(&ad).then_with(|| {
            a["name"].as_str().unwrap_or("").cmp(b["name"].as_str().unwrap_or(""))
        })
    });
    out
}

pub fn extract_entry(zip_path: &str, entry: &str, out_dir: &str) -> Result<String, String> {
    let file = File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut zf = archive.by_name(entry).map_err(|e| e.to_string())?;
    if zf.is_dir() {
        return Err("entry is a directory".into());
    }
    let name = Path::new(entry)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "entry".into());
    let dir = Path::new(out_dir);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let target = crate::analyze::unique_path(dir, &crate::analyze::sanitize(&name));
    let mut out = File::create(&target).map_err(|e| e.to_string())?;
    std::io::copy(&mut zf, &mut out).map_err(|e| e.to_string())?;
    Ok(target.to_string_lossy().into_owned())
}

fn read_entry_text(archive: &mut ZipArchive<File>, name: &str) -> Option<String> {
    let mut zf = archive.by_name(name).ok()?;
    let mut text = String::new();
    zf.read_to_string(&mut text).ok()?;
    Some(text)
}

fn xml_text(xml: &str, wanted: &[&[u8]]) -> String {
    // Fallback: strip tags, keep text of the wanted element names.
    let mut reader = Reader::from_str(xml);
    let mut out = String::new();
    let mut depth: Vec<bool> = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let keep = wanted.contains(&e.name().as_ref());
                depth.push(keep);
            }
            Ok(Event::End(_)) => {
                depth.pop();
            }
            Ok(Event::Text(t)) => {
                if depth.last().copied().unwrap_or(false) {
                    if let Ok(s) = t.unescape() {
                        out.push_str(&s);
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

pub fn docx_html(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;
    let xml = read_entry_text(&mut archive, "word/document.xml").ok_or("not a Word document")?;

    let mut reader = Reader::from_str(&xml);
    let mut out = String::new();
    let mut para = String::new();
    let mut in_text = 0u32;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match e.name().as_ref() {
                b"w:t" => in_text += 1,
                b"w:tab" => para.push('\t'),
                b"w:br" => para.push('\n'),
                _ => {}
            },
            Ok(Event::Text(t)) => {
                if in_text > 0 {
                    if let Ok(s) = t.unescape() {
                        para.push_str(&s);
                    }
                }
            }
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"w:t" => in_text = in_text.saturating_sub(1),
                b"w:p" => {
                    let trimmed = para.trim();
                    if !trimmed.is_empty() {
                        out.push_str("<p>");
                        out.push_str(&html_escape(trimmed));
                        out.push_str("</p>");
                    }
                    para.clear();
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    if out.is_empty() {
        out.push_str("<p class='muted'>No readable text in this document.</p>");
    }
    Ok(out)
}

pub fn xlsx_html(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;

    let mut shared: Vec<String> = Vec::new();
    if let Some(xml) = read_entry_text(&mut archive, "xl/sharedStrings.xml") {
        let mut reader = Reader::from_str(&xml);
        let mut current = String::new();
        let mut in_t = false;
        loop {
            match reader.read_event() {
                Ok(Event::Start(e)) if e.name().as_ref() == b"t" => in_t = true,
                Ok(Event::Text(t)) if in_t => {
                    if let Ok(s) = t.unescape() {
                        current.push_str(&s);
                    }
                }
                Ok(Event::End(e)) if e.name().as_ref() == b"t" => in_t = false,
                Ok(Event::End(e)) if e.name().as_ref() == b"si" => {
                    shared.push(std::mem::take(&mut current));
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
        }
    }

    let mut sheet_names: Vec<String> = Vec::new();
    if let Some(xml) = read_entry_text(&mut archive, "xl/workbook.xml") {
        let mut reader = Reader::from_str(&xml);
        loop {
            match reader.read_event() {
                Ok(Event::Start(e)) | Ok(Event::Empty(e)) if e.name().as_ref() == b"sheet" => {
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"name" {
                            if let Ok(v) = attr.unescape_value() {
                                sheet_names.push(v.into_owned());
                            }
                        }
                    }
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
        }
    }

    let mut sheet_files: Vec<String> = (0..archive.len())
        .filter_map(|i| archive.by_index(i).ok().map(|e| e.name().to_string()))
        .filter(|n| n.starts_with("xl/worksheets/sheet") && n.ends_with(".xml"))
        .collect();
    sheet_files.sort_by_key(|n| {
        n.trim_start_matches("xl/worksheets/sheet")
            .trim_end_matches(".xml")
            .parse::<u32>()
            .unwrap_or(0)
    });

    let mut out = String::new();
    for (idx, sheet_file) in sheet_files.iter().enumerate() {
        let Some(xml) = read_entry_text(&mut archive, sheet_file) else { continue };
        let title = sheet_names
            .get(idx)
            .cloned()
            .unwrap_or_else(|| format!("Sheet {}", idx + 1));
        out.push_str(&format!("<h3>{}</h3><table>", html_escape(&title)));
        let mut reader = Reader::from_str(&xml);
        let mut row: Vec<String> = Vec::new();
        let mut cell_col: usize = 0;
        let mut value = String::new();
        let mut cell_type = String::new();
        let mut in_v = false;
        loop {
            match reader.read_event() {
                Ok(Event::Start(e)) if e.name().as_ref() == b"row" => row.clear(),
                Ok(Event::Start(e)) if e.name().as_ref() == b"c" => {
                    cell_col = 0;
                    cell_type.clear();
                    for attr in e.attributes().flatten() {
                        match attr.key.as_ref() {
                            b"r" => {
                                if let Ok(v) = attr.unescape_value() {
                                    cell_col = col_index(&v);
                                }
                            }
                            b"t" => {
                                if let Ok(v) = attr.unescape_value() {
                                    cell_type = v.into_owned();
                                }
                            }
                            _ => {}
                        }
                    }
                }
                Ok(Event::Start(e)) if e.name().as_ref() == b"v" || e.name().as_ref() == b"t" => {
                    in_v = true;
                    value.clear();
                }
                Ok(Event::Text(t)) if in_v => {
                    if let Ok(s) = t.unescape() {
                        value.push_str(&s);
                    }
                }
                Ok(Event::End(e)) if e.name().as_ref() == b"v" || e.name().as_ref() == b"t" => {
                    in_v = false;
                }
                Ok(Event::End(e)) if e.name().as_ref() == b"c" => {
                    let text = if cell_type == "s" {
                        value
                            .parse::<usize>()
                            .ok()
                            .and_then(|i| shared.get(i).cloned())
                            .unwrap_or_default()
                    } else {
                        value.clone()
                    };
                    while row.len() < cell_col {
                        row.push(String::new());
                    }
                    row.push(text);
                }
                Ok(Event::End(e)) if e.name().as_ref() == b"row" => {
                    out.push_str("<tr>");
                    for c in &row {
                        out.push_str(&format!("<td>{}</td>", html_escape(c)));
                    }
                    out.push_str("</tr>");
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
        }
        out.push_str("</table>");
    }
    if out.is_empty() {
        out.push_str("<p class='muted'>No sheets found.</p>");
    }
    Ok(out)
}

fn col_index(reference: &str) -> usize {
    let mut n = 0usize;
    for c in reference.bytes() {
        if c.is_ascii_alphabetic() {
            n = n * 26 + (c.to_ascii_uppercase() - b'A' + 1) as usize;
        } else {
            break;
        }
    }
    n
}

pub fn pptx_html(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;

    let mut slide_files: Vec<(u32, String)> = Vec::new();
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i) {
            let name = entry.name().to_string();
            if name.starts_with("ppt/slides/slide") && name.ends_with(".xml") {
                if let Ok(num) = name
                    .trim_start_matches("ppt/slides/slide")
                    .trim_end_matches(".xml")
                    .parse::<u32>()
                {
                    slide_files.push((num, name));
                }
            }
        }
    }
    slide_files.sort_by_key(|(n, _)| *n);
    let mut out = String::new();
    for (num, name) in slide_files {
        if let Some(xml) = read_entry_text(&mut archive, &name) {
            let text = xml_text(&xml, &[b"a:t"]);
            out.push_str(&format!("<h3>Slide {}</h3>", num));
            for line in text.split('\n') {
                let line = line.trim();
                if !line.is_empty() {
                    out.push_str(&format!("<p>{}</p>", html_escape(line)));
                }
            }
        }
    }
    if out.is_empty() {
        out.push_str("<p class='muted'>No slides found.</p>");
    }
    Ok(out)
}
