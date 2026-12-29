// --- Motor de búsqueda, bangs y calculadora sin IA ---

use std::collections::HashSet;

use crate::browser::APP_NEWTAB_URL;
use crate::ipc::{SearchResult, SearchSource};
use crate::storage::Storage;

const MAX_MATH_DEPTH: usize = 32;

struct BangEntry {
    trigger: &'static str,
    label: &'static str,
    home_url: &'static str,
    search_template: &'static str,
}

const BANGS: [BangEntry; 6] = [
    BangEntry {
        trigger: "!g",
        label: "Google",
        home_url: "https://www.google.com",
        search_template: "https://www.google.com/search?q={query}",
    },
    BangEntry {
        trigger: "!yt",
        label: "YouTube",
        home_url: "https://www.youtube.com",
        search_template: "https://www.youtube.com/results?search_query={query}",
    },
    BangEntry {
        trigger: "!gh",
        label: "GitHub",
        home_url: "https://github.com",
        search_template: "https://github.com/search?q={query}",
    },
    BangEntry {
        trigger: "!w",
        label: "Wikipedia",
        home_url: "https://es.wikipedia.org",
        search_template: "https://es.wikipedia.org/w/index.php?search={query}",
    },
    BangEntry {
        trigger: "!tg",
        label: "Telegram Web",
        home_url: "https://web.telegram.org",
        search_template: "https://web.telegram.org",
    },
    BangEntry {
        trigger: "!ddg",
        label: "DuckDuckGo",
        home_url: "https://duckduckgo.com",
        search_template: "https://duckduckgo.com/?q={query}",
    },
];

pub fn build_search_url(query: &str, engine: &str, custom_url: Option<&str>) -> String {
    let encoded = encode_query_component(query);
    let normalized = engine.trim().to_ascii_lowercase();
    let template = match normalized.as_str() {
        "duckduckgo" => "https://duckduckgo.com/?q=%s",
        "brave" => "https://search.brave.com/search?q=%s",
        "startpage" => "https://www.startpage.com/sp/search?query=%s",
        "qwant" => "https://www.qwant.com/?q=%s",
        "bing" => "https://www.bing.com/search?q=%s",
        "ecosia" => "https://www.ecosia.org/search?q=%s",
        "custom" => {
            if let Some(url) = custom_url
                && crate::security::is_valid_custom_search_url(url)
            {
                return url.trim().replace("%s", &encoded);
            }
            "https://www.google.com/search?q=%s"
        }
        _ => "https://www.google.com/search?q=%s",
    };
    template.replace("%s", &encoded)
}

fn engine_display_name(engine: &str) -> &'static str {
    match engine.trim().to_ascii_lowercase().as_str() {
        "duckduckgo" => "DuckDuckGo",
        "brave" => "Brave Search",
        "startpage" => "Startpage",
        "qwant" => "Qwant",
        "bing" => "Bing",
        "ecosia" => "Ecosia",
        "custom" => "Custom",
        _ => "Google",
    }
}

pub struct SearchEngine {
    engine_name: String,
    custom_url: String,
}

impl Default for SearchEngine {
    fn default() -> Self {
        Self {
            engine_name: "google".to_string(),
            custom_url: String::new(),
        }
    }
}

impl SearchEngine {
    // --- Resolución de entradas ---

    pub fn set_engine(&mut self, engine: &str, custom_url: &str) {
        let normalized = engine.trim().to_ascii_lowercase();
        self.engine_name = match normalized.as_str() {
            "google" | "duckduckgo" | "brave" | "startpage" | "qwant" | "bing" | "ecosia"
            | "custom" => normalized,
            _ => "google".to_string(),
        };
        if crate::security::is_valid_custom_search_url(custom_url) {
            self.custom_url = custom_url.trim().to_string();
        } else {
            self.custom_url.clear();
            if self.engine_name == "custom" {
                self.engine_name = "google".to_string();
            }
        }
    }

