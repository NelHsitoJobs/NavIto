const navButtons = document.querySelectorAll(".nav-item");
const sections = {
  appearance: document.getElementById("sec-appearance"),
  history: document.getElementById("sec-history"),
  passwords: document.getElementById("sec-passwords"),
  security: document.getElementById("sec-security"),
  updates: document.getElementById("sec-updates")
};
const toastEl = document.getElementById("status-toast");

const layoutCards = document.querySelectorAll(".layout-card");
const sidebarCollapseRow = document.getElementById("sidebar-collapse-row");
const sidebarCollapsedCheckbox = document.getElementById("sidebar-collapsed");
const accentInput = document.getElementById("accent-color");
const accentHex = document.getElementById("accent-hex");
const surfaceInput = document.getElementById("surface-color");
const surfaceHex = document.getElementById("surface-hex");
const opacityInput = document.getElementById("glass-opacity");
const opacityVal = document.getElementById("opacity-val");
const blurInput = document.getElementById("glass-blur");
const blurVal = document.getElementById("blur-val");
const bgTypeSelect = document.getElementById("bg-type");
const bgValueInput = document.getElementById("bg-value");
const bgPreview = document.getElementById("bg-preview");
const previewImg = document.getElementById("preview-img");
const previewVideo = document.getElementById("preview-video");
const previewLabel = document.getElementById("preview-label");
const enableTabDetachCheckbox = document.getElementById("enable-tab-detach");
const enableTilingCheckbox = document.getElementById("enable-tiling");
const tilingGapInput = document.getElementById("tiling-gap");
const gapVal = document.getElementById("gap-val");
const fileManagerPathInput = document.getElementById("file-manager-path");
const langBtnEn = document.getElementById("lang-btn-en");
const langBtnEs = document.getElementById("lang-btn-es");
const backdropButtons = document.querySelectorAll(".backdrop-seg-btn");
const winTransparencyWarning = document.getElementById("windows-transparency-warning");
const btnOpenWinTransparency = document.getElementById("btn-open-win-transparency");
const accentSwatches = document.querySelectorAll(".accent-swatch");
const autoCheckUpdatesCheckbox = document.getElementById("auto-check-updates");
const sidebarVersionPill = document.getElementById("sidebar-version-pill");
const aboutVersionEl = document.getElementById("about-version");
const latestVersionEl = document.getElementById("latest-version");
const updateStatusText = document.getElementById("update-status-text");
const updateProgressRow = document.getElementById("update-progress-row");
const updateProgressFill = document.getElementById("update-progress-fill");
const updateProgressPct = document.getElementById("update-progress-pct");
const updateNotesCard = document.getElementById("update-notes-card");
const updateNotesBody = document.getElementById("update-notes-body");
const btnCheckUpdates = document.getElementById("btn-check-updates");
const blockLocalScanCheckbox = document.getElementById("block-local-scan");
const httpsOnlyCheckbox = document.getElementById("https-only-mode");
const webrtcProtectionCheckbox = document.getElementById("webrtc-ip-protection");
const adblockEnabledCheckbox = document.getElementById("adblock-enabled");
const mcpEnabledCheckbox = document.getElementById("mcp-enabled");
const mcpAllowInteractionsCheckbox = document.getElementById("mcp-allow-interactions");
const mcpPortInput = document.getElementById("mcp-port");
const mcpTokenInput = document.getElementById("mcp-token");
const securityExceptionsList = document.getElementById("security-exceptions-list");
const displayAuditSummary = document.getElementById("display-audit-summary");
const displayAuditIssues = document.getElementById("display-audit-issues");

const historySearch = document.getElementById("history-search");
const historyGroups = document.getElementById("history-groups");
const btnImportBookmarksHtml = document.getElementById("btn-import-bookmarks-html");
const btnImportPasswordsCsv = document.getElementById("btn-import-passwords-csv");
const importResultStatus = document.getElementById("import-result-status");
const passwordSearch = document.getElementById("password-search");
const passwordsList = document.getElementById("passwords-list");

const PRESETS = {
  obsidian: { accent: "#6c5ce7", surface: "#151821", opacity: 0.80, blur: 20 },
  midnight: { accent: "#38bdf8", surface: "#0c1222", opacity: 0.82, blur: 20 },
  emerald: { accent: "#10b981", surface: "#0d1a16", opacity: 0.80, blur: 20 },
  crimson: { accent: "#f43f5e", surface: "#1d1014", opacity: 0.80, blur: 20 },
  pure_glass: { accent: "#818cf8", surface: "#151821", opacity: 0.76, blur: 24 }
};

let currentSettings = {
  layout_mode: "top_bar",
  sidebar_collapsed: false,
  accent_color: "#6c5ce7",
  surface_color: "#151821",
  glass_opacity: 0.80,
  glass_blur_px: 20,
  newtab_bg_type: "acrylic",
  newtab_bg_value: "",
  enable_tab_detach: true,
  enable_tiling: true,
  tiling_gap_px: 0,
  block_local_network_scan: true,
  https_only_mode: true,
  webrtc_ip_protection: true,
  file_manager_path: null,
  mcp_enabled: false,
  mcp_allow_interactions: false,
  mcp_port: 47891,
  auto_check_updates: true,
  language: "en",
  onboarding_completed: true,
  transparent_mode: true,
  backdrop_mode: "frosted_acrylic",
  theme_accent: "#6c5ce7",
  startup_mode: "newtab"
};
let windowsTransparencyEnabled = true;

