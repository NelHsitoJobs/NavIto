const searchForm = document.getElementById("search-form");
const searchInput = document.getElementById("search-input");
const searchBangPill = document.getElementById("search-bang-pill");
const resultsEl = document.getElementById("search-results");
const shortcutsEl = document.getElementById("shortcuts");
const shortcutModal = document.getElementById("shortcut-modal");
const shortcutForm = document.getElementById("shortcut-form");
const shortcutTitleInput = document.getElementById("shortcut-title-input");
const shortcutUrlInput = document.getElementById("shortcut-url-input");
const paletteModal = document.getElementById("palette-modal");
const paletteInput = document.getElementById("palette-input");
const paletteList = document.getElementById("palette-list");
const paletteToast = document.getElementById("palette-toast");
const bgImageEl = document.getElementById("bg-image");
const bgVideoEl = document.getElementById("bg-video");
const bgTintLayerEl = document.getElementById("bg-tint-layer");
const onboardingModal = document.getElementById("onboarding-modal");
const obProgressBar = document.getElementById("ob-progress-bar");
const obStepIndicator = document.getElementById("ob-step-indicator");
const btnObBack = document.getElementById("btn-ob-back");
const btnObNext = document.getElementById("btn-ob-next");
const btnObFinish = document.getElementById("btn-ob-finish");

let obStep = 0;
let obDraft = {
  language: "en",
  transparent_mode: true,
  theme_accent: "#6c5ce7",
  startup_mode: "newtab"
};

const BANG_LABELS = {
  "!g": "Google",
  "!yt": "YouTube",
  "!gh": "GitHub",
  "!w": "Wikipedia",
  "!tg": "Telegram",
  "!ddg": "DuckDuckGo"
};

const INLINE_ICONS = {
  youtube: `<svg viewBox="0 0 24 24" width="19" height="19" aria-hidden="true">
    <rect x="2" y="5" width="20" height="14" rx="4.2" fill="#FF0033" />
    <path d="M10 9.1l5.4 2.9-5.4 2.9z" fill="#FFFFFF" />
  </svg>`,
  gemini: `<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">
    <defs>
      <linearGradient id="gem-grad" x1="0" y1="0" x2="1" y2="1">
        <stop offset="0%" stop-color="#4F8CFF" />
        <stop offset="55%" stop-color="#9B72FF" />
        <stop offset="100%" stop-color="#FF7DB8" />
      </linearGradient>
    </defs>
    <path d="M12 2.5C12.7 7.6 16.4 11.3 21.5 12C16.4 12.7 12.7 16.4 12 21.5C11.3 16.4 7.6 12.7 2.5 12C7.6 11.3 11.3 7.6 12 2.5Z" fill="url(#gem-grad)" />
  </svg>`,
  gmail: `<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">
    <rect x="2.5" y="5" width="19" height="14" rx="2.5" fill="#FFFFFF" />
    <path d="M2.5 7.5V17a2 2 0 0 0 2 2H6V11.2L12 15.6L18 11.2V19h1.5a2 2 0 0 0 2-2V7.5L12 14.3z" fill="#EA4335" />
    <path d="M2.5 7.5A2.5 2.5 0 0 1 5 5h.5L12 9.8L18.5 5H19a2.5 2.5 0 0 1 2.5 2.5L12 14.3z" fill="#C5221F" />
    <path d="M2.5 7.5V17a2 2 0 0 0 2 2H6V10.8z" fill="#4285F4" />
    <path d="M21.5 7.5V17a2 2 0 0 1-2 2H18V10.8z" fill="#34A853" />
    <path d="M18 10.8L21.5 7.5V6.6L18 9.2z" fill="#FBBC04" />
  </svg>`,
  telegram: `<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">
    <circle cx="12" cy="12" r="10" fill="#2AABEE" />
    <path d="M16.9 7.8L14.9 16.9C14.7 17.6 14.3 17.8 13.7 17.4L10.7 15.2L9.2 16.6C9 16.8 8.9 16.9 8.5 16.9L8.7 13.9L14.3 8.8C14.5 8.6 14.2 8.5 13.9 8.7L7.1 13L4.2 12.1C3.6 11.9 3.6 11.5 4.3 11.2L15.9 6.7C16.4 6.5 17 6.9 16.9 7.8Z" fill="#FFFFFF" />
  </svg>`
};

