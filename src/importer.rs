// --- Importadores seguros de marcadores HTML y contraseñas CSV ---

use std::fs;
use std::path::Path;

pub const MAX_BOOKMARKS_HTML_BYTES: u64 = 10 * 1024 * 1024;
pub const MAX_PASSWORDS_CSV_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedBookmark {
    pub url: String,
    pub title: String,
    pub folder: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkParseResult {
    pub items: Vec<ImportedBookmark>,
    pub invalid: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedPassword {
    pub origin: String,
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasswordParseResult {
    pub items: Vec<ImportedPassword>,
    pub invalid: usize,
}

// --- Lectura segura con límite de tamaño ---

pub fn read_import_file_utf8(path: &Path, max_bytes: u64) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|err| format!("Failed to read file metadata: {err}"))?;
    if !meta.is_file() {
        return Err("Selected path is not a regular file".to_string());
    }
    if meta.len() > max_bytes {
        return Err(format!(
            "Import file exceeds maximum allowed size ({max_bytes} bytes)"
        ));
    }
    fs::read_to_string(path).map_err(|err| format!("Failed to read file as UTF-8: {err}"))
}

// --- Decodificación de entidades HTML ---

pub fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp_idx) = rest.find('&') {
        out.push_str(&rest[..amp_idx]);
        let after_amp = &rest[amp_idx + 1..];
        if let Some(semi_idx) = after_amp.find(';')
            && semi_idx <= 12
        {
            let entity = &after_amp[..semi_idx];
            if let Some(decoded) = decode_single_entity(entity) {
                out.push_str(&decoded);
                rest = &after_amp[semi_idx + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after_amp;
    }
    out.push_str(rest);
    out
}

fn decode_single_entity(entity: &str) -> Option<String> {
    match entity {
        "amp" => Some("&".to_string()),
        "lt" => Some("<".to_string()),
        "gt" => Some(">".to_string()),
        "quot" => Some("\"".to_string()),
        "apos" => Some("'".to_string()),
        "nbsp" => Some(" ".to_string()),
        _ => {
            if let Some(hex) = entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
            {
                let code = u32::from_str_radix(hex, 16).ok()?;
                let ch = char::from_u32(code)?;
                Some(ch.to_string())
            } else if let Some(dec) = entity.strip_prefix('#') {
                let code = dec.parse::<u32>().ok()?;
                let ch = char::from_u32(code)?;
                Some(ch.to_string())
            } else {
                None
            }
        }
    }
}

// --- Validación y normalización de URLs ---

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedHttpUrl {
    scheme: &'static str,
    host: String,
    port: Option<u16>,
    remainder: String,
}

fn parse_http_url(raw: &str) -> Option<ParsedHttpUrl> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }

    let (scheme, after_scheme) = if trimmed
        .as_bytes()
        .get(..8)
        .is_some_and(|b| b.eq_ignore_ascii_case(b"https://"))
    {
        ("https", &trimmed[8..])
    } else if trimmed
        .as_bytes()
        .get(..7)
        .is_some_and(|b| b.eq_ignore_ascii_case(b"http://"))
    {
        ("http", &trimmed[7..])
    } else {
        return None;
    };

    let auth_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..auth_end];
    let remainder = &after_scheme[auth_end..];

    if authority.is_empty() {
        return None;
    }

    let host_port = authority
        .rsplit_once('@')
        .map(|(_, hp)| hp)
        .unwrap_or(authority);
    if host_port.is_empty() {
        return None;
    }

    let (host, port) = if host_port.starts_with('[') {
        let close = host_port.find(']')?;
        let host_slice = &host_port[..=close];
        if host_slice.len() <= 2 {
            return None;
        }
        let tail = &host_port[close + 1..];
        let parsed_port = if tail.is_empty() {
            None
        } else {
            let port_str = tail.strip_prefix(':')?;
            if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some(port_str.parse::<u16>().ok()?)
        };
        (host_slice.to_ascii_lowercase(), parsed_port)
    } else if let Some((h, port_str)) = host_port.rsplit_once(':') {
        if h.is_empty() || port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if h.contains(':') {
            return None;
        }
        (h.to_ascii_lowercase(), Some(port_str.parse::<u16>().ok()?))
    } else {
        (host_port.to_ascii_lowercase(), None)
    };

    if host.is_empty()
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains('\\')
        || host.contains('%')
    {
        return None;
    }

    Some(ParsedHttpUrl {
        scheme,
        host,
        port,
        remainder: remainder.to_string(),
    })
}