function updateVersionBadges(rawVersion) {
  if (!rawVersion) return;
  const ver = "v" + String(rawVersion).trim().replace(/^v/i, "");
  if (aboutVersionEl) {
    aboutVersionEl.textContent = ver;
  }
  if (sidebarVersionPill) {
    sidebarVersionPill.textContent = "NavIto " + ver;
  }
}

function updateTransparencyWarning() {
  if (!winTransparencyWarning) return;
  const shouldShow =
    windowsTransparencyEnabled === false &&
    currentSettings.backdrop_mode === "frosted_acrylic";
  winTransparencyWarning.classList.toggle("hidden", !shouldShow);
}
let currentMcpToken = "";
let currentUpdateState = "idle";
let lastUpdateEvent = null;
let historyState = [];
let exceptionsState = [];
let passwordsState = [];
let revealedSecrets = {};
let copyPendingId = null;
let toastTimer = null;

function tr(key, vars) {
  if (typeof window.t === "function") {
    return window.t(key, vars);
  }
  return key;
}

function sendIpc(payload) {
  if (window.ipc && typeof window.ipc.postMessage === "function") {
    window.ipc.postMessage(JSON.stringify(payload));
  }
}

function showToast(text) {
  toastEl.textContent = text;
  toastEl.classList.remove("hidden");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => toastEl.classList.add("hidden"), 2200);
}

function switchSection(name) {
  navButtons.forEach((btn) => btn.classList.toggle("active", btn.dataset.section === name));
  Object.entries(sections).forEach(([key, el]) => el.classList.toggle("hidden", key !== name));
  if (name === "history") {
    sendIpc({ type: "GetHistory", query: historySearch.value || null, limit: 120 });
  } else if (name === "passwords") {
    sendIpc({ type: "ListPasswords" });
  } else if (name === "security") {
    sendIpc({ type: "ListSecurityExceptions" });
    sendIpc({ type: "GetMcpStatus" });
  }
}

function hexToRgbTriplet(hex) {
  const match = /^#?([0-9a-f]{6})$/i.exec(String(hex || "").trim());
  if (!match) {
    return null;
  }
  const num = parseInt(match[1], 16);
  return ((num >> 16) & 255) + ", " + ((num >> 8) & 255) + ", " + (num & 255);
}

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

function applyThemeVars(settings) {
  const root = document.documentElement;
  const accent = settings.accent_color || settings.theme_accent || "#6c5ce7";
  root.style.setProperty("--accent", accent);
  const rgb = hexToRgbTriplet(accent);
  if (rgb) {
    root.style.setProperty("--accent-rgb", rgb);
  }
  const backdropMode = resolveBackdropMode(settings);
  const cssAttr = backdropCssAttr(backdropMode);
  root.setAttribute("data-backdrop", cssAttr);
  document.body.setAttribute("data-backdrop", cssAttr);
  document.body.classList.toggle("solid-mode", backdropMode === "solid");
  backdropButtons.forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.backdropMode === backdropMode);
  });
  const rawOpacity = Number(settings.glass_opacity);
  const acrylicAlpha = Number.isFinite(rawOpacity) ? Math.min(0.65, Math.max(0.10, rawOpacity)) : 0.25;
  const frosted = Number.isFinite(rawOpacity) ? Math.min(0.95, Math.max(0.76, rawOpacity)) : 0.80;
  root.style.setProperty("--acrylic-alpha", acrylicAlpha.toFixed(2));
  root.style.setProperty("--glass-opacity", frosted.toFixed(2));
  root.style.setProperty("--chrome-opacity", Math.min(0.96, frosted + 0.08).toFixed(2));
  const blur = Number.isFinite(Number(settings.glass_blur_px))
    ? Math.max(0, Math.min(32, Number(settings.glass_blur_px)))
    : 20;
  root.style.setProperty("--glass-blur", blur + "px");
  accentSwatches.forEach((btn) => {
    btn.classList.toggle("active", (btn.dataset.swatch || "").toLowerCase() === accent.toLowerCase());
  });
}

function renderBgPreview(settings) {
  previewImg.classList.add("hidden");
  previewVideo.classList.add("hidden");
  previewVideo.pause();
  bgPreview.style.background = "rgba(14, 16, 22, " + (settings.glass_opacity ?? 0.3) + ")";
  const type = settings.newtab_bg_type;
  const val = (settings.newtab_bg_value || "").trim();

  if (type === "solid") {
    bgPreview.style.background = val || settings.surface_color || "#14161c";
    previewLabel.textContent = tr("set.preview_solid", { val: val || settings.surface_color });
  } else if (type === "gradient") {
    bgPreview.style.background = val || "linear-gradient(135deg, #0f172a, #312e81)";
    previewLabel.textContent = tr("set.preview_gradient");
  } else if (type === "image") {
    previewImg.src = "/custom-bg?t=" + Date.now();
    previewImg.classList.remove("hidden");
    previewLabel.textContent = val ? tr("set.preview_img_ok") : tr("set.preview_img_empty");
  } else if (type === "video") {
    previewVideo.src = "/custom-bg?t=" + Date.now();
    previewVideo.classList.remove("hidden");
    previewVideo.play().catch(() => {});
    previewLabel.textContent = val ? tr("set.preview_vid_ok") : tr("set.preview_vid_empty");
  } else if (type === "acrylic") {
    previewLabel.textContent = tr("set.preview_acrylic");
  } else {
    previewLabel.textContent = tr("set.preview_transparent");
  }
}

