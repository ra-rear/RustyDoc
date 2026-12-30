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

fn join_zip_path(base: &str, rel: &str) -> String {
    if rel.starts_with('/') {
        return rel.trim_start_matches('/').to_string();
    }
    let mut parts: Vec<String> = Vec::new();
    let base_dir = Path::new(base).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    if !base_dir.is_empty() {
        for p in base_dir.split('/') {
            if !p.is_empty() && p != "." { parts.push(p.to_string()); }
        }
    }
    for p in rel.split('/') {
        match p {
            "" | "." => {}
            ".." => { parts.pop(); }
            _ => parts.push(p.to_string()),
        }
    }
    parts.join("/")
}

fn read_archive_entry_text(archive: &mut ZipArchive<File>, name: &str) -> Option<String> {
    let mut zf = archive.by_name(name).ok()?;
    let mut bytes = Vec::new();
    zf.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn collect_xml_attr(xml: &str, tag: &[u8], attr: &[u8]) -> Vec<String> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if e.name().as_ref() == tag => {
                for a in e.attributes().flatten() {
                    if a.key.as_ref() == attr {
                        if let Ok(v) = a.unescape_value() {
                            out.push(v.into_owned());
                        }
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

pub fn epub_html(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|e| e.to_string())?;
    let container = read_archive_entry_text(&mut archive, "META-INF/container.xml")
        .ok_or("Invalid EPUB: missing container.xml")?;
    let rootfile = collect_xml_attr(&container, b"rootfile", b"full-path")
        .into_iter().next().ok_or("Invalid EPUB: missing rootfile")?;
    let opf = read_archive_entry_text(&mut archive, &rootfile)
        .ok_or("Invalid EPUB: missing OPF package")?;

    // manifest id -> href
    let mut manifest: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut reader = Reader::from_str(&opf);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if e.name().as_ref() == b"item" => {
                let mut id = String::new();
                let mut href = String::new();
                for a in e.attributes().flatten() {
                    match a.key.as_ref() {
                        b"id" => id = a.unescape_value().unwrap_or_default().into_owned(),
                        b"href" => href = a.unescape_value().unwrap_or_default().into_owned(),
                        _ => {}
                    }
                }
                if !id.is_empty() && !href.is_empty() {
                    manifest.insert(id, join_zip_path(&rootfile, &href));
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    // spine order
    let mut spine: Vec<String> = Vec::new();
    let mut reader = Reader::from_str(&opf);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if e.name().as_ref() == b"itemref" => {
                for a in e.attributes().flatten() {
                    if a.key.as_ref() == b"idref" {
                        let id = a.unescape_value().unwrap_or_default().into_owned();
                        if let Some(href) = manifest.get(&id) {
                            spine.push(href.clone());
                        }
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    if spine.is_empty() {
        // fallback: any html/xhtml in manifest order
        for (_, href) in &manifest {
            let lower = href.to_ascii_lowercase();
            if lower.ends_with(".xhtml") || lower.ends_with(".html") || lower.ends_with(".htm") {
                spine.push(href.clone());
            }
        }
        spine.sort();
    }

    let mut out = String::new();
    for href in spine.iter().take(200) {
        let Some(content) = read_archive_entry_text(&mut archive, href) else { continue };
        let body = extract_html_body(&content);
        if body.trim().is_empty() { continue; }
        out.push_str("<section class='epub-chapter'>");
        out.push_str(&body);
        out.push_str("</section>");
    }
    if out.trim().is_empty() {
        out.push_str("<p class='muted'>No readable content in this EPUB.</p>");
    }
    Ok(out)
}

fn extract_html_body(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<body").and_then(|i| lower[i..].find('>').map(|j| i + j + 1)).unwrap_or(0);
    let end = lower.find("</body>").unwrap_or(html.len());
    let slice = if start < end { &html[start..end] } else { html };
    sanitize_html_fragment(slice)
}

fn sanitize_html_fragment(input: &str) -> String {
    // Lightweight sanitizer: drop script/style blocks and on* attributes/javascript: URLs.
    let mut out = String::new();
    let mut lower = input.to_ascii_lowercase();
    let mut i = 0;
    while i < input.len() {
        let rest = &lower[i..];
        if rest.starts_with("<script") {
            if let Some(end) = rest.find("</script>") { i += end + "</script>".len(); continue; }
            break;
        }
        if rest.starts_with("<style") {
            if let Some(end) = rest.find("</style>") { i += end + "</style>".len(); continue; }
            break;
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    // remove inline event handlers and javascript: URLs (simple pass)
    let mut cleaned = String::with_capacity(out.len());
    let bytes = out.as_bytes();
    let mut j = 0;
    while j < bytes.len() {
        if bytes[j] == b'<' {
            // copy tag but skip on*="..." and href/src="javascript:..."
            let mut k = j;
            while k < bytes.len() && bytes[k] != b'>' { k += 1; }
            let tag = &out[j..bytes.len().min(k + 1)];
            cleaned.push_str(&strip_risky_attrs(tag));
            j = (k + 1).min(bytes.len());
        } else {
            let ch = out[j..].chars().next().unwrap();
            cleaned.push(ch);
            j += ch.len_utf8();
        }
    }
    cleaned
}

fn strip_risky_attrs(tag: &str) -> String {
    // keep tag name, drop attributes starting with on or containing javascript:
    let inner = tag.trim_start_matches('<').trim_end_matches('>').trim();
    if inner.is_empty() { return tag.to_string(); }
    let mut parts = inner.split_whitespace();
    let Some(name) = parts.next() else { return tag.to_string(); };
    let lname = name.to_ascii_lowercase();
    if lname.starts_with('/') { return format!("<{}>", name); }
    let mut out = String::from("<");
    out.push_str(name);
    // very small attribute parser
    let mut rest = inner[name.len()..].trim();
    while !rest.is_empty() {
        // read attr name
        let eq = rest.find('=');
        let space = rest.find(char::is_whitespace);
        let (attr_name, after_name) = match (eq, space) {
            (Some(e), Some(s)) if s < e => (&rest[..s], &rest[s..]),
            (Some(e), _) => (&rest[..e], &rest[e..]),
            (None, Some(s)) => (&rest[..s], &rest[s..]),
            (None, None) => (rest, ""),
        };
        let attr_name = attr_name.trim();
        let mut r = after_name.trim_start();
        if r.starts_with('=') {
            r = r[1..].trim_start();
            let (val, next) = if r.starts_with('"') {
                let end = r[1..].find('"').map(|x| x + 2).unwrap_or(r.len());
                (&r[..end], &r[end..])
            } else if r.starts_with('\'') {
                let end = r[1..].find('\'').map(|x| x + 2).unwrap_or(r.len());
                (&r[..end], &r[end..])
            } else {
                let end = r.find(char::is_whitespace).unwrap_or(r.len());
                (&r[..end], &r[end..])
            };
            let al = attr_name.to_ascii_lowercase();
            let vl = val.to_ascii_lowercase();
            let risky = al.starts_with("on") || vl.contains("javascript:") || vl.contains("data:text/html");
            if !risky && !attr_name.is_empty() {
                out.push(' ');
                out.push_str(attr_name);
                out.push('=');
                out.push_str(val);
            }
            rest = next.trim_start();
        } else {
            let al = attr_name.to_ascii_lowercase();
            if !al.starts_with("on") && !attr_name.is_empty() {
                out.push(' ');
                out.push_str(attr_name);
            }
            rest = r;
        }
        if rest == after_name.trim_start() { // safety
            break;
        }
    }
    out.push('>');
    out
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


pub fn tar_entries(path: &Path) -> Vec<Value> {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    let file = match File::open(path) { Ok(f) => f, Err(_) => return Vec::new() };
    let mut out = Vec::new();
    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        let gz = flate2::read::GzDecoder::new(file);
        let mut ar = tar::Archive::new(gz);
        if let Ok(entries) = ar.entries() {
            for e in entries.flatten() {
                let header = e.header();
                let name = e.path().ok().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                let size = header.size().unwrap_or(0);
                let dir = header.entry_type().is_dir();
                out.push(json!({"name": name, "size": size, "dir": dir}));
            }
        }
    } else {
        let mut ar = tar::Archive::new(file);
        if let Ok(entries) = ar.entries() {
            for e in entries.flatten() {
                let header = e.header();
                let name = e.path().ok().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                let size = header.size().unwrap_or(0);
                let dir = header.entry_type().is_dir();
                out.push(json!({"name": name, "size": size, "dir": dir}));
            }
        }
    }
    out.sort_by(|a,b| {
        let ad=a["dir"].as_bool().unwrap_or(false); let bd=b["dir"].as_bool().unwrap_or(false);
        bd.cmp(&ad).then_with(|| a["name"].as_str().unwrap_or("").cmp(b["name"].as_str().unwrap_or("")))
    });
    out
}

pub fn extract_tar_entry(archive_path: &str, entry: &str, out_dir: &str) -> Result<String, String> {
    let path = Path::new(archive_path);
    let lower = path.to_string_lossy().to_ascii_lowercase();
    let file = File::open(path).map_err(|e| e.to_string())?;
    let name = Path::new(entry).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "entry".into());
    let dir = Path::new(out_dir);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let target = crate::analyze::unique_path(dir, &crate::analyze::sanitize(&name));
    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        let gz = flate2::read::GzDecoder::new(file);
        let mut ar = tar::Archive::new(gz);
        for e in ar.entries().map_err(|e| e.to_string())? {
            let mut e = e.map_err(|e| e.to_string())?;
            let p = e.path().ok().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
            if p == entry {
                let mut out = File::create(&target).map_err(|e| e.to_string())?;
                std::io::copy(&mut e, &mut out).map_err(|e| e.to_string())?;
                return Ok(target.to_string_lossy().into_owned());
            }
        }
    } else {
        let mut ar = tar::Archive::new(file);
        for e in ar.entries().map_err(|e| e.to_string())? {
            let mut e = e.map_err(|e| e.to_string())?;
            let p = e.path().ok().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
            if p == entry {
                let mut out = File::create(&target).map_err(|e| e.to_string())?;
                std::io::copy(&mut e, &mut out).map_err(|e| e.to_string())?;
                return Ok(target.to_string_lossy().into_owned());
            }
        }
    }
    Err("entry not found".into())
}

pub fn sevenz_entries(path: &Path) -> Vec<Value> {
    let mut out = Vec::new();
    if let Ok(reader) = sevenz_rust::SevenZReader::open(path, sevenz_rust::Password::empty()) {
        for entry in reader.archive().files.iter() {
            out.push(json!({
                "name": entry.name(),
                "size": entry.size(),
                "dir": entry.is_directory(),
            }));
        }
    }
    out.sort_by(|a,b| {
        let ad=a["dir"].as_bool().unwrap_or(false); let bd=b["dir"].as_bool().unwrap_or(false);
        bd.cmp(&ad).then_with(|| a["name"].as_str().unwrap_or("").cmp(b["name"].as_str().unwrap_or("")))
    });
    out
}

pub fn extract_7z_entry(archive_path: &str, entry_name: &str, out_dir: &str) -> Result<String, String> {
    let name = Path::new(entry_name).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "entry".into());
    let dir = Path::new(out_dir);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let target = crate::analyze::unique_path(dir, &crate::analyze::sanitize(&name));
    let mut reader = sevenz_rust::SevenZReader::open(archive_path, sevenz_rust::Password::empty()).map_err(|e| e.to_string())?;
    let mut found = false;
    let target_path = target.clone();
    let wanted = entry_name.to_string();
    reader.for_each_entries(|entry, reader| {
        if entry.name() == wanted && !entry.is_directory() {
            let mut out = File::create(&target_path).map_err(|e| e.to_string())?;
            std::io::copy(reader, &mut out).map_err(|e| e.to_string())?;
            found = true;
        } else {
            // skip
            std::io::copy(reader, &mut std::io::sink()).map_err(|e| e.to_string())?;
        }
        Ok(!found) // continue while not found
    }).map_err(|e| e.to_string())?;
    if !found { return Err("entry not found".into()); }
    Ok(target.to_string_lossy().into_owned())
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