pub fn normalize_bookmark_url(raw: &str) -> Option<String> {
    let parsed = parse_http_url(raw)?;
    let mut out = String::with_capacity(raw.len());
    out.push_str(parsed.scheme);
    out.push_str("://");
    out.push_str(&parsed.host);
    if let Some(port) = parsed.port {
        out.push(':');
        out.push_str(&port.to_string());
    }
    if parsed.remainder != "/" {
        out.push_str(&parsed.remainder);
    }
    Some(out)
}

pub fn normalize_origin(raw: &str) -> Option<String> {
    let parsed = parse_http_url(raw)?;
    let mut out = String::new();
    out.push_str(parsed.scheme);
    out.push_str("://");
    out.push_str(&parsed.host);
    if let Some(port) = parsed.port {
        let is_default =
            (parsed.scheme == "http" && port == 80) || (parsed.scheme == "https" && port == 443);
        if !is_default {
            out.push(':');
            out.push_str(&port.to_string());
        }
    }
    Some(out)
}

// --- Parser de marcadores Netscape HTML ---

pub fn parse_netscape_bookmarks_html(raw: &str) -> BookmarkParseResult {
    let content = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut items = Vec::new();
    let mut invalid = 0_usize;

    let mut dl_stack: Vec<Option<String>> = Vec::new();
    let mut pending_folder: Option<String> = None;

    let mut in_h3 = false;
    let mut h3_text = String::new();

    let mut in_anchor = false;
    let mut anchor_href: Option<String> = None;
    let mut anchor_text = String::new();

    let bytes = content.as_bytes();
    let mut pos = 0_usize;

    while pos < bytes.len() {
        let Some(rel_lt) = content[pos..].find('<') else {
            let tail = &content[pos..];
            if in_h3 {
                h3_text.push_str(tail);
            } else if in_anchor {
                anchor_text.push_str(tail);
            }
            break;
        };

        let text_chunk = &content[pos..pos + rel_lt];
        if in_h3 {
            h3_text.push_str(text_chunk);
        } else if in_anchor {
            anchor_text.push_str(text_chunk);
        }

        let tag_start = pos + rel_lt + 1;
        if content[tag_start..].starts_with("!--") {
            if let Some(end_rel) = content[tag_start + 3..].find("-->") {
                pos = tag_start + 3 + end_rel + 3;
                continue;
            }
            break;
        }

        let Some(tag_end) = find_tag_end(content, tag_start) else {
            break;
        };
        let raw_tag = content[tag_start..tag_end].trim();
        pos = tag_end + 1;

        if raw_tag.is_empty() || raw_tag.starts_with('!') || raw_tag.starts_with('?') {
            continue;
        }

        let is_closing = raw_tag.starts_with('/');
        let tag_body = raw_tag.trim_start_matches('/').trim();
        let name_end = tag_body
            .find(|c: char| c.is_ascii_whitespace() || c == '/')
            .unwrap_or(tag_body.len());
        let tag_name = tag_body[..name_end].to_ascii_lowercase();
        let attrs = &tag_body[name_end..];

        match (is_closing, tag_name.as_str()) {
            (false, "dl") => {
                dl_stack.push(pending_folder.take());
            }
            (true, "dl") => {
                dl_stack.pop();
            }
            (false, "h3") => {
                in_h3 = true;
                h3_text.clear();
            }
            (true, "h3") => {
                if in_h3 {
                    let decoded = decode_html_entities(&h3_text);
                    let trimmed = decoded.trim();
                    if !trimmed.is_empty() {
                        pending_folder = Some(trimmed.to_string());
                    }
                    in_h3 = false;
                    h3_text.clear();
                }
            }
            (false, "a") => {
                if in_anchor {
                    finalize_anchor(
                        anchor_href.take(),
                        &anchor_text,
                        &dl_stack,
                        &mut items,
                        &mut invalid,
                    );
                }
                in_anchor = true;
                anchor_text.clear();
                anchor_href = extract_html_attr(attrs, "href");
            }
            (true, "a") if in_anchor => {
                finalize_anchor(
                    anchor_href.take(),
                    &anchor_text,
                    &dl_stack,
                    &mut items,
                    &mut invalid,
                );
                in_anchor = false;
                anchor_text.clear();
            }
            _ => {}
        }
    }

    if in_anchor {
        finalize_anchor(
            anchor_href.take(),
            &anchor_text,
            &dl_stack,
            &mut items,
            &mut invalid,
        );
    }

    BookmarkParseResult { items, invalid }
}