function applySettingsToUi(settings) {
  currentSettings = { ...currentSettings, ...settings };
  currentSettings.backdrop_mode = resolveBackdropMode(currentSettings);
  const lang = currentSettings.language === "es" ? "es" : "en";
  if (langBtnEn && langBtnEs) {
    langBtnEn.classList.toggle("active", lang === "en");
    langBtnEs.classList.toggle("active", lang === "es");
  }
  if (window.applyLanguage) {
    window.applyLanguage(lang);
    document.title = tr("set.title");
  }
  applyThemeVars(currentSettings);

  layoutCards.forEach((card) => {
    card.classList.toggle("active", card.dataset.layout === currentSettings.layout_mode);
  });
  sidebarCollapseRow.classList.toggle("hidden", currentSettings.layout_mode !== "sidebar_left");
  sidebarCollapsedCheckbox.checked = Boolean(currentSettings.sidebar_collapsed);

  accentInput.value = currentSettings.accent_color;
  accentHex.textContent = currentSettings.accent_color;
  surfaceInput.value = currentSettings.surface_color;
  surfaceHex.textContent = currentSettings.surface_color;

  const pct = Math.round((currentSettings.glass_opacity ?? 0.3) * 100);
  opacityInput.value = String(pct);
  opacityVal.textContent = pct + "%";

  const blur = Number(currentSettings.glass_blur_px ?? 14);
  blurInput.value = String(blur);
  blurVal.textContent = blur + "px";

  bgTypeSelect.value = currentSettings.newtab_bg_type;
  bgValueInput.value = currentSettings.newtab_bg_value || "";
  enableTabDetachCheckbox.checked = currentSettings.enable_tab_detach !== false;
  enableTilingCheckbox.checked = currentSettings.enable_tiling !== false;
  const gap = Math.min(16, Math.max(0, Number(currentSettings.tiling_gap_px ?? 0)));
  tilingGapInput.value = String(gap);
  gapVal.textContent = gap + "px";
  blockLocalScanCheckbox.checked = currentSettings.block_local_network_scan !== false;
  httpsOnlyCheckbox.checked = currentSettings.https_only_mode !== false;
  webrtcProtectionCheckbox.checked = currentSettings.webrtc_ip_protection !== false;
  mcpEnabledCheckbox.checked = Boolean(currentSettings.mcp_enabled);
  mcpAllowInteractionsCheckbox.checked = Boolean(currentSettings.mcp_allow_interactions);
  mcpPortInput.value = String(currentSettings.mcp_port || 47891);
  autoCheckUpdatesCheckbox.checked = currentSettings.auto_check_updates !== false;
  fileManagerPathInput.value = currentSettings.file_manager_path || "";
  renderBgPreview(currentSettings);
  updateTransparencyWarning();
  if (lastUpdateEvent) {
    renderUpdateStatus(lastUpdateEvent);
  }
  if (!sections.history.classList.contains("hidden")) {
    renderHistory(historyState);
  }
  if (!sections.passwords.classList.contains("hidden")) {
    renderPasswords();
  }
  if (!sections.security.classList.contains("hidden")) {
    renderSecurityExceptions(exceptionsState);
  }
}

function pushSettingsUpdate(patch) {
  currentSettings = { ...currentSettings, ...patch };
  const normalizedBackdrop = resolveBackdropMode(currentSettings);
  currentSettings.backdrop_mode = normalizedBackdrop;
  currentSettings.transparent_mode = normalizedBackdrop !== "solid";
  applySettingsToUi(currentSettings);
  sendIpc({ type: "UpdateSettings", settings: currentSettings });
}

function dateGroupLabel(timestampSec) {
  const date = new Date(timestampSec * 1000);
  const now = new Date();
  const startToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const startTarget = new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
  const diffDays = Math.round((startToday - startTarget) / 86400000);
  if (diffDays <= 0) return tr("set.today");
  if (diffDays === 1) return tr("set.yesterday");
  const locale = (typeof window.getNavitoLang === "function" && window.getNavitoLang() === "es") ? "es-ES" : "en-US";
  return date.toLocaleDateString(locale, { day: "numeric", month: "long", year: "numeric" });
}

function renderHistory(items) {
  historyState = Array.isArray(items) ? items : [];
  const list = historyState;
  historyGroups.innerHTML = "";
  if (!list.length) {
    const empty = document.createElement("div");
    empty.className = "empty-note";
    empty.textContent = tr("set.history_empty");
    historyGroups.appendChild(empty);
    return;
  }

  const groups = new Map();
  for (const item of list) {
    const label = dateGroupLabel(item.last_visit || 0);
    if (!groups.has(label)) {
      groups.set(label, []);
    }
    groups.get(label).push(item);
  }

  for (const [label, entries] of groups.entries()) {
    const block = document.createElement("div");
    const heading = document.createElement("div");
    heading.className = "group-title";
    heading.textContent = label;
    block.appendChild(heading);

    const ul = document.createElement("ul");
    ul.className = "history-list";
    for (const entry of entries) {
      const li = document.createElement("li");
      li.className = "data-row";
      const main = document.createElement("div");
      main.className = "row-main";
      const title = document.createElement("span");
      title.className = "row-title";
      title.textContent = entry.title || entry.url;
      const sub = document.createElement("span");
      sub.className = "row-sub";
      sub.textContent = entry.url;
      main.appendChild(title);
      main.appendChild(sub);

      const del = document.createElement("button");
      del.type = "button";
      del.className = "btn small danger";
      del.textContent = tr("set.delete");
      del.addEventListener("click", () => sendIpc({ type: "DeleteHistoryItem", id: entry.id }));

      li.appendChild(main);
      li.appendChild(del);
      ul.appendChild(li);
    }
    block.appendChild(ul);
    historyGroups.appendChild(block);
  }
}