    pub fn resolve_input(&self, raw: &str) -> String {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return APP_NEWTAB_URL.to_string();
        }
        if trimmed.eq_ignore_ascii_case("newtab")
            || trimmed.eq_ignore_ascii_case("app://newtab")
            || trimmed.eq_ignore_ascii_case("app://newtab/")
        {
            return APP_NEWTAB_URL.to_string();
        }
        if let Some((_, bang_url)) = resolve_bang(trimmed) {
            return bang_url;
        }
        if has_scheme(trimmed) {
            return trimmed.to_string();
        }
        if looks_like_url(trimmed) {
            return format!("https://{trimmed}");
        }
        self.build_search_url(trimmed)
    }

    pub fn build_search_url(&self, query: &str) -> String {
        let custom = if self.custom_url.is_empty() {
            None
        } else {
            Some(self.custom_url.as_str())
        };
        build_search_url(query, &self.engine_name, custom)
    }

    pub fn inline_autocomplete(&self, storage: &Storage, raw_prefix: &str) -> Option<String> {
        let trimmed = raw_prefix.trim();
        if trimmed.len() < 2 || trimmed.contains(' ') || trimmed.starts_with('!') {
            return None;
        }
        storage.autocomplete_domain_or_url(trimmed).ok().flatten()
    }

    // --- Pipeline de sugerencias ---

    pub fn query(&self, storage: &Storage, raw_query: &str, limit: usize) -> Vec<SearchResult> {
        let trimmed = raw_query.trim();
        let mut results = Vec::new();

        if let Some(calc_result) = evaluate_math_suggestion(trimmed) {
            results.push(calc_result);
        }

        results.extend(self.search_shortcuts(storage, trimmed, limit));
        results.extend(self.search_history(storage, trimmed, limit));

        if let Some(suggestion) = self.build_fallback_suggestion(trimmed) {
            results.push(suggestion);
        }

        self.rank_and_dedupe(results, limit)
    }

    pub fn search_shortcuts(
        &self,
        storage: &Storage,
        query: &str,
        limit: usize,
    ) -> Vec<SearchResult> {
        let needle = query.to_lowercase();
        let shortcuts = match storage.get_shortcuts() {
            Ok(items) => items,
            Err(_) => return Vec::new(),
        };

        shortcuts
            .into_iter()
            .filter_map(|item| {
                let title_lower = item.title.to_lowercase();
                let url_lower = item.url.to_lowercase();
                let score = if needle.is_empty() {
                    2.0
                } else if title_lower.starts_with(&needle) {
                    6.0
                } else if title_lower.contains(&needle) || url_lower.contains(&needle) {
                    4.0
                } else {
                    return None;
                };
                Some(SearchResult {
                    title: item.title,
                    url: item.url,
                    source: SearchSource::Shortcut,
                    score,
                })
            })
            .take(limit)
            .collect()
    }

    pub fn search_history(
        &self,
        storage: &Storage,
        query: &str,
        limit: usize,
    ) -> Vec<SearchResult> {
        let mut combined = storage
            .search_bookmarks_fts(query, limit)
            .unwrap_or_default();
        let history = storage.search_history_fts(query, limit).unwrap_or_default();
        combined.extend(history);
        combined
    }

    pub fn build_fallback_suggestion(&self, query: &str) -> Option<SearchResult> {
        if query.is_empty() {
            return None;
        }
        if let Some((label, url)) = resolve_bang(query) {
            return Some(SearchResult {
                title: label,
                url,
                source: SearchSource::WebSuggestion,
                score: 20.0,
            });
        }
        if has_scheme(query) || looks_like_url(query) {
            let url = self.resolve_input(query);
            return Some(SearchResult {
                title: format!("Go to {query}"),
                url,
                source: SearchSource::WebSuggestion,
                score: 8.0,
            });
        }
        let target_url = self.build_search_url(query);
        let label = engine_display_name(&self.engine_name);
        Some(SearchResult {
            title: format!("Search {label}: {query}"),
            url: target_url,
            source: SearchSource::WebSuggestion,
            score: 0.2,
        })
    }

    pub fn rank_and_dedupe(
        &self,
        mut results: Vec<SearchResult>,
        limit: usize,
    ) -> Vec<SearchResult> {
        results.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let mut seen = HashSet::new();
        let mut out = Vec::with_capacity(limit.min(results.len()));
        for item in results {
            let key = item.url.to_lowercase();
            if seen.insert(key) {
                out.push(item);
                if out.len() >= limit {
                    break;
                }
            }
        }
        out
    }
}

// --- Resolución de bangs ---

fn resolve_bang(input: &str) -> Option<(String, String)> {
    let trimmed = input.trim();
    let (token, rest) = match trimmed.split_once(char::is_whitespace) {
        Some((head, tail)) => (head, tail.trim()),
        None => (trimmed, ""),
    };

    let lower = token.to_ascii_lowercase();
    let entry = BANGS.iter().find(|item| item.trigger == lower)?;

    if rest.is_empty() || entry.trigger == "!tg" {
        let label = if rest.is_empty() {
            format!("Open {}", entry.label)
        } else {
            format!("Open {} ({rest})", entry.label)
        };
        return Some((label, entry.home_url.to_string()));
    }

    let encoded = encode_query_component(rest);
    let url = entry.search_template.replace("{query}", &encoded);
    Some((format!("{} — {rest}", entry.label), url))
}