let shortcutsState = [];
let editingShortcutId = null;
let searchResultsState = [];
let searchSelected = -1;
let paletteResultsState = [];
let paletteSelected = 0;
let activeQueryTarget = "search";

function resolveBackdropMode(settings) {
  const raw = settings && settings.backdrop_mode;
  if (raw === "solid" || raw === "frosted_acrylic" || raw === "pure_transparent") {
    return raw;
  }
  const bg = settings && settings.newtab_bg_type;
  if ((settings && settings.transparent_mode === false) || bg === "solid" || bg === "gradient") {
    return "solid";
  }
  if (bg === "transparent") {
    return "pure_transparent";
  }
  return "frosted_acrylic";
}

function backdropCssAttr(mode) {
  if (mode === "solid") return "solid";
  if (mode === "pure_transparent") return "transparent";
  return "acrylic";
}

function applyBackdropAttr(mode) {
  const cssAttr = backdropCssAttr(mode);
  document.documentElement.setAttribute("data-backdrop", cssAttr);
  document.body.setAttribute("data-backdrop", cssAttr);
  document.body.classList.toggle("solid-mode", mode === "solid");
}

function hexToRgbTriplet(hex) {
  const match = /^#?([0-9a-f]{6})$/i.exec(String(hex || "").trim());
  if (!match) {
    return null;
  }
  const num = parseInt(match[1], 16);
  return ((num >> 16) & 255) + ", " + ((num >> 8) & 255) + ", " + (num & 255);
}

function applyAccentToken(hex) {
  if (!hex) return;
  document.documentElement.style.setProperty("--accent", hex);
  const rgb = hexToRgbTriplet(hex);
  if (rgb) {
    document.documentElement.style.setProperty("--accent-rgb", rgb);
  }
}