function renderPasswords() {
  const needle = passwordSearch.value.trim().toLowerCase();
  const filtered = passwordsState.filter((item) => {
    if (!needle) return true;
    return item.origin.toLowerCase().includes(needle) || item.username.toLowerCase().includes(needle);
  });

  passwordsList.innerHTML = "";
  if (!filtered.length) {
    const empty = document.createElement("li");
    empty.className = "empty-note";
    empty.textContent = tr("set.pass_empty");
    passwordsList.appendChild(empty);
    return;
  }

  for (const item of filtered) {
    const li = document.createElement("li");
    li.className = "data-row";

    const main = document.createElement("div");
    main.className = "row-main";
    const title = document.createElement("span");
    title.className = "row-title";
    title.textContent = item.origin;
    const sub = document.createElement("span");
    const secret = revealedSecrets[item.id];
    sub.className = "row-sub" + (secret ? " secret-text" : "");
    sub.textContent = secret ? item.username + " · " + secret : item.username + " · ••••••••";
    main.appendChild(title);
    main.appendChild(sub);

    const actions = document.createElement("div");
    actions.className = "row-actions";

    const revealBtn = document.createElement("button");
    revealBtn.type = "button";
    revealBtn.className = "btn small secondary";
    revealBtn.textContent = secret ? tr("set.hide") : tr("set.show");
    revealBtn.addEventListener("click", () => {
      if (revealedSecrets[item.id]) {
        delete revealedSecrets[item.id];
        renderPasswords();
      } else {
        sendIpc({ type: "RevealPassword", id: item.id });
      }
    });

    const copyBtn = document.createElement("button");
    copyBtn.type = "button";
    copyBtn.className = "btn small secondary";
    copyBtn.textContent = tr("set.copy");
    copyBtn.addEventListener("click", () => {
      if (revealedSecrets[item.id]) {
        navigator.clipboard && navigator.clipboard.writeText(revealedSecrets[item.id]).catch(() => {});
        showToast(tr("set.pass_copied"));
      } else {
        copyPendingId = item.id;
        sendIpc({ type: "RevealPassword", id: item.id });
      }
    });

    const delBtn = document.createElement("button");
    delBtn.type = "button";
    delBtn.className = "btn small danger";
    delBtn.textContent = tr("set.delete");
    delBtn.addEventListener("click", () => {
      delete revealedSecrets[item.id];
      sendIpc({ type: "DeletePassword", id: item.id });
    });

    actions.appendChild(revealBtn);
    actions.appendChild(copyBtn);
    actions.appendChild(delBtn);

    li.appendChild(main);
    li.appendChild(actions);
    passwordsList.appendChild(li);
  }
}

function renderSecurityExceptions(items) {
  exceptionsState = Array.isArray(items) ? items : [];
  const list = exceptionsState;
  securityExceptionsList.innerHTML = "";
  if (!list.length) {
    const empty = document.createElement("li");
    empty.className = "empty-note";
    empty.textContent = tr("set.exc_empty");
    securityExceptionsList.appendChild(empty);
    return;
  }
  for (const item of list) {
    const li = document.createElement("li");
    li.className = "data-row";
    const main = document.createElement("div");
    main.className = "row-main";
    const title = document.createElement("span");
    title.className = "row-title";
    title.textContent = item.host;
    const badges = document.createElement("div");
    badges.className = "exception-badges";
    if (item.allow_http) {
      const httpBadge = document.createElement("span");
      httpBadge.className = "perm-badge http";
      httpBadge.textContent = "HTTP";
      badges.appendChild(httpBadge);
    }
    if (item.allow_invalid_cert) {
      const certBadge = document.createElement("span");
      certBadge.className = "perm-badge cert";
      certBadge.textContent = tr("set.exc_cert");
      badges.appendChild(certBadge);
    }
    main.appendChild(title);
    main.appendChild(badges);

    const revoke = document.createElement("button");
    revoke.type = "button";
    revoke.className = "btn small danger";
    revoke.textContent = tr("set.revoke");
    revoke.addEventListener("click", () => {
      sendIpc({ type: "RevokeSecurityException", host: item.host });
      showToast(tr("set.exc_revoked", { host: item.host }));
    });

    li.appendChild(main);
    li.appendChild(revoke);
    securityExceptionsList.appendChild(li);
  }
}