// --- Exportador de marcadores Netscape HTML ---

fn escape_html_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn export_netscape_bookmarks_html(items: &[(String, String, String)]) -> String {
    let mut folder_order: Vec<String> = Vec::new();
    let mut grouped: std::collections::HashMap<String, Vec<(String, String)>> =
        std::collections::HashMap::new();

    for (raw_url, raw_title, raw_folder) in items {
        let Some(url) = normalize_bookmark_url(raw_url) else {
            continue;
        };
        let title = {
            let trimmed = raw_title.trim();
            if trimmed.is_empty() {
                url.clone()
            } else {
                trimmed.to_string()
            }
        };
        let folder = {
            let trimmed = raw_folder.trim();
            if trimmed.is_empty() {
                "Bookmarks".to_string()
            } else {
                trimmed.to_string()
            }
        };
        if !grouped.contains_key(&folder) {
            folder_order.push(folder.clone());
        }
        grouped.entry(folder).or_default().push((url, title));
    }

    let mut out = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
<!-- This is an automatically generated file. -->\n\
<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
<TITLE>Bookmarks</TITLE>\n\
<H1>Bookmarks</H1>\n\
<DL><p>\n",
    );

    for folder in folder_order {
        if let Some(entries) = grouped.remove(&folder) {
            out.push_str(&format!(
                "    <DT><H3>{}</H3>\n    <DL><p>\n",
                escape_html_attr(&folder)
            ));
            for (url, title) in entries {
                out.push_str(&format!(
                    "        <DT><A HREF=\"{}\">{}</A>\n",
                    escape_html_attr(&url),
                    escape_html_attr(&title)
                ));
            }
            out.push_str("    </DL><p>\n");
        }
    }

    out.push_str("</DL><p>\n");
    out
}

fn finalize_anchor(
    raw_href: Option<String>,
    raw_text: &str,
    dl_stack: &[Option<String>],
    items: &mut Vec<ImportedBookmark>,
    invalid: &mut usize,
) {
    let Some(href_attr) = raw_href else {
        *invalid += 1;
        return;
    };
    let decoded_href = decode_html_entities(&href_attr);
    let Some(url) = normalize_bookmark_url(&decoded_href) else {
        *invalid += 1;
        return;
    };
    let decoded_title = decode_html_entities(raw_text);
    let trimmed_title = decoded_title.trim();
    let title = if trimmed_title.is_empty() {
        url.clone()
    } else {
        trimmed_title.to_string()
    };
    let folder = dl_stack
        .iter()
        .rev()
        .flatten()
        .next()
        .cloned()
        .unwrap_or_else(|| "imported".to_string());
    items.push(ImportedBookmark { url, title, folder });
}

fn find_tag_end(content: &str, start: usize) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (offset, ch) in content[start..].char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch == '>' {
            return Some(start + offset);
        }
    }
    None
}

fn extract_html_attr(attrs: &str, target: &str) -> Option<String> {
    let mut chars = attrs.char_indices().peekable();
    while let Some((_, ch)) = chars.peek().copied() {
        if ch.is_ascii_whitespace() {
            chars.next();
            continue;
        }
        let name_start = chars.peek().map(|(i, _)| *i)?;
        let mut name_end = name_start;
        while let Some((i, c)) = chars.peek().copied() {
            if c.is_ascii_whitespace() || c == '=' || c == '/' {
                break;
            }
            name_end = i + c.len_utf8();
            chars.next();
        }
        let attr_name = &attrs[name_start..name_end];
        while let Some((_, c)) = chars.peek().copied() {
            if c.is_ascii_whitespace() {
                chars.next();
            } else {
                break;
            }
        }
        let value = if matches!(chars.peek(), Some((_, '='))) {
            chars.next();
            while let Some((_, c)) = chars.peek().copied() {
                if c.is_ascii_whitespace() {
                    chars.next();
                } else {
                    break;
                }
            }
            match chars.peek().copied() {
                Some((q_idx, q @ ('"' | '\''))) => {
                    chars.next();
                    let val_start = q_idx + 1;
                    let mut val_end = val_start;
                    for (i, c) in chars.by_ref() {
                        if c == q {
                            break;
                        }
                        val_end = i + c.len_utf8();
                    }
                    attrs[val_start..val_end].to_string()
                }
                Some((v_idx, _)) => {
                    let mut val_end = v_idx;
                    while let Some((i, c)) = chars.peek().copied() {
                        if c.is_ascii_whitespace() {
                            break;
                        }
                        val_end = i + c.len_utf8();
                        chars.next();
                    }
                    attrs[v_idx..val_end].to_string()
                }
                None => String::new(),
            }
        } else {
            String::new()
        };

        if attr_name.eq_ignore_ascii_case(target) {
            return Some(value);
        }
    }
    None
}