function applyNewtabSettings(settings) {
  if (!settings || typeof settings !== "object") {
    return;
  }
  const lang = settings.language === "es" ? "es" : "en";
  if (window.applyLanguage) {
    window.applyLanguage(lang);
    document.title = tr("nt.title");
  }
  if (shortcutsState.length) {
    renderShortcuts(shortcutsState);
  }
  const root = document.documentElement;
  const rawOpacity = typeof settings.glass_opacity === "number" && Number.isFinite(settings.glass_opacity)
    ? settings.glass_opacity
    : 0.80;
  const acrylicAlpha = Math.min(0.65, Math.max(0.10, rawOpacity));
  const veilOpacity = Math.min(0.65, Math.max(0.08, rawOpacity > 0.7 ? rawOpacity * 0.42 : rawOpacity));
  const frostedOpacity = Math.min(0.95, Math.max(0.76, rawOpacity));
  const blur = typeof settings.glass_blur_px === "number" && Number.isFinite(settings.glass_blur_px)
    ? Math.max(0, Math.min(32, settings.glass_blur_px))
    : 20;
  root.style.setProperty("--acrylic-alpha", acrylicAlpha.toFixed(2));
  root.style.setProperty("--veil-opacity", veilOpacity.toFixed(2));
  root.style.setProperty("--glass-opacity", frostedOpacity.toFixed(2));
  root.style.setProperty("--glass-blur", blur + "px");
  applyAccentToken(settings.theme_accent || settings.accent_color || "#6c5ce7");
  const backdropMode = resolveBackdropMode(settings);
  applyBackdropAttr(backdropMode);
  const opacity = veilOpacity;
  if (settings.onboarding_completed === false) {
    obDraft = {
      language: lang,
      transparent_mode: settings.transparent_mode !== false,
      theme_accent: settings.theme_accent || "#6c5ce7",
      startup_mode: settings.startup_mode === "restore" ? "restore" : "newtab"
    };
    syncOnboardingUi();
    onboardingModal.classList.remove("hidden");
  } else if (settings.onboarding_completed === true) {
    onboardingModal.classList.add("hidden");
  }

  bgImageEl.classList.add("hidden");
  bgVideoEl.classList.add("hidden");
  bgVideoEl.pause();
  document.body.style.background = "";
  document.body.style.removeProperty("--solid-bg");
  bgTintLayerEl.style.background = "";
  bgTintLayerEl.style.removeProperty("--solid-bg");
  document.body.style.removeProperty("--veil-bg");
  bgTintLayerEl.style.removeProperty("--veil-bg");
  document.body.classList.remove("bg-solid-mode", "bg-acrylic-mode", "has-bg-media");
  document.body.classList.add("bg-transparent-mode");

  const mode = settings.newtab_bg_type;
  const value = (settings.newtab_bg_value || "").trim();

  if (backdropMode === "solid") {
    document.body.classList.remove("bg-transparent-mode");
    document.body.classList.add("bg-solid-mode");
    if (mode === "image" && value) {
      document.body.classList.add("has-bg-media");
      bgImageEl.src = "/custom-bg?t=" + Date.now();
      bgImageEl.classList.remove("hidden");
      bgTintLayerEl.style.setProperty("--veil-bg", "color-mix(in srgb, var(--bg-window-solid) 34%, transparent)");
      document.body.style.setProperty("--veil-bg", "color-mix(in srgb, var(--bg-window-solid) 34%, transparent)");
    } else if (mode === "video" && value) {
      document.body.classList.add("has-bg-media");
      bgVideoEl.src = "/custom-bg?t=" + Date.now();
      bgVideoEl.classList.remove("hidden");
      bgTintLayerEl.style.setProperty("--veil-bg", "color-mix(in srgb, var(--bg-window-solid) 34%, transparent)");
      document.body.style.setProperty("--veil-bg", "color-mix(in srgb, var(--bg-window-solid) 34%, transparent)");
      if (document.visibilityState === "visible") {
        bgVideoEl.play().catch(() => {});
      }
    } else {
      const solidBg = mode === "gradient"
        ? (value || "linear-gradient(135deg, #11131c, #1c1936)")
        : (value || settings.surface_color || "#11131c");
      document.body.style.setProperty("--solid-bg", solidBg);
      bgTintLayerEl.style.setProperty("--solid-bg", solidBg);
      document.body.style.background = solidBg;
      bgTintLayerEl.style.background = solidBg;
    }
  } else if (backdropMode === "pure_transparent") {
    bgTintLayerEl.style.removeProperty("--veil-bg");
    document.body.style.removeProperty("--veil-bg");
    if (mode === "image" && value) {
      bgImageEl.src = "/custom-bg?t=" + Date.now();
      bgImageEl.classList.remove("hidden");
    } else if (mode === "video" && value) {
      bgVideoEl.src = "/custom-bg?t=" + Date.now();
      bgVideoEl.classList.remove("hidden");
      if (document.visibilityState === "visible") {
        bgVideoEl.play().catch(() => {});
      }
    }
  } else if (backdropMode === "frosted_acrylic") {
    document.body.classList.add("bg-acrylic-mode");
    document.body.style.background = "";
    bgTintLayerEl.style.background = "";
    bgImageEl.classList.add("hidden");
    bgVideoEl.classList.add("hidden");
    bgVideoEl.pause();
  } else if (mode === "transparent") {
    bgTintLayerEl.style.setProperty("--veil-bg", "rgba(14, 17, 26, " + opacity + ")");
    document.body.style.setProperty("--veil-bg", "rgba(14, 17, 26, " + opacity + ")");
  } else if (mode === "acrylic") {
    document.body.classList.add("bg-acrylic-mode");
    bgTintLayerEl.style.removeProperty("--veil-bg");
    document.body.style.removeProperty("--veil-bg");
  } else if (mode === "solid") {
    const solidBg = value || "#11131c";
    document.body.classList.remove("bg-transparent-mode");
    document.body.classList.add("bg-solid-mode");
    document.body.style.setProperty("--solid-bg", solidBg);
    bgTintLayerEl.style.setProperty("--solid-bg", solidBg);
    document.body.style.background = solidBg;
    bgTintLayerEl.style.background = solidBg;
  } else if (mode === "gradient") {
    const gradientBg = value || "linear-gradient(135deg, #0f172a, #312e81)";
    document.body.classList.remove("bg-transparent-mode");
    document.body.classList.add("bg-solid-mode");
    document.body.style.setProperty("--solid-bg", gradientBg);
    bgTintLayerEl.style.setProperty("--solid-bg", gradientBg);
    document.body.style.background = gradientBg;
    bgTintLayerEl.style.background = gradientBg;
  } else if (mode === "image" && value) {
    bgImageEl.src = "/custom-bg?t=" + Date.now();
    bgImageEl.classList.remove("hidden");
    bgTintLayerEl.style.setProperty("--veil-bg", "rgba(14, 17, 26, " + (opacity * 0.65) + ")");
    document.body.style.setProperty("--veil-bg", "rgba(14, 17, 26, " + (opacity * 0.65) + ")");
  } else if (mode === "video" && value) {
    bgVideoEl.src = "/custom-bg?t=" + Date.now();
    bgVideoEl.classList.remove("hidden");
    bgTintLayerEl.style.setProperty("--veil-bg", "rgba(14, 17, 26, " + (opacity * 0.65) + ")");
    document.body.style.setProperty("--veil-bg", "rgba(14, 17, 26, " + (opacity * 0.65) + ")");
    if (document.visibilityState === "visible") {
      bgVideoEl.play().catch(() => {});
    }
  }
}