window.__rustyNavReceive = (event) => {
  switch (event.type) {
    case "SettingsUpdated":
      if (typeof event.windows_transparency_enabled === "boolean") {
        windowsTransparencyEnabled = event.windows_transparency_enabled;
      }
      if (event.current_version) {
        updateVersionBadges(event.current_version);
      }
      applySettingsToUi(event.settings);
      break;
    case "HistoryList":
      renderHistory(event.items);
      break;
    case "BrowsingDataCleared":
      showToast(event.ok ? tr("set.data_cleared") : (event.error || tr("set.data_clear_err")));
      sendIpc({ type: "GetHistory", query: historySearch.value || null, limit: 120 });
      break;
    case "BookmarksImported":
      showToast(event.count > 0 ? tr("set.bm_imported", { count: event.count }) : tr("set.bm_imported_none"));
      break;
    case "ImportResult":
      handleImportResult(event);
      break;
    case "PasswordsList":
      passwordsState = Array.isArray(event.items) ? event.items : [];
      renderPasswords();
      break;
    case "PasswordRevealed":
      if (copyPendingId === event.id) {
        copyPendingId = null;
        navigator.clipboard && navigator.clipboard.writeText(event.password).catch(() => {});
        showToast(tr("set.pass_copied_clip"));
      } else {
        revealedSecrets[event.id] = event.password;
        renderPasswords();
      }
      break;
    case "PasswordError":
      showToast(event.error || tr("set.pass_error"));
      break;
    case "AdblockStateChanged":
      adblockEnabledCheckbox.checked = Boolean(event.enabled);
      break;
    case "SecurityExceptionsUpdated":
      renderSecurityExceptions(event.items);
      break;
    case "DisplayAuditReport":
      renderDisplayAudit(event);
      break;
    case "McpStatusUpdated":
      mcpEnabledCheckbox.checked = Boolean(event.enabled);
      mcpAllowInteractionsCheckbox.checked = Boolean(event.allow_interactions);
      mcpPortInput.value = String(event.port || 47891);
      currentMcpToken = event.token || "";
      mcpTokenInput.value = currentMcpToken;
      break;
    case "UpdateStatus":
      renderUpdateStatus(event);
      break;
  }
};

navButtons.forEach((btn) => {
  btn.addEventListener("click", () => switchSection(btn.dataset.section));
});

layoutCards.forEach((card) => {
  card.addEventListener("click", () => {
    pushSettingsUpdate({ layout_mode: card.dataset.layout });
    showToast(tr("set.toast_layout"));
  });
});

sidebarCollapsedCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ sidebar_collapsed: sidebarCollapsedCheckbox.checked });
});

enableTabDetachCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ enable_tab_detach: enableTabDetachCheckbox.checked });
  showToast(enableTabDetachCheckbox.checked ? tr("set.toast_detach_on") : tr("set.toast_detach_off"));
});

enableTilingCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ enable_tiling: enableTilingCheckbox.checked });
  showToast(enableTilingCheckbox.checked ? tr("set.toast_tiling_on") : tr("set.toast_tiling_off"));
});

tilingGapInput.addEventListener("input", () => {
  const gap = Math.min(16, Math.max(0, Number(tilingGapInput.value)));
  gapVal.textContent = gap + "px";
  currentSettings = { ...currentSettings, tiling_gap_px: gap };
  sendIpc({ type: "UpdateSettings", settings: currentSettings });
});

blockLocalScanCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ block_local_network_scan: blockLocalScanCheckbox.checked });
  showToast(blockLocalScanCheckbox.checked ? tr("set.toast_lan_on") : tr("set.toast_lan_off"));
});

httpsOnlyCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ https_only_mode: httpsOnlyCheckbox.checked });
  showToast(httpsOnlyCheckbox.checked ? tr("set.toast_https_on") : tr("set.toast_https_off"));
});

webrtcProtectionCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ webrtc_ip_protection: webrtcProtectionCheckbox.checked });
  showToast(tr("set.toast_webrtc"));
});

adblockEnabledCheckbox.addEventListener("change", () => {
  const enabled = adblockEnabledCheckbox.checked;
  sendIpc({ type: "ToggleAdblock", enabled });
  showToast(enabled ? tr("set.toast_adblock_on") : tr("set.toast_adblock_off"));
});

document.querySelectorAll(".preset-chip").forEach((chip) => {
  chip.addEventListener("click", () => {
    const preset = PRESETS[chip.dataset.preset];
    if (!preset) return;
    const currentBackdrop = resolveBackdropMode(currentSettings);
    pushSettingsUpdate({
      accent_color: preset.accent,
      theme_accent: preset.accent,
      surface_color: preset.surface,
      glass_opacity: preset.opacity,
      glass_blur_px: preset.blur,
      transparent_mode: currentBackdrop !== "solid",
      backdrop_mode: currentBackdrop,
      newtab_bg_type: currentSettings.newtab_bg_type
    });
    showToast(tr("set.toast_theme", { name: chip.textContent.trim() }));
  });
});

accentSwatches.forEach((btn) => {
  btn.addEventListener("click", () => {
    const hex = btn.dataset.swatch;
    if (!hex) return;
    pushSettingsUpdate({
      accent_color: hex,
      theme_accent: hex
    });
  });
});

backdropButtons.forEach((btn) => {
  btn.addEventListener("click", () => {
    const mode = btn.dataset.backdropMode;
    if (mode !== "solid" && mode !== "frosted_acrylic" && mode !== "pure_transparent") {
      return;
    }
    const preserveMedia = currentSettings.newtab_bg_type === "image" || currentSettings.newtab_bg_type === "video";
    const nextBg = preserveMedia
      ? currentSettings.newtab_bg_type
      : mode === "solid"
        ? (currentSettings.newtab_bg_type === "gradient" ? "gradient" : "solid")
        : mode === "pure_transparent"
          ? "transparent"
          : "acrylic";
    currentSettings = {
      ...currentSettings,
      backdrop_mode: mode,
      transparent_mode: mode !== "solid",
      newtab_bg_type: nextBg
    };
    applySettingsToUi(currentSettings);
    sendIpc({ type: "SetBackdropMode", mode });
  });
});

