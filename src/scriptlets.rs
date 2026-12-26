// --- Motor de Visual Scriptlets por dominio ---

use crate::ipc::SiteScriptlets;

pub const MAX_CUSTOM_CSS_BYTES: usize = 16 * 1024;

pub const HIDE_SHORTS_CSS: &str = r#"
ytd-reel-shelf-renderer,
ytd-rich-shelf-renderer[is-shorts],
ytd-rich-section-renderer:has(ytd-rich-shelf-renderer[is-shorts]),
ytd-guide-entry-renderer:has(a[href="/shorts"]),
ytd-guide-entry-renderer:has(a[title="Shorts"]),
ytd-mini-guide-entry-renderer[aria-label="Shorts"],
ytd-mini-guide-entry-renderer:has(a[href="/shorts"]),
ytd-video-renderer:has(a[href^="/shorts/"]),
ytd-grid-video-renderer:has(a[href^="/shorts/"]),
ytd-compact-video-renderer:has(a[href^="/shorts/"]),
ytd-reel-item-renderer,
ytm-reel-shelf-renderer,
ytm-pivot-bar-item-renderer:has(div.pivot-shorts),
a[title="Shorts"],
ytd-rich-item-renderer:has(a[href^="/shorts/"]) {
  display: none !important;
}
"#;

pub const FORCE_DARK_CSS: &str = r#"
html {
  filter: invert(0.92) hue-rotate(180deg) !important;
  background: #111 !important;
}
img,
video,
picture,
canvas,
svg,
iframe,
[style*="background-image"] {
  filter: invert(1) hue-rotate(180deg) !important;
}
"#;

pub const CLEAN_MODE_CSS: &str = r#"
aside:not([role="main"]),
[class*="cookie-banner"],
[class*="cookie-consent"],
[id*="cookie-banner"],
[id*="cookie-consent"],
[class*="newsletter-popup"],
[class*="newsletter-modal"],
[class*="subscribe-banner"],
[class*="paywall-banner"],
[class*="sticky-banner"],
[class*="floating-banner"],
[aria-label*="cookie" i],
[aria-label*="newsletter" i] {
  display: none !important;
}
"#;

pub fn has_any_enabled(config: &SiteScriptlets) -> bool {
    config.hide_shorts
        || config.force_dark
        || config.clean_mode
        || !config.custom_css.trim().is_empty()
}