function sendIpc(payload) {
  if (window.ipc && typeof window.ipc.postMessage === "function") {
    window.ipc.postMessage(JSON.stringify(payload));
  }
}

function updateBangPill(value) {
  const token = (value.trim().split(/\s+/)[0] || "").toLowerCase();
  const label = BANG_LABELS[token];
  if (label) {
    searchBangPill.textContent = label;
    searchBangPill.classList.remove("hidden");
  } else {
    searchBangPill.classList.add("hidden");
  }
}

function detectIconKey(item) {
  const key = (item.icon || "").toLowerCase();
  if (INLINE_ICONS[key]) {
    return key;
  }
  const url = (item.url || "").toLowerCase();
  if (url.includes("youtube.com")) return "youtube";
  if (url.includes("gemini.google.com")) return "gemini";
  if (url.includes("mail.google.com")) return "gmail";
  if (url.includes("telegram.org")) return "telegram";
  return "";
}

function tr(key, vars) {
  if (typeof window.t === "function") {
    return window.t(key, vars);
  }
  return key;
}

function sourceLabel(source, url) {
  if (typeof url === "string" && url.startsWith("calc:")) {
    return tr("nt.src_calc");
  }
  switch (source) {
    case "history":
      return tr("nt.src_hist");
    case "bookmark":
      return tr("nt.src_mark");
    case "shortcut":
      return tr("nt.src_dial");
    default:
      return tr("nt.src_web");
  }
}