accentInput.addEventListener("input", () => {
  accentHex.textContent = accentInput.value;
  document.documentElement.style.setProperty("--accent", accentInput.value);
  const rgb = hexToRgbTriplet(accentInput.value);
  if (rgb) {
    document.documentElement.style.setProperty("--accent-rgb", rgb);
  }
});

surfaceInput.addEventListener("input", () => {
  surfaceHex.textContent = surfaceInput.value;
});

opacityInput.addEventListener("input", () => {
  const raw = Number(opacityInput.value) / 100;
  const acrylicAlpha = Math.min(0.65, Math.max(0.10, raw));
  const frosted = Math.min(0.95, Math.max(0.76, raw));
  opacityVal.textContent = opacityInput.value + "%";
  document.documentElement.style.setProperty("--acrylic-alpha", acrylicAlpha.toFixed(2));
  document.documentElement.style.setProperty("--glass-opacity", frosted.toFixed(2));
  document.documentElement.style.setProperty("--chrome-opacity", Math.min(0.96, frosted + 0.08).toFixed(2));
});

blurInput.addEventListener("input", () => {
  blurVal.textContent = blurInput.value + "px";
  document.documentElement.style.setProperty("--glass-blur", blurInput.value + "px");
});

document.getElementById("btn-save-settings").addEventListener("click", () => {
  const nextBgType = bgTypeSelect.value;
  let nextBackdrop = resolveBackdropMode(currentSettings);
  if (nextBgType === "solid" || nextBgType === "gradient") {
    nextBackdrop = "solid";
  } else if (nextBgType === "transparent") {
    nextBackdrop = "pure_transparent";
  } else if (nextBgType === "acrylic") {
    nextBackdrop = "frosted_acrylic";
  }
  pushSettingsUpdate({
    accent_color: accentInput.value,
    theme_accent: accentInput.value,
    surface_color: surfaceInput.value,
    glass_opacity: Number(opacityInput.value) / 100,
    glass_blur_px: Number(blurInput.value),
    newtab_bg_type: nextBgType,
    newtab_bg_value: bgValueInput.value.trim(),
    backdrop_mode: nextBackdrop,
    transparent_mode: nextBackdrop !== "solid"
  });
  showToast(tr("set.toast_saved"));
});

bgTypeSelect.addEventListener("change", () => {
  renderBgPreview({
    ...currentSettings,
    newtab_bg_type: bgTypeSelect.value,
    newtab_bg_value: bgValueInput.value.trim()
  });
});

document.getElementById("btn-pick-bg").addEventListener("click", () => {
  sendIpc({ type: "PickBackgroundFile" });
});

document.getElementById("btn-pick-file-manager").addEventListener("click", () => {
  sendIpc({ type: "PickFileManager" });
});

document.getElementById("btn-reset-file-manager").addEventListener("click", () => {
  pushSettingsUpdate({ file_manager_path: null });
  showToast(tr("set.toast_fm_reset"));
});

historySearch.addEventListener("input", () => {
  sendIpc({ type: "GetHistory", query: historySearch.value || null, limit: 120 });
});

document.getElementById("btn-import-chrome").addEventListener("click", () => {
  sendIpc({ type: "ImportChromeBookmarks" });
});

function setImportButtonsDisabled(disabled) {
  if (btnImportBookmarksHtml) btnImportBookmarksHtml.disabled = disabled;
  if (btnImportPasswordsCsv) btnImportPasswordsCsv.disabled = disabled;
}

function handleImportResult(event) {
  setImportButtonsDisabled(false);
  if (event && event.cancelled) {
    if (importResultStatus) {
      importResultStatus.classList.add("hidden");
    }
    return;
  }
  const kind = event && event.kind === "passwords" ? "passwords" : "bookmarks";
  const imported = Number((event && event.imported) || 0);
  const skipped = Number((event && event.skipped) || 0);
  const invalid = Number((event && event.invalid) || 0);
  const err = event && event.error ? String(event.error) : "";

  if (importResultStatus) {
    importResultStatus.classList.remove("hidden");
    if (err) {
      importResultStatus.style.color = "var(--status-danger-text)";
      importResultStatus.textContent = tr("set.import_err", { err });
      showToast(tr("set.import_err", { err }));
      return;
    }
    importResultStatus.style.color = "var(--status-success-text)";
    const baseMsg = tr(
      kind === "passwords" ? "set.import_pw_done" : "set.import_bm_done",
      { imported, skipped }
    );
    const fullMsg = invalid > 0
      ? baseMsg + " · " + tr("set.import_invalid", { invalid })
      : baseMsg;
    importResultStatus.textContent = fullMsg;
    showToast(fullMsg);
  }
  if (kind === "passwords" && imported > 0) {
    sendIpc({ type: "ListPasswords" });
  }
}

if (btnImportBookmarksHtml) {
  btnImportBookmarksHtml.addEventListener("click", () => {
    setImportButtonsDisabled(true);
    if (importResultStatus) {
      importResultStatus.classList.remove("hidden");
      importResultStatus.style.color = "var(--text-secondary)";
      importResultStatus.textContent = tr("set.import_running");
    }
    sendIpc({ type: "ImportBookmarksHtml" });
  });
}