// --- Parser RFC-4180 de contraseñas CSV ---

pub fn parse_chrome_passwords_csv(raw: &str) -> Result<PasswordParseResult, String> {
    let content = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let rows = parse_rfc4180_csv(content)?;
    let Some((header, data_rows)) = rows.split_first() else {
        return Err("CSV file is empty".to_string());
    };

    let mut url_col: Option<usize> = None;
    let mut user_col: Option<usize> = None;
    let mut pass_col: Option<usize> = None;

    for (idx, name) in header.iter().enumerate() {
        match name.trim().to_ascii_lowercase().as_str() {
            "url" => url_col = Some(idx),
            "username" => user_col = Some(idx),
            "password" => pass_col = Some(idx),
            _ => {}
        }
    }

    let url_idx = url_col.ok_or_else(|| "CSV is missing required 'url' column".to_string())?;
    let pass_idx =
        pass_col.ok_or_else(|| "CSV is missing required 'password' column".to_string())?;

    let mut items = Vec::new();
    let mut invalid = 0_usize;

    for row in data_rows {
        if row.iter().all(|cell| cell.trim().is_empty()) {
            continue;
        }
        let raw_url = row.get(url_idx).map(String::as_str).unwrap_or("");
        let username = user_col
            .and_then(|idx| row.get(idx))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let password = row
            .get(pass_idx)
            .map(String::as_str)
            .unwrap_or("")
            .to_string();

        if password.is_empty() {
            invalid += 1;
            continue;
        }
        let Some(origin) = normalize_origin(raw_url) else {
            invalid += 1;
            continue;
        };
        items.push(ImportedPassword {
            origin,
            username,
            password,
        });
    }

    Ok(PasswordParseResult { items, invalid })
}

fn parse_rfc4180_csv(input: &str) -> Result<Vec<Vec<String>>, String> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut chars = input.chars().peekable();
    let mut in_quotes = false;
    let mut at_field_start = true;

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else {
            match ch {
                '"' if at_field_start => {
                    in_quotes = true;
                    at_field_start = false;
                }
                ',' => {
                    row.push(std::mem::take(&mut field));
                    at_field_start = true;
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                    at_field_start = true;
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                    at_field_start = true;
                }
                other => {
                    field.push(other);
                    at_field_start = false;
                }
            }
        }
    }

    if in_quotes {
        return Err("Malformed CSV: unclosed quoted field".to_string());
    }

    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }

    Ok(rows)
}

// --- Pruebas unitarias de importadores ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_netscape_html_with_nested_folders_and_entities() {
        let html = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=UTF-8">
<TITLE>Bookmarks</TITLE>
<H1>Bookmarks</H1>
<DL><p>
    <DT><A HREF="https://ROOT.example.com/">Root &amp; Home</A>
    <DT><H3 ADD_DATE="1">Bookmarks &amp; Bar</H3>
    <DL><p>
        <DT><A HREF='https://Example.COM/search?a=1&amp;b=2'>Search &lt;1&gt; &quot;Test&quot; &#39;ok&#x27; &#65;</A>
        <DT><H3>Dev</H3>
        <DL><p>
            <DT><a href=https://docs.rs/tokio/>Tokio Docs</a>
        </DL><p>
        <DT><A HREF="https://back.example.org">Back to Bar</A>
    </DL><p>