pub fn truncate_utf8_safe(input: &str, max_bytes: usize) -> &str {
    if input.len() <= max_bytes {
        return input;
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    &input[..end]
}

pub fn sanitize_custom_css(raw: &str) -> String {
    let cleaned: String = raw.chars().filter(|c| *c != '\0').collect();
    let neutralized = neutralize_closing_style_tags(&cleaned);
    truncate_utf8_safe(&neutralized, MAX_CUSTOM_CSS_BYTES).to_string()
}

fn neutralize_closing_style_tags(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'/' {
                let mut k = j + 1;
                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k + 5 <= bytes.len() && bytes[k..k + 5].eq_ignore_ascii_case(b"style") {
                    out.push_str("<\\/");
                    i = k;
                    continue;
                }
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

pub fn build_live_apply_script(config: &SiteScriptlets) -> String {
    let sanitized_custom = sanitize_custom_css(&config.custom_css);
    let shorts_css = serde_json::to_string(HIDE_SHORTS_CSS).unwrap_or_else(|_| "\"\"".to_string());
    let dark_css = serde_json::to_string(FORCE_DARK_CSS).unwrap_or_else(|_| "\"\"".to_string());
    let clean_css = serde_json::to_string(CLEAN_MODE_CSS).unwrap_or_else(|_| "\"\"".to_string());
    let custom_css =
        serde_json::to_string(&sanitized_custom).unwrap_or_else(|_| "\"\"".to_string());

    let hide_shorts = if config.hide_shorts { "true" } else { "false" };
    let force_dark = if config.force_dark { "true" } else { "false" };
    let clean_mode = if config.clean_mode { "true" } else { "false" };
    let custom_enabled = if !sanitized_custom.trim().is_empty() {
        "true"
    } else {
        "false"
    };

    format!(
        r#"(() => {{
  const setStyle = (id, enabled, css) => {{
    let el = document.getElementById(id);
    if (!enabled || !css) {{
      if (el && el.parentNode) el.parentNode.removeChild(el);
      return;
    }}
    if (!el) {{
      el = document.createElement("style");
      el.id = id;
      const root = document.head || document.documentElement;
      if (root) root.appendChild(el);
    }}
    if (el.textContent !== css) el.textContent = css;
  }};
  const applyShortsFilter = () => {{
    const host = (location.hostname || "").toLowerCase();
    const isYt = host === "youtube.com" || host.endsWith(".youtube.com");
    if (!isYt) return;
    const links = document.querySelectorAll('a[href^="/shorts/"], a[href="/shorts"]');
    for (let i = 0; i < links.length; i += 1) {{
      const card = links[i].closest("ytd-rich-item-renderer, ytd-video-renderer, ytd-grid-video-renderer, ytd-compact-video-renderer, ytd-reel-shelf-renderer, ytd-guide-entry-renderer, ytd-mini-guide-entry-renderer, ytm-reel-shelf-renderer");
      if (card) card.style.setProperty("display", "none", "important");
    }}
  }};
  const restoreShortsFilter = () => {{
    const nodes = document.querySelectorAll("ytd-rich-item-renderer, ytd-video-renderer, ytd-grid-video-renderer, ytd-compact-video-renderer, ytd-reel-shelf-renderer, ytd-guide-entry-renderer, ytd-mini-guide-entry-renderer, ytm-reel-shelf-renderer");
    for (let i = 0; i < nodes.length; i += 1) {{
      if (nodes[i].style.display === "none") nodes[i].style.removeProperty("display");
    }}
  }};

  const hideShorts = {hide_shorts};
  setStyle("navito-scriptlet-shorts", hideShorts, {shorts_css});
  setStyle("navito-scriptlet-dark", {force_dark}, {dark_css});
  setStyle("navito-scriptlet-clean", {clean_mode}, {clean_css});
  setStyle("navito-scriptlet-custom", {custom_enabled}, {custom_css});

  if (window.__navitoShortsObserver) {{
    try {{ window.__navitoShortsObserver.disconnect(); }} catch (_) {{}}
    window.__navitoShortsObserver = null;
  }}
  if (hideShorts) {{
    applyShortsFilter();
    const host = (location.hostname || "").toLowerCase();
    if (host === "youtube.com" || host.endsWith(".youtube.com")) {{
      let timer = null;
      const obs = new MutationObserver(() => {{
        if (timer) return;
        timer = setTimeout(() => {{
          timer = null;
          applyShortsFilter();
        }}, 250);
      }});
      const target = document.body || document.documentElement;
      if (target) obs.observe(target, {{ childList: true, subtree: true }});
      window.__navitoShortsObserver = obs;
    }}
  }} else {{
    restoreShortsFilter();
  }}
}})();"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_closing_style_tags_and_null_bytes() {
        let raw = "body { color: red; }\0</style><script>alert(1)</script></STYLE></ style >";
        let sanitized = sanitize_custom_css(raw);
        assert!(!sanitized.contains('\0'));
        let lower = sanitized.to_ascii_lowercase();
        assert!(!lower.contains("</style"));
        assert!(!lower.contains("</ style"));
        assert!(sanitized.contains("body { color: red; }"));
    }

    #[test]
    fn truncates_custom_css_on_utf8_boundaries() {
        let chunk = "/* café */ ";
        let repeated = chunk.repeat(2000);
        assert!(repeated.len() > MAX_CUSTOM_CSS_BYTES);
        let sanitized = sanitize_custom_css(&repeated);
        assert!(sanitized.len() <= MAX_CUSTOM_CSS_BYTES);
        assert!(std::str::from_utf8(sanitized.as_bytes()).is_ok());
    }

    #[test]
    fn builds_idempotent_live_apply_script_and_observer_cleanup() {
        let enabled_cfg = SiteScriptlets {
            domain: "youtube.com".to_string(),
            hide_shorts: true,
            force_dark: true,
            clean_mode: true,
            custom_css: "main { max-width: 900px; }</style>".to_string(),
        };
        assert!(has_any_enabled(&enabled_cfg));
        let js = build_live_apply_script(&enabled_cfg);
        assert!(js.contains("navito-scriptlet-shorts"));
        assert!(js.contains("navito-scriptlet-dark"));
        assert!(js.contains("navito-scriptlet-clean"));
        assert!(js.contains("navito-scriptlet-custom"));
        assert!(js.contains("el.textContent !== css"));
        assert!(!js.contains("innerHTML"));
        assert!(js.contains("window.__navitoShortsObserver.disconnect()"));
        assert!(!js.to_ascii_lowercase().contains("</style"));

        let disabled_cfg = SiteScriptlets {
            domain: "youtube.com".to_string(),
            hide_shorts: false,
            force_dark: false,
            clean_mode: false,
            custom_css: "   ".to_string(),
        };
        assert!(!has_any_enabled(&disabled_cfg));
        let js_off = build_live_apply_script(&disabled_cfg);
        assert!(js_off.contains("const hideShorts = false;"));
        assert!(js_off.contains("window.__navitoShortsObserver.disconnect()"));
        assert!(js_off.contains("restoreShortsFilter()"));
    }
}