if (btnImportPasswordsCsv) {
  btnImportPasswordsCsv.addEventListener("click", () => {
    setImportButtonsDisabled(true);
    if (importResultStatus) {
      importResultStatus.classList.remove("hidden");
      importResultStatus.style.color = "var(--text-secondary)";
      importResultStatus.textContent = tr("set.import_running");
    }
    sendIpc({ type: "ImportPasswordsCsv" });
  });
}

document.getElementById("btn-clear-data").addEventListener("click", () => {
  const history = document.getElementById("clr-history").checked;
  const cache = document.getElementById("clr-cache").checked;
  const cookies = document.getElementById("clr-cookies").checked;
  const range = document.getElementById("clr-range").value;
  if (history && range !== "all_time") {
    sendIpc({ type: "ClearHistory", range });
  }
  if (cache || cookies || (history && range === "all_time")) {
    sendIpc({ type: "ClearBrowsingData", cache, cookies, history: history && range === "all_time" });
  }
});

passwordSearch.addEventListener("input", renderPasswords);

document.getElementById("add-password-form").addEventListener("submit", (event) => {
  event.preventDefault();
  const origin = document.getElementById("pass-origin").value.trim();
  const username = document.getElementById("pass-user").value.trim();
  const password = document.getElementById("pass-value").value;
  if (!origin || !username || !password) return;
  sendIpc({ type: "SavePassword", origin, username, password });
  event.target.reset();
  showToast(tr("set.pass_saved"));
});

function renderDisplayAudit(event) {
  const ok = Boolean(event.passed);
  displayAuditSummary.textContent = (event.summary || tr("set.audit_done")) + (event.log_path ? " · Log: " + event.log_path : "");
  displayAuditSummary.style.color = ok ? "#86efac" : "#fca5a5";
  displayAuditIssues.innerHTML = "";
  const issues = Array.isArray(event.issues) ? event.issues : [];
  for (const text of issues) {
    const li = document.createElement("li");
    li.className = "data-row";
    const span = document.createElement("span");
    span.className = "row-sub";
    span.textContent = text;
    li.appendChild(span);
    displayAuditIssues.appendChild(li);
  }
  showToast(ok ? tr("set.audit_ok") : tr("set.audit_issues"));
}

document.getElementById("btn-run-display-audit").addEventListener("click", () => {
  sendIpc({ type: "RunDisplayAudit" });
});

mcpEnabledCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ mcp_enabled: mcpEnabledCheckbox.checked });
  showToast(mcpEnabledCheckbox.checked ? tr("set.toast_mcp_on") : tr("set.toast_mcp_off"));
});

mcpAllowInteractionsCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ mcp_allow_interactions: mcpAllowInteractionsCheckbox.checked });
  showToast(mcpAllowInteractionsCheckbox.checked ? tr("set.toast_mcp_int_on") : tr("set.toast_mcp_int_off"));
});

mcpPortInput.addEventListener("change", () => {
  const parsed = Math.min(65535, Math.max(1024, Number(mcpPortInput.value) || 47891));
  mcpPortInput.value = String(parsed);
  pushSettingsUpdate({ mcp_port: parsed });
  showToast(tr("set.toast_mcp_port", { port: parsed }));
});

document.getElementById("btn-mcp-regenerate-token").addEventListener("click", () => {
  sendIpc({ type: "RegenerateMcpToken" });
  showToast(tr("set.toast_mcp_regen"));
});

document.getElementById("btn-mcp-copy-config").addEventListener("click", () => {
  const port = Number(currentSettings.mcp_port || 47891);
  const config = {
    mcpServers: {
      navito: {
        command: "navito",
        args: ["--mcp"],
        env: {
          NAVITO_MCP_ENDPOINT: "http://127.0.0.1:" + port + "/mcp",
          NAVITO_MCP_TOKEN: currentMcpToken
        }
      }
    }
  };
  const json = JSON.stringify(config, null, 2);
  navigator.clipboard && navigator.clipboard.writeText(json).catch(() => {});
  showToast(tr("set.toast_mcp_copied"));
});