// --- Evaluador aritmético seguro (+, -, *, /, paréntesis) ---

fn evaluate_math_suggestion(input: &str) -> Option<SearchResult> {
    let value = evaluate_math_expression(input)?;
    let formatted = format_number(value);
    Some(SearchResult {
        title: format!("= {formatted}"),
        url: format!("calc:{formatted}"),
        source: SearchSource::WebSuggestion,
        score: 100.0,
    })
}

pub fn evaluate_math_expression(input: &str) -> Option<f64> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '*' | '/' | '(' | ')' | '.' | ' '))
    {
        return None;
    }

    let mut parser = MathParser {
        bytes: trimmed.as_bytes(),
        pos: 0,
        depth: 0,
        has_operator: false,
    };
    let value = parser.parse_expr()?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() || !parser.has_operator || !value.is_finite() {
        return None;
    }
    Some(value)
}

struct MathParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
    has_operator: bool,
}

impl<'a> MathParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos] == b' ' {
            self.pos += 1;
        }
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut left = self.parse_term()?;
        loop {
            self.skip_ws();
            match self.bytes.get(self.pos).copied() {
                Some(b'+') => {
                    self.pos += 1;
                    self.has_operator = true;
                    left += self.parse_term()?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    self.has_operator = true;
                    left -= self.parse_term()?;
                }
                _ => break,
            }
        }
        Some(left)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut left = self.parse_factor()?;
        loop {
            self.skip_ws();
            match self.bytes.get(self.pos).copied() {
                Some(b'*') => {
                    self.pos += 1;
                    self.has_operator = true;
                    left *= self.parse_factor()?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    self.has_operator = true;
                    let divisor = self.parse_factor()?;
                    if divisor == 0.0 {
                        return None;
                    }
                    left /= divisor;
                }
                _ => break,
            }
        }
        Some(left)
    }

    fn parse_factor(&mut self) -> Option<f64> {
        if self.depth >= MAX_MATH_DEPTH {
            return None;
        }
        self.depth += 1;
        self.skip_ws();

        let result = match self.bytes.get(self.pos).copied() {
            Some(b'+') => {
                self.pos += 1;
                self.parse_factor()
            }
            Some(b'-') => {
                self.pos += 1;
                self.parse_factor().map(|v| -v)
            }
            Some(b'(') => {
                self.pos += 1;
                let inner = self.parse_expr()?;
                self.skip_ws();
                if self.bytes.get(self.pos).copied() != Some(b')') {
                    return None;
                }
                self.pos += 1;
                Some(inner)
            }
            _ => self.parse_number(),
        };

        self.depth -= 1;
        result
    }

    fn parse_number(&mut self) -> Option<f64> {
        let start = self.pos;
        let mut has_digit = false;
        let mut has_dot = false;

        while let Some(b) = self.bytes.get(self.pos).copied() {
            if b.is_ascii_digit() {
                has_digit = true;
                self.pos += 1;
            } else if b == b'.' && !has_dot {
                has_dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }

        if !has_digit {
            return None;
        }
        let slice = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        slice.parse::<f64>().ok()
    }
}

fn format_number(value: f64) -> String {
    if (value - value.round()).abs() < 1e-10 && value.abs() < 1e15 {
        return format!("{}", value.round() as i64);
    }
    let raw = format!("{value:.8}");
    raw.trim_end_matches('0').trim_end_matches('.').to_string()
}

// --- Utilidades de parseo de URL ---

fn has_scheme(input: &str) -> bool {
    let lower = input.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("app://")
        || lower.starts_with("file://")
        || lower.starts_with("about:")
}

fn looks_like_url(input: &str) -> bool {
    if input.contains(' ') {
        return false;
    }
    let lower = input.to_ascii_lowercase();
    if lower.starts_with("localhost") || lower.starts_with("127.0.0.1") {
        return true;
    }
    let host_part = input.split('/').next().unwrap_or(input);
    if let Some((_, tld)) = host_part.rsplit_once('.') {
        let tld_clean = tld.split(':').next().unwrap_or(tld);
        return tld_clean.len() >= 2 && tld_clean.chars().all(|c| c.is_ascii_alphabetic());
    }
    false
}