</DL><p>"#;

        let result = parse_netscape_bookmarks_html(html);
        assert_eq!(result.invalid, 0);
        assert_eq!(result.items.len(), 4);
        assert_eq!(
            result.items[0],
            ImportedBookmark {
                url: "https://root.example.com".to_string(),
                title: "Root & Home".to_string(),
                folder: "imported".to_string(),
            }
        );
        assert_eq!(
            result.items[1],
            ImportedBookmark {
                url: "https://example.com/search?a=1&b=2".to_string(),
                title: "Search <1> \"Test\" 'ok' A".to_string(),
                folder: "Bookmarks & Bar".to_string(),
            }
        );
        assert_eq!(
            result.items[2],
            ImportedBookmark {
                url: "https://docs.rs/tokio/".to_string(),
                title: "Tokio Docs".to_string(),
                folder: "Dev".to_string(),
            }
        );
        assert_eq!(
            result.items[3],
            ImportedBookmark {
                url: "https://back.example.org".to_string(),
                title: "Back to Bar".to_string(),
                folder: "Bookmarks & Bar".to_string(),
            }
        );
    }

    #[test]
    fn rejects_dangerous_and_malformed_bookmark_schemes() {
        let html = r#"
<DL><p>
  <DT><A HREF="javascript:alert(1)">XSS</A>
  <DT><A HREF="data:text/html,<script>alert(1)</script>">Data</A>
  <DT><A HREF="file:///C:/Windows/System32">File</A>
  <DT><A HREF="chrome://settings">Chrome</A>
  <DT><A HREF="edge://flags">Edge</A>
  <DT><A HREF="about:blank">About</A>
  <DT><A HREF="not a url">Bad</A>
  <DT><A HREF="http://">EmptyHost</A>
  <DT><A>MissingHref</A>
  <DT><A HREF="http://LOCALHOST:8080/">Localhost</A>
  <DT><A HREF="https://valid.example.com/path/"></A>
</DL><p>"#;
        let result = parse_netscape_bookmarks_html(html);
        assert_eq!(result.invalid, 9);
        assert_eq!(result.items.len(), 2);
        assert_eq!(result.items[0].url, "http://localhost:8080");
        assert_eq!(result.items[1].url, "https://valid.example.com/path/");
        assert_eq!(result.items[1].title, "https://valid.example.com/path/");
    }

    #[test]
    fn parses_rfc4180_chrome_csv_with_bom_quotes_multiline_and_reordered_cols() {
        let csv = "\u{feff}Password,NOTE,URL,Username\r\n\
\"p@ss,\"\"word\"\"\",\"line1\r\nline2, still note\",https://GitHub.COM:443/login,nel@example.com\r\n\
secret123,,http://localhost:8080/auth,\r\n\
,missing pass,https://example.com,user\r\n\
pw,bad scheme,chrome://settings,user\r\n\
pw,bad url,not-a-url,user\r\n";

        let result = parse_chrome_passwords_csv(csv).unwrap();
        assert_eq!(result.invalid, 3);
        assert_eq!(result.items.len(), 2);
        assert_eq!(
            result.items[0],
            ImportedPassword {
                origin: "https://github.com".to_string(),
                username: "nel@example.com".to_string(),
                password: "p@ss,\"word\"".to_string(),
            }
        );
        assert_eq!(
            result.items[1],
            ImportedPassword {
                origin: "http://localhost:8080".to_string(),
                username: String::new(),
                password: "secret123".to_string(),
            }
        );
    }

    #[test]
    fn parses_standard_chrome_edge_firefox_csv_header() {
        let csv = "name,url,username,password\n\
Example,https://example.com/login,alice@example.com,s3cr3t!\n\
GitHub,https://github.com/session,alice,ghp_token\n";
        let result = parse_chrome_passwords_csv(csv).unwrap();
        assert_eq!(result.invalid, 0);
        assert_eq!(result.items.len(), 2);
        assert_eq!(
            result.items[0],
            ImportedPassword {
                origin: "https://example.com".to_string(),
                username: "alice@example.com".to_string(),
                password: "s3cr3t!".to_string(),
            }
        );
        assert_eq!(result.items[1].origin, "https://github.com");
        assert_eq!(MAX_PASSWORDS_CSV_BYTES, 10 * 1024 * 1024);
    }

    #[test]
    fn csv_requires_url_and_password_columns_and_closed_quotes() {
        assert!(parse_chrome_passwords_csv("name,username,password\na,b,c").is_err());
        assert!(parse_chrome_passwords_csv("name,url,username\na,https://e.com,b").is_err());
        assert!(
            parse_chrome_passwords_csv("url,username,password\n\"https://e.com,user,pw").is_err()
        );
        assert!(parse_chrome_passwords_csv("").is_err());
    }

    #[test]
    fn read_import_file_enforces_size_limit() {
        let path = std::env::temp_dir().join(format!("navito_imp_test_{}.csv", std::process::id()));
        fs::write(&path, "url,password\nhttps://example.com,abc").unwrap();
        assert!(read_import_file_utf8(&path, 10).is_err());
        let text = read_import_file_utf8(&path, MAX_BOOKMARKS_HTML_BYTES).unwrap();
        assert!(text.contains("https://example.com"));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn decode_html_entities_is_single_pass() {
        assert_eq!(decode_html_entities("&amp;lt;"), "&lt;");
        assert_eq!(decode_html_entities("&#x27;&#39;&quot;"), "''\"");
        assert_eq!(decode_html_entities("a & b; c"), "a & b; c");
    }

    #[test]
    fn normalizes_urls_and_origins() {
        assert_eq!(
            normalize_bookmark_url("HTTPS://Example.COM/"),
            Some("https://example.com".to_string())
        );
        assert_eq!(
            normalize_bookmark_url("https://Example.COM/a/b/"),
            Some("https://example.com/a/b/".to_string())
        );
        assert_eq!(
            normalize_bookmark_url("https://Example.COM/?q=1"),
            Some("https://example.com/?q=1".to_string())
        );
        assert_eq!(
            normalize_origin("https://Example.COM:443/login?next=/"),
            Some("https://example.com".to_string())
        );
        assert_eq!(
            normalize_origin("http://Example.COM:80/login"),
            Some("http://example.com".to_string())
        );
        assert_eq!(
            normalize_origin("http://127.0.0.1:9000/admin"),
            Some("http://127.0.0.1:9000".to_string())
        );
    }

    #[test]
    fn handles_multibyte_utf8_at_scheme_boundary_without_panicking() {
        for sample in ["aaaaaaaé", "aaaaaaé", "https:/é", "https://", "http://"] {
            assert_eq!(normalize_bookmark_url(sample), None, "sample: {sample}");
            assert_eq!(normalize_origin(sample), None, "sample: {sample}");
        }
        assert_eq!(
            normalize_bookmark_url("http://é"),
            Some("http://é".to_string())
        );
        assert_eq!(
            normalize_origin("http://é"),
            Some("http://é".to_string())
        );
        assert_eq!(
            normalize_bookmark_url("https://example.com/café"),
            Some("https://example.com/café".to_string())
        );
    }

    #[test]
    fn exports_netscape_bookmarks_html_roundtrip_escapes_xss_and_drops_unsafe_schemes() {
        let input = vec![
            (
                "https://rust-lang.org/".to_string(),
                "Rust <Lang> & \"Friends\"".to_string(),
                "Dev & Docs".to_string(),
            ),
            (
                "https://example.com/".to_string(),
                "Root".to_string(),
                "   ".to_string(),
            ),
            (
                "javascript:alert(1)".to_string(),
                "XSS".to_string(),
                "Evil".to_string(),
            ),
            (
                "file:///C:/Windows/win.ini".to_string(),
                "Local".to_string(),
                "Evil".to_string(),
            ),
            (
                "http://localhost:8080/dashboard".to_string(),
                "Localhost".to_string(),
                "Dev & Docs".to_string(),
            ),
        ];

        let html = export_netscape_bookmarks_html(&input);
        assert!(html.starts_with("<!DOCTYPE NETSCAPE-Bookmark-file-1>\n"));
        assert!(!html.contains("javascript:"));
        assert!(!html.contains("file://"));
        assert!(html.contains("&lt;Lang&gt; &amp; &quot;Friends&quot;"));
        assert!(html.contains("<H3>Bookmarks</H3>"));
        assert_eq!(MAX_BOOKMARKS_HTML_BYTES, 10 * 1024 * 1024);

        let parsed = parse_netscape_bookmarks_html(&html);
        assert_eq!(parsed.invalid, 0);
        assert_eq!(parsed.items.len(), 3);
        assert_eq!(parsed.items[0].url, "https://rust-lang.org");
        assert_eq!(parsed.items[0].title, "Rust <Lang> & \"Friends\"");
        assert_eq!(parsed.items[0].folder, "Dev & Docs");
        assert_eq!(parsed.items[1].url, "http://localhost:8080/dashboard");
        assert_eq!(parsed.items[1].folder, "Dev & Docs");
        assert_eq!(parsed.items[2].url, "https://example.com");
        assert_eq!(parsed.items[2].folder, "Bookmarks");
    }
}