function renderReleaseNotesSafe(rawText) {
  const fragment = document.createDocumentFragment();
  const lines = String(rawText || "").replace(/\r\n?/g, "\n").split("\n");
  let listEl = null;

  for (const rawLine of lines) {
    const line = rawLine.trim();
    if (!line) {
      listEl = null;
      continue;
    }
    if (line.startsWith("## ") || line.startsWith("### ")) {
      listEl = null;
      const heading = document.createElement("h4");
      heading.className = "update-notes-heading";
      heading.textContent = line.replace(/^#{2,3}\s+/, "").trim();
      fragment.appendChild(heading);
      continue;
    }
    if (line.startsWith("- ") || line.startsWith("* ")) {
      if (!listEl) {
        listEl = document.createElement("ul");
        listEl.className = "update-notes-list";
        fragment.appendChild(listEl);
      }
      const item = document.createElement("li");
      item.textContent = line.slice(2).trim();
      listEl.appendChild(item);
      continue;
    }
    listEl = null;
    const para = document.createElement("p");
    para.className = "update-notes-para";
    para.textContent = line;
    fragment.appendChild(para);
  }
  return fragment;
}

function renderUpdateStatus(event) {
  lastUpdateEvent = event;
  currentUpdateState = event.state || "idle";
  if (event.current_version) {
    updateVersionBadges(event.current_version);
  }
  const latest = event.latest_version ? String(event.latest_version).trim() : "";
  if (latestVersionEl) {
    if (latest) {
      const formatted = "v" + latest.replace(/^v/i, "");
      latestVersionEl.textContent = tr("set.latest_ver") + " " + formatted;
      latestVersionEl.classList.remove("hidden");
    } else {
      latestVersionEl.textContent = "";
      latestVersionEl.classList.add("hidden");
    }
  }
  if (updateProgressRow && updateProgressFill && updateProgressPct) {
    if (currentUpdateState === "downloading" && typeof event.percent === "number" && Number.isFinite(event.percent)) {
      const clamped = Math.max(0, Math.min(100, event.percent));
      updateProgressRow.classList.remove("hidden");
      updateProgressFill.classList.remove("indeterminate");
      updateProgressFill.style.width = clamped + "%";
      updateProgressPct.textContent = Math.round(clamped) + "%";
      updateProgressPct.classList.remove("hidden");
    } else if (currentUpdateState === "downloading" || currentUpdateState === "verifying" || currentUpdateState === "applying") {
      updateProgressRow.classList.remove("hidden");
      updateProgressFill.classList.add("indeterminate");
      updateProgressFill.style.width = "";
      updateProgressPct.textContent = "";
      updateProgressPct.classList.add("hidden");
    } else {
      updateProgressRow.classList.add("hidden");
      updateProgressFill.classList.remove("indeterminate");
      updateProgressFill.style.width = "0%";
      updateProgressPct.textContent = "";
    }
  }
  if (updateNotesCard && updateNotesBody) {
    updateNotesBody.textContent = "";
    const rawNotes = event.release_notes ? String(event.release_notes).trim() : "";
    const showNotes =
      rawNotes.length > 0 &&
      (currentUpdateState === "ready" ||
        currentUpdateState === "downloading" ||
        currentUpdateState === "verifying" ||
        currentUpdateState === "applying");
    if (showNotes) {
      updateNotesBody.appendChild(renderReleaseNotesSafe(rawNotes));
      updateNotesCard.classList.remove("hidden");
    } else {
      updateNotesCard.classList.add("hidden");
    }
  }
  switch (currentUpdateState) {
    case "checking":
      updateStatusText.textContent = tr("set.upd_checking");
      btnCheckUpdates.textContent = tr("set.upd_checking_btn");
      btnCheckUpdates.disabled = true;
      break;
    case "downloading":
      if (typeof event.percent === "number" && Number.isFinite(event.percent)) {
        updateStatusText.textContent = tr("set.upd_downloading_pct", {
          ver: latest,
          pct: Math.max(0, Math.min(100, Math.round(event.percent)))
        });
      } else {
        updateStatusText.textContent = tr("set.upd_downloading", { ver: latest });
      }
      btnCheckUpdates.textContent = tr("set.upd_downloading_btn");
      btnCheckUpdates.disabled = true;
      break;
    case "verifying":
      updateStatusText.textContent = tr("set.upd_verifying");
      btnCheckUpdates.textContent = tr("set.upd_verifying_btn");
      btnCheckUpdates.disabled = true;
      break;
    case "applying":
      updateStatusText.textContent = tr("set.upd_applying");
      btnCheckUpdates.textContent = tr("set.upd_applying_btn");
      btnCheckUpdates.disabled = true;
      break;
    case "ready":
      updateStatusText.textContent = tr("set.upd_ready", { ver: latest });
      btnCheckUpdates.textContent = tr("set.upd_ready_btn");
      btnCheckUpdates.disabled = false;
      break;
    case "up_to_date":
    case "idle":
      updateStatusText.textContent = tr("set.up_to_date");
      btnCheckUpdates.textContent = tr("set.check_updates");
      btnCheckUpdates.disabled = false;
      break;
    case "error": {
      const logPath = event.log_path ? String(event.log_path).trim() : "";
      const errMsg = event.error || tr("set.upd_error");
      updateStatusText.textContent = logPath
        ? tr("set.upd_error_log", { err: errMsg, log: logPath })
        : errMsg;
      btnCheckUpdates.textContent = tr("set.check_updates");
      btnCheckUpdates.disabled = false;
      break;
    }
    default:
      updateStatusText.textContent = tr("set.up_to_date");
      btnCheckUpdates.textContent = tr("set.check_updates");
      btnCheckUpdates.disabled = false;
      break;
  }
}

if (btnOpenWinTransparency) {
  btnOpenWinTransparency.addEventListener("click", () => {
    sendIpc({ type: "OpenWindowsTransparencySettings" });
  });
}

[langBtnEn, langBtnEs].forEach((btn) => {
  if (!btn) return;
  btn.addEventListener("click", () => {
    const next = btn.dataset.lang === "es" ? "es" : "en";
    if (window.applyLanguage) {
      window.applyLanguage(next);
    }
    pushSettingsUpdate({ language: next });
  });
});

autoCheckUpdatesCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ auto_check_updates: autoCheckUpdatesCheckbox.checked });
  showToast(autoCheckUpdatesCheckbox.checked ? tr("set.toast_auto_on") : tr("set.toast_auto_off"));
});

btnCheckUpdates.addEventListener("click", () => {
  if (currentUpdateState === "ready") {
    sendIpc({ type: "ApplyUpdateAndRestart" });
  } else {
    sendIpc({ type: "CheckForUpdates" });
  }
});

sendIpc({ type: "GetSettings" });
sendIpc({ type: "UiReady", surface: "settings" });
sendIpc({ type: "ListSecurityExceptions" });
sendIpc({ type: "GetMcpStatus" });