pub fn encode_query_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            other => {
                out.push('%');
                out.push(hex_upper(other >> 4));
                out.push(hex_upper(other & 0x0F));
            }
        }
    }
    out
}

fn hex_upper(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        10..=15 => (b'A' + (nibble - 10)) as char,
        _ => '0',
    }
}

// --- Pruebas unitarias de bangs y calculadora ---

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_bangs_urls_and_google_default() {
        let engine = SearchEngine::default();
        assert_eq!(
            engine.resolve_input("!g rust wry"),
            "https://www.google.com/search?q=rust+wry"
        );
        assert_eq!(
            engine.resolve_input("!yt lofi beats"),
            "https://www.youtube.com/results?search_query=lofi+beats"
        );
        assert_eq!(
            engine.resolve_input("!gh tauri-apps/wry"),
            "https://github.com/search?q=tauri-apps%2Fwry"
        );
        assert_eq!(
            engine.resolve_input("!w rust"),
            "https://es.wikipedia.org/w/index.php?search=rust"
        );
        assert_eq!(engine.resolve_input("!tg"), "https://web.telegram.org");
        assert_eq!(
            engine.resolve_input("!ddg privacy"),
            "https://duckduckgo.com/?q=privacy"
        );
        assert_eq!(
            engine.resolve_input("rust-lang.org"),
            "https://rust-lang.org"
        );
        assert_eq!(
            engine.resolve_input("navegador rust"),
            "https://www.google.com/search?q=navegador+rust"
        );
    }

    #[test]
    fn evaluates_safe_math_expressions() {
        assert_eq!(evaluate_math_expression("2 + 2 * 3"), Some(8.0));
        assert_eq!(evaluate_math_expression("(2 + 2) * 3"), Some(12.0));
        assert_eq!(evaluate_math_expression("10.5 / 2"), Some(5.25));
        assert_eq!(evaluate_math_expression("-4 + 9"), Some(5.0));
        assert_eq!(evaluate_math_expression("10 / 0"), None);
        assert_eq!(evaluate_math_expression("42"), None);
        assert_eq!(evaluate_math_expression("hello + world"), None);
    }

    #[test]
    fn autocompletes_most_visited_prefix() {
        let storage = Storage::open_in_memory().unwrap();
        storage
            .record_visit("https://www.youtube.com/watch?v=1", "YouTube")
            .unwrap();
        storage
            .record_visit("https://www.youtube.com/watch?v=2", "YouTube")
            .unwrap();
        storage
            .record_visit("https://younique.example.com", "Younique")
            .unwrap();
        let engine = SearchEngine::default();
        assert_eq!(
            engine.inline_autocomplete(&storage, "you"),
            Some("youtube.com".to_string())
        );
        assert_eq!(engine.inline_autocomplete(&storage, "y"), None);
        assert_eq!(engine.inline_autocomplete(&storage, "zzz"), None);
    }

    #[test]
    fn builds_search_urls_for_all_engines_and_custom_validation() {
        assert_eq!(
            build_search_url("rust lang", "google", None),
            "https://www.google.com/search?q=rust+lang"
        );
        assert_eq!(
            build_search_url("rust lang", "duckduckgo", None),
            "https://duckduckgo.com/?q=rust+lang"
        );
        assert_eq!(
            build_search_url("rust lang", "brave", None),
            "https://search.brave.com/search?q=rust+lang"
        );
        assert_eq!(
            build_search_url("rust lang", "startpage", None),
            "https://www.startpage.com/sp/search?query=rust+lang"
        );
        assert_eq!(
            build_search_url("rust lang", "qwant", None),
            "https://www.qwant.com/?q=rust+lang"
        );
        assert_eq!(
            build_search_url("rust lang", "bing", None),
            "https://www.bing.com/search?q=rust+lang"
        );
        assert_eq!(
            build_search_url("rust lang", "ecosia", None),
            "https://www.ecosia.org/search?q=rust+lang"
        );
        assert_eq!(
            build_search_url(
                "rust/wry",
                "custom",
                Some("https://kagi.com/search?q=%s")
            ),
            "https://kagi.com/search?q=rust%2Fwry"
        );
        assert_eq!(
            build_search_url("rust", "custom", Some("http://insecure.example/?q=%s")),
            "https://www.google.com/search?q=rust"
        );
    }
}