function renderShortcuts(items) {
  shortcutsState = Array.isArray(items) ? items : [];
  shortcutsEl.innerHTML = "";

  for (const item of shortcutsState) {
    const wrap = document.createElement("div");
    wrap.className = "shortcut-wrap";

    const card = document.createElement("button");
    card.type = "button";
    card.className = "glass shortcut";
    card.addEventListener("click", () => sendIpc({ type: "Navigate", url: item.url }));

    const badge = document.createElement("span");
    badge.className = "shortcut-badge";
    const iconKey = detectIconKey(item);
    const monogram = (item.icon && item.icon.length <= 2 ? item.icon : item.title.slice(0, 2)).toUpperCase();
    if (iconKey) {
      badge.innerHTML = INLINE_ICONS[iconKey];
    } else {
      let host = "";
      try {
        const parsed = new URL(item.url);
        if (parsed.protocol === "http:" || parsed.protocol === "https:") {
          host = parsed.hostname;
        }
      } catch (_) {}
      if (host) {
        const img = document.createElement("img");
        img.decoding = "async";
        img.referrerPolicy = "no-referrer";
        img.alt = "";
        img.width = 18;
        img.height = 18;
        img.style.borderRadius = "4px";
        img.style.objectFit = "contain";
        const encodedHost = encodeURIComponent(host);
        const fallbacks = [
          `https://www.google.com/s2/favicons?domain=${encodedHost}&sz=64`,
          `https://icons.duckduckgo.com/ip3/${encodedHost}.ico`,
          `https://${host}/favicon.ico`
        ];
        let step = 0;
        img.addEventListener("error", () => {
          step += 1;
          if (step < fallbacks.length) {
            img.src = fallbacks[step];
          } else {
            badge.textContent = monogram;
          }
        });
        img.src = fallbacks[0];
        badge.appendChild(img);
      } else {
        badge.textContent = monogram;
      }
    }

    const title = document.createElement("span");
    title.className = "shortcut-title";
    title.textContent = item.title;

    const editBtn = document.createElement("button");
    editBtn.type = "button";
    editBtn.className = "shortcut-edit";
    editBtn.title = tr("nt.edit_sc_title");
    editBtn.setAttribute("aria-label", tr("nt.edit_sc_title"));
    editBtn.innerHTML = `<svg viewBox="0 0 16 16" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M11.2 2.8l2 2L5.5 12.5H3.5v-2z" /></svg>`;
    editBtn.addEventListener("click", (event) => {
      event.stopPropagation();
      openShortcutModal(item);
    });

    const removeBtn = document.createElement("button");
    removeBtn.type = "button";
    removeBtn.className = "shortcut-remove";
    removeBtn.title = tr("nt.remove_sc_title");
    removeBtn.setAttribute("aria-label", tr("nt.remove_sc_title"));
    removeBtn.textContent = "×";
    removeBtn.addEventListener("click", (event) => {
      event.stopPropagation();
      const updated = shortcutsState.filter((entry) => entry.id !== item.id);
      sendIpc({ type: "SaveShortcuts", shortcuts: updated });
    });

    card.appendChild(badge);
    card.appendChild(title);
    wrap.appendChild(card);
    wrap.appendChild(editBtn);
    wrap.appendChild(removeBtn);
    shortcutsEl.appendChild(wrap);
  }

  const addWrap = document.createElement("div");
  addWrap.className = "shortcut-wrap";
  const addBtn = document.createElement("button");
  addBtn.type = "button";
  addBtn.className = "glass shortcut add-shortcut";
  addBtn.title = tr("nt.add_sc_title");
  addBtn.setAttribute("aria-label", tr("nt.add_sc_title"));
  addBtn.addEventListener("click", () => openShortcutModal(null));

  const addBadge = document.createElement("span");
  addBadge.className = "shortcut-badge";
  addBadge.innerHTML = `<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><line x1="12" y1="5" x2="12" y2="19"/><line x1="5" y1="12" x2="19" y2="12"/></svg>`;

  const addTitle = document.createElement("span");
  addTitle.className = "shortcut-title";
  addTitle.textContent = tr("nt.add_shortcut");

  addBtn.appendChild(addBadge);
  addBtn.appendChild(addTitle);
  addWrap.appendChild(addBtn);
  shortcutsEl.appendChild(addWrap);
}

function activateResult(item, targetToast) {
  if (!item) {
    return;
  }
  if (typeof item.url === "string" && item.url.startsWith("calc:")) {
    const val = item.url.slice(5);
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(val).catch(() => {});
    }
    if (targetToast) {
      targetToast.textContent = tr("ui.copied", { val });
      targetToast.classList.remove("hidden");
      setTimeout(() => targetToast.classList.add("hidden"), 1100);
    }
    return;
  }
  sendIpc({ type: "Navigate", url: item.url });
}

function renderResultRows(container, items, selectedIdx, toastEl) {
  container.innerHTML = "";
  if (!items.length) {
    if (container === paletteList) {
      const empty = document.createElement("li");
      empty.className = "palette-empty";
      empty.textContent = tr("nt.palette_empty");
      container.appendChild(empty);
    } else {
      container.classList.add("hidden");
    }
    return;
  }

  container.classList.remove("hidden");
  items.forEach((item, index) => {
    const row = document.createElement("li");
    if (index === selectedIdx) {
      row.classList.add("selected");
    }
    row.addEventListener("click", () => activateResult(item, toastEl));

    const main = document.createElement("span");
    main.className = "result-main";

    const badge = document.createElement("span");
    const isCalc = typeof item.url === "string" && item.url.startsWith("calc:");
    badge.className = "result-badge" + (isCalc ? " calc" : "");
    badge.textContent = sourceLabel(item.source, item.url);

    const title = document.createElement("span");
    title.className = "result-title";
    title.textContent = item.title;

    main.appendChild(badge);
    main.appendChild(title);
    row.appendChild(main);

    if (!isCalc) {
      const url = document.createElement("span");
      url.className = "result-url";
      url.textContent = item.url;
      row.appendChild(url);
    }

    container.appendChild(row);
  });
}

function openShortcutModal(existing) {
  const heading = shortcutModal.querySelector("h2");
  if (existing && existing.id) {
    editingShortcutId = existing.id;
    heading.textContent = tr("nt.edit_shortcut");
    shortcutTitleInput.value = existing.title || "";
    shortcutUrlInput.value = existing.url || "";
  } else {
    editingShortcutId = null;
    heading.textContent = tr("nt.new_shortcut");
    shortcutTitleInput.value = "";
    shortcutUrlInput.value = "";
  }
  shortcutModal.classList.remove("hidden");
  shortcutTitleInput.focus();
}

function closeShortcutModal() {
  editingShortcutId = null;
  shortcutModal.classList.add("hidden");
}

function openPaletteModal() {
  activeQueryTarget = "palette";
  paletteSelected = 0;
  paletteInput.value = "";
  paletteToast.classList.add("hidden");
  paletteModal.classList.remove("hidden");
  paletteInput.focus();
  sendIpc({ type: "SearchQuery", query: "" });
}

function closePaletteModal() {
  activeQueryTarget = "search";
  paletteModal.classList.add("hidden");
  paletteInput.blur();
}

function normalizeShortcutUrl(raw) {
  const trimmed = raw.trim();
  if (/^https?:\/\//i.test(trimmed)) {
    return trimmed;
  }
  return "https://" + trimmed;
}

window.__rustyNavReceive = (event) => {
  if (event.type === "ShortcutsLoaded") {
    renderShortcuts(event.shortcuts);
  } else if (event.type === "SettingsUpdated") {
    applyNewtabSettings(event.settings);
  } else if (event.type === "SearchResults") {
    const items = Array.isArray(event.results) ? event.results : [];
    if (activeQueryTarget === "palette" && !paletteModal.classList.contains("hidden")) {
      paletteResultsState = items;
      paletteSelected = 0;
      renderResultRows(paletteList, paletteResultsState, paletteSelected, paletteToast);
    } else {
      searchResultsState = items;
      searchSelected = -1;
      renderResultRows(resultsEl, searchResultsState, searchSelected, null);
    }
  }
};

searchInput.addEventListener("input", () => {
  activeQueryTarget = "search";
  const query = searchInput.value;
  updateBangPill(query);
  if (!query.trim()) {
    searchResultsState = [];
    resultsEl.classList.add("hidden");
    return;
  }
  sendIpc({ type: "SearchQuery", query });
});

searchInput.addEventListener("keydown", (event) => {
  if (event.key === "ArrowDown" && searchResultsState.length) {
    event.preventDefault();
    searchSelected = (searchSelected + 1) % searchResultsState.length;
    renderResultRows(resultsEl, searchResultsState, searchSelected, null);
  } else if (event.key === "ArrowUp" && searchResultsState.length) {
    event.preventDefault();
    searchSelected = (searchSelected - 1 + searchResultsState.length) % searchResultsState.length;
    renderResultRows(resultsEl, searchResultsState, searchSelected, null);
  } else if (event.key === "Escape") {
    resultsEl.classList.add("hidden");
    searchSelected = -1;
  }
});

searchForm.addEventListener("submit", (event) => {
  event.preventDefault();
  if (searchSelected >= 0 && searchResultsState[searchSelected]) {
    activateResult(searchResultsState[searchSelected], null);
  } else {
    sendIpc({ type: "Navigate", url: searchInput.value });
  }
});

document.getElementById("btn-palette-esc").addEventListener("click", closePaletteModal);
document.getElementById("btn-shortcut-cancel").addEventListener("click", closeShortcutModal);

shortcutModal.addEventListener("click", (event) => {
  if (event.target === shortcutModal) {
    closeShortcutModal();
  }
});

paletteModal.addEventListener("click", (event) => {
  if (event.target === paletteModal) {
    closePaletteModal();
  }
});

shortcutForm.addEventListener("submit", (event) => {
  event.preventDefault();
  const title = shortcutTitleInput.value.trim();
  const url = normalizeShortcutUrl(shortcutUrlInput.value);
  if (!title || !url) {
    return;
  }
  let updated;
  if (editingShortcutId) {
    updated = shortcutsState.map((entry) => {
      if (entry.id !== editingShortcutId) {
        return entry;
      }
      return {
        id: entry.id,
        title,
        url,
        icon: entry.icon && entry.icon.length > 2 ? entry.icon : title.slice(0, 2).toUpperCase()
      };
    });
  } else {
    const id = title.toLowerCase().replace(/[^a-z0-9]+/g, "-") + "-" + Date.now();
    const icon = title.slice(0, 2).toUpperCase();
    updated = shortcutsState.concat([{ id, title, url, icon }]);
  }
  sendIpc({ type: "SaveShortcuts", shortcuts: updated });
  closeShortcutModal();
});

paletteInput.addEventListener("input", () => {
  activeQueryTarget = "palette";
  sendIpc({ type: "SearchQuery", query: paletteInput.value });
});

paletteInput.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    event.preventDefault();
    closePaletteModal();
  } else if (event.key === "ArrowDown" && paletteResultsState.length) {
    event.preventDefault();
    paletteSelected = (paletteSelected + 1) % paletteResultsState.length;
    renderResultRows(paletteList, paletteResultsState, paletteSelected, paletteToast);
  } else if (event.key === "ArrowUp" && paletteResultsState.length) {
    event.preventDefault();
    paletteSelected = (paletteSelected - 1 + paletteResultsState.length) % paletteResultsState.length;
    renderResultRows(paletteList, paletteResultsState, paletteSelected, paletteToast);
  } else if (event.key === "Enter") {
    event.preventDefault();
    if (paletteResultsState[paletteSelected]) {
      activateResult(paletteResultsState[paletteSelected], paletteToast);
    } else if (paletteInput.value.trim()) {
      sendIpc({ type: "Navigate", url: paletteInput.value });
      closePaletteModal();
    }
  }
});

document.addEventListener("keydown", (event) => {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
    event.preventDefault();
    if (paletteModal.classList.contains("hidden")) {
      openPaletteModal();
    } else {
      closePaletteModal();
    }
  } else if (event.key === "Escape" && !shortcutModal.classList.contains("hidden")) {
    closeShortcutModal();
  }
});

document.addEventListener("click", (event) => {
  if (!searchForm.contains(event.target) && !resultsEl.contains(event.target)) {
    resultsEl.classList.add("hidden");
  }
});

document.addEventListener("visibilitychange", () => {
  if (bgVideoEl.classList.contains("hidden")) {
    return;
  }
  if (document.visibilityState === "hidden") {
    bgVideoEl.pause();
  } else {
    bgVideoEl.play().catch(() => {});
  }
});

applyBackdropAttr("frosted_acrylic");
sendIpc({ type: "GetShortcuts" });
sendIpc({ type: "GetSettings" });

function syncOnboardingUi() {
  applyAccentToken(obDraft.theme_accent);
  applyBackdropAttr(obDraft.transparent_mode ? "frosted_acrylic" : "solid");
  document.body.classList.toggle("bg-solid-mode", !obDraft.transparent_mode);
  document.body.classList.toggle("bg-transparent-mode", obDraft.transparent_mode);
  document.querySelectorAll(".ob-step").forEach((el) => {
    el.classList.toggle("hidden", Number(el.dataset.step) !== obStep);
  });
  document.querySelectorAll("[data-lang]").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.lang === obDraft.language);
  });
  document.querySelectorAll("[data-transparent]").forEach((btn) => {
    btn.classList.toggle("active", (btn.dataset.transparent === "true") === obDraft.transparent_mode);
  });
  document.querySelectorAll(".ob-swatch").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.accent === obDraft.theme_accent);
  });
  document.querySelectorAll("[data-startup]").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.startup === obDraft.startup_mode);
  });
  obProgressBar.style.width = ((obStep + 1) * 25) + "%";
  obStepIndicator.textContent = window.t
    ? window.t("ob.step_label", { step: obStep + 1 })
    : "Step " + (obStep + 1) + " of 4";
  btnObBack.style.visibility = obStep === 0 ? "hidden" : "visible";
  btnObNext.classList.toggle("hidden", obStep === 3);
  btnObFinish.classList.toggle("hidden", obStep !== 3);
}

function submitOnboarding() {
  onboardingModal.classList.add("hidden");
  sendIpc({
    type: "CompleteOnboarding",
    language: obDraft.language,
    transparent_mode: obDraft.transparent_mode,
    theme_accent: obDraft.theme_accent,
    startup_mode: obDraft.startup_mode
  });
}

document.querySelectorAll("[data-lang]").forEach((btn) => {
  btn.addEventListener("click", () => {
    obDraft.language = btn.dataset.lang === "es" ? "es" : "en";
    if (window.applyLanguage) {
      window.applyLanguage(obDraft.language);
      document.title = tr("nt.title");
    }
    if (shortcutsState.length) {
      renderShortcuts(shortcutsState);
    }
    syncOnboardingUi();
  });
});

document.querySelectorAll("[data-transparent]").forEach((btn) => {
  btn.addEventListener("click", () => {
    obDraft.transparent_mode = btn.dataset.transparent === "true";
    syncOnboardingUi();
  });
});

document.querySelectorAll(".ob-swatch").forEach((btn) => {
  btn.addEventListener("click", () => {
    obDraft.theme_accent = btn.dataset.accent || "#6c5ce7";
    syncOnboardingUi();
  });
});

document.querySelectorAll("[data-startup]").forEach((btn) => {
  btn.addEventListener("click", () => {
    obDraft.startup_mode = btn.dataset.startup === "restore" ? "restore" : "newtab";
    syncOnboardingUi();
  });
});

btnObBack.addEventListener("click", () => {
  if (obStep > 0) {
    obStep -= 1;
    syncOnboardingUi();
  }
});

btnObNext.addEventListener("click", () => {
  if (obStep < 3) {
    obStep += 1;
    syncOnboardingUi();
  }
});

btnObFinish.addEventListener("click", submitOnboarding);
document.getElementById("btn-ob-skip").addEventListener("click", submitOnboarding);
document.getElementById("btn-ob-default").addEventListener("click", () => {
  sendIpc({ type: "OpenDefaultBrowserSettings" });
});
