const navButtons = document.querySelectorAll(".nav-item");
const sections = {
  appearance: document.getElementById("sec-appearance"),
  browsing: document.getElementById("sec-browsing"),
  ai: document.getElementById("sec-ai"),
  profile: document.getElementById("sec-profile"),
  history: document.getElementById("sec-history"),
  passwords: document.getElementById("sec-passwords"),
  security: document.getElementById("sec-security"),
  updates: document.getElementById("sec-updates")
};
const setAvatarRing = document.getElementById("set-avatar-ring");
const setAvatarImg = document.getElementById("set-avatar-img");
const setAvatarFallback = document.getElementById("set-avatar-fallback");
const setProfileNamePreview = document.getElementById("set-profile-name-preview");
const setProPill = document.getElementById("set-pro-pill");
const setGoogleQuotaPreview = document.getElementById("set-google-quota-preview");
const btnPickLocalAvatar = document.getElementById("btn-pick-local-avatar");
const profDisplayName = document.getElementById("prof-display-name");
const profPrimaryEmail = document.getElementById("prof-primary-email");
const profRingMode = document.getElementById("prof-ring-mode");
const btnSaveProfile = document.getElementById("btn-save-profile");
const googleCfgBadge = document.getElementById("google-cfg-badge");
const googleOauthCustomDetails = document.getElementById("google-oauth-custom-details");
const googleClientId = document.getElementById("google-client-id");
const googleClientSecret = document.getElementById("google-client-secret");
const btnSaveGoogleCfg = document.getElementById("btn-save-google-cfg");
let googleOauthDetailsTouched = false;
const googleConnStatus = document.getElementById("google-conn-status");
const googleSyncDetail = document.getElementById("google-sync-detail");
const googleAutosyncHint = document.getElementById("google-autosync-hint");
const btnGoogleSignin = document.getElementById("btn-google-signin");
const btnGoogleSync = document.getElementById("btn-google-sync");
const btnGoogleSignout = document.getElementById("btn-google-signout");
const btnImportBookmarksHtmlProfile = document.getElementById("btn-import-bookmarks-html-profile");
const btnExportBookmarksHtml = document.getElementById("btn-export-bookmarks-html");
const addAccountForm = document.getElementById("add-account-form");
const accLabel = document.getElementById("acc-label");
const accEmail = document.getElementById("acc-email");
const accProvider = document.getElementById("acc-provider");
const accSlot = document.getElementById("acc-slot");
const accCustomUrl = document.getElementById("acc-custom-url");
const linkedAccountsList = document.getElementById("linked-accounts-list");
let lastProfilePayload = null;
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
const notesDirPathInput = document.getElementById("notes-dir-path");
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
const btnRestartUpdate = document.getElementById("btn-restart-update");
const btnCheckUpdates = document.getElementById("btn-check-updates");
const blockLocalScanCheckbox = document.getElementById("block-local-scan");
const httpsOnlyCheckbox = document.getElementById("https-only-mode");
const webrtcProtectionCheckbox = document.getElementById("webrtc-ip-protection");
const smartscreenCheckbox = document.getElementById("smartscreen-enabled");
const hardwareAccelerationCheckbox = document.getElementById("hardware-acceleration");
const searchEngineSelect = document.getElementById("search-engine-select");
const customSearchUrlRow = document.getElementById("custom-search-url-row");
const customSearchUrlInput = document.getElementById("custom-search-url");
const startupBehaviorSelect = document.getElementById("startup-behavior-select");
const btnSetDefaultBrowser = document.getElementById("btn-set-default-browser");
const aiEnabledCheckbox = document.getElementById("ai-enabled");
const aiProviderSelect = document.getElementById("ai-provider");
const aiEndpointInput = document.getElementById("ai-endpoint");
const btnAiDetectModels = document.getElementById("btn-ai-detect-models");
const aiModelSelect = document.getElementById("ai-model");
const aiModelsStatus = document.getElementById("ai-models-status");
const adblockEnabledCheckbox = document.getElementById("adblock-enabled");
const adblockModeSelect = document.getElementById("adblock-mode");
const adblockLastUpdatedEl = document.getElementById("adblock-last-updated");
const btnAdblockUpdateLists = document.getElementById("btn-adblock-update-lists");
let lastAdblockStatus = null;
const requireOsAuthCheckbox = document.getElementById("require-os-auth");
const vaultLockPill = document.getElementById("vault-lock-pill");
const btnLockVault = document.getElementById("btn-lock-vault");
const mcpEnabledCheckbox = document.getElementById("mcp-enabled");
const mcpAllowInteractionsCheckbox = document.getElementById("mcp-allow-interactions");
const mcpPortInput = document.getElementById("mcp-port");
const mcpTokenInput = document.getElementById("mcp-token");
const securityExceptionsList = document.getElementById("security-exceptions-list");
const displayAuditSummary = document.getElementById("display-audit-summary");
const displayAuditIssues = document.getElementById("display-audit-issues");

const historySearch = document.getElementById("history-search");
const historyGroups = document.getElementById("history-groups");
const historyFtsSection = document.getElementById("history-fts-section");
const historyFtsList = document.getElementById("history-fts-list");
const indexPageContentFtsCheckbox = document.getElementById("index-page-content-fts");
const btnImportBookmarksHtml = document.getElementById("btn-import-bookmarks-html");
const btnImportPasswordsCsv = document.getElementById("btn-import-passwords-csv");
const btnImportPasswordsCsvVault = document.getElementById("btn-import-passwords-csv-vault");
const btnExportPasswordsCsv = document.getElementById("btn-export-passwords-csv");
const btnCleanPasswordVault = document.getElementById("btn-clean-password-vault");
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
  smartscreen_enabled: false,
  hardware_acceleration: true,
  search_engine: "google",
  custom_search_url: "",
  startup_behavior: "new_tab",
  ai_enabled: false,
  ai_provider: "ollama",
  ai_endpoint: "http://127.0.0.1:11434",
  ai_model: "",
  file_manager_path: null,
  notes_dir: null,
  mcp_enabled: false,
  mcp_allow_interactions: false,
  mcp_port: 47891,
  auto_check_updates: true,
  language: "en",
  onboarding_completed: true,
  transparent_mode: true,
  backdrop_mode: "frosted_acrylic",
  theme_accent: "#6c5ce7",
  startup_mode: "newtab",
  require_os_auth_for_passwords: true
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
let editPendingId = null;
let editingId = null;
let editingDraft = null;
let updatePendingId = null;
let savePendingPassword = false;
let vaultUnlocked = false;
let vaultRelockTimer = null;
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
    sendIpc({ type: "GetVaultAuthState" });
  } else if (name === "profile") {
    sendIpc({ type: "GetProfileState" });
  } else if (name === "security") {
    sendIpc({ type: "ListSecurityExceptions" });
    sendIpc({ type: "GetMcpStatus" });
    sendIpc({ type: "GetAdblockStatus" });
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
  if (smartscreenCheckbox) {
    smartscreenCheckbox.checked = Boolean(currentSettings.smartscreen_enabled);
  }
  if (hardwareAccelerationCheckbox) {
    hardwareAccelerationCheckbox.checked = currentSettings.hardware_acceleration !== false;
  }
  if (searchEngineSelect) {
    searchEngineSelect.value = currentSettings.search_engine || "google";
  }
  if (customSearchUrlInput) {
    customSearchUrlInput.value = currentSettings.custom_search_url || "";
  }
  if (customSearchUrlRow) {
    customSearchUrlRow.classList.toggle("hidden", (currentSettings.search_engine || "google") !== "custom");
  }
  if (startupBehaviorSelect) {
    const behavior = currentSettings.startup_behavior || (currentSettings.startup_mode === "restore" ? "restore_session" : "new_tab");
    startupBehaviorSelect.value = behavior;
  }
  if (aiEnabledCheckbox) {
    aiEnabledCheckbox.checked = Boolean(currentSettings.ai_enabled);
  }
  if (aiProviderSelect) {
    aiProviderSelect.value = currentSettings.ai_provider === "lm_studio" ? "lm_studio" : "ollama";
  }
  if (aiEndpointInput) {
    aiEndpointInput.value = currentSettings.ai_endpoint || "http://127.0.0.1:11434";
  }
  if (aiModelSelect && currentSettings.ai_model) {
    const exists = Array.from(aiModelSelect.options).some((opt) => opt.value === currentSettings.ai_model);
    if (!exists) {
      const opt = document.createElement("option");
      opt.value = currentSettings.ai_model;
      opt.textContent = currentSettings.ai_model;
      aiModelSelect.appendChild(opt);
    }
    aiModelSelect.value = currentSettings.ai_model;
  }
  if (requireOsAuthCheckbox) {
    requireOsAuthCheckbox.checked = currentSettings.require_os_auth_for_passwords !== false;
  }
  if (indexPageContentFtsCheckbox) {
    indexPageContentFtsCheckbox.checked = currentSettings.index_page_content_fts !== false;
  }
  updateVaultStatusUi(vaultUnlocked);
  mcpEnabledCheckbox.checked = Boolean(currentSettings.mcp_enabled);
  mcpAllowInteractionsCheckbox.checked = Boolean(currentSettings.mcp_allow_interactions);
  mcpPortInput.value = String(currentSettings.mcp_port || 47891);
  autoCheckUpdatesCheckbox.checked = currentSettings.auto_check_updates !== false;
  fileManagerPathInput.value = currentSettings.file_manager_path || "";
  if (notesDirPathInput) {
    notesDirPathInput.value = currentSettings.notes_dir || "";
  }
  renderBgPreview(currentSettings);
  updateTransparencyWarning();
  if (lastUpdateEvent) {
    renderUpdateStatus(lastUpdateEvent);
  }
  if (lastAdblockStatus) {
    renderAdblockStatus(lastAdblockStatus);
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
  if (lastProfilePayload) {
    renderProfileSettings(lastProfilePayload);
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

function openHistoryUrl(rawUrl) {
  const trimmed = String(rawUrl || "").trim();
  if (!/^https?:\/\//i.test(trimmed)) {
    return;
  }
  sendIpc({ type: "NewTab", url: trimmed });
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
      li.className = "data-row clickable-row";
      li.addEventListener("click", (event) => {
        event.preventDefault();
        openHistoryUrl(entry.url);
      });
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
      del.addEventListener("click", (event) => {
        event.stopPropagation();
        sendIpc({ type: "DeleteHistoryItem", id: entry.id });
      });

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
    if (editingId === item.id && editingDraft) {
      li.className = "data-row editing";
      const form = document.createElement("form");
      form.className = "pass-edit-form";

      const grid = document.createElement("div");
      grid.className = "pass-edit-grid";

      const originInput = document.createElement("input");
      originInput.type = "text";
      originInput.required = true;
      originInput.value = editingDraft.origin;
      originInput.placeholder = "https://example.com";
      originInput.setAttribute("aria-label", tr("set.pass_origin_label"));
      originInput.addEventListener("input", () => {
        if (editingDraft) editingDraft.origin = originInput.value;
      });

      const userInput = document.createElement("input");
      userInput.type = "text";
      userInput.value = editingDraft.username;
      userInput.placeholder = tr("set.pass_user_ph");
      userInput.setAttribute("aria-label", tr("set.pass_user_ph"));
      userInput.addEventListener("input", () => {
        if (editingDraft) editingDraft.username = userInput.value;
      });

      const passInput = document.createElement("input");
      passInput.type = "password";
      passInput.required = true;
      passInput.value = editingDraft.password;
      passInput.placeholder = tr("set.pass_val_ph");
      passInput.setAttribute("aria-label", tr("set.pass_val_ph"));
      passInput.addEventListener("input", () => {
        if (editingDraft) editingDraft.password = passInput.value;
      });

      grid.appendChild(originInput);
      grid.appendChild(userInput);
      grid.appendChild(passInput);

      const editActions = document.createElement("div");
      editActions.className = "row-actions end";

      const toggleVisBtn = document.createElement("button");
      toggleVisBtn.type = "button";
      toggleVisBtn.className = "btn small secondary";
      toggleVisBtn.textContent = tr("set.show");
      toggleVisBtn.addEventListener("click", () => {
        const isHidden = passInput.type === "password";
        passInput.type = isHidden ? "text" : "password";
        toggleVisBtn.textContent = isHidden ? tr("set.hide") : tr("set.show");
      });

      const cancelBtn = document.createElement("button");
      cancelBtn.type = "button";
      cancelBtn.className = "btn small secondary";
      cancelBtn.textContent = tr("set.cancel");
      cancelBtn.addEventListener("click", () => {
        editingId = null;
        editingDraft = null;
        renderPasswords();
      });

      const saveBtn = document.createElement("button");
      saveBtn.type = "submit";
      saveBtn.className = "btn small primary";
      saveBtn.textContent = tr("set.save");

      editActions.appendChild(toggleVisBtn);
      editActions.appendChild(cancelBtn);
      editActions.appendChild(saveBtn);

      form.appendChild(grid);
      form.appendChild(editActions);
      form.addEventListener("submit", (event) => {
        event.preventDefault();
        const origin = originInput.value.trim();
        const username = userInput.value.trim();
        const password = passInput.value;
        if (!origin || !password) {
          showToast(tr("set.pass_error"));
          return;
        }
        updatePendingId = item.id;
        sendIpc({
          type: "UpdatePassword",
          id: item.id,
          origin,
          username,
          password
        });
      });

      li.appendChild(form);
      passwordsList.appendChild(li);
      continue;
    }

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
      copyPendingId = null;
      editPendingId = null;
      if (revealedSecrets[item.id]) {
        delete revealedSecrets[item.id];
        renderPasswords();
      } else {
        sendIpc({ type: "RevealPassword", id: item.id });
      }
    });

    const editBtn = document.createElement("button");
    editBtn.type = "button";
    editBtn.className = "btn small secondary";
    editBtn.textContent = tr("set.edit");
    editBtn.addEventListener("click", () => {
      copyPendingId = null;
      if (revealedSecrets[item.id]) {
        editPendingId = null;
        editingId = item.id;
        editingDraft = {
          origin: item.origin,
          username: item.username,
          password: revealedSecrets[item.id]
        };
        renderPasswords();
      } else {
        editPendingId = item.id;
        sendIpc({ type: "RevealPassword", id: item.id });
      }
    });

    const copyBtn = document.createElement("button");
    copyBtn.type = "button";
    copyBtn.className = "btn small secondary";
    copyBtn.textContent = tr("set.copy");
    copyBtn.addEventListener("click", () => {
      editPendingId = null;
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
      if (copyPendingId === item.id) {
        copyPendingId = null;
      }
      if (editPendingId === item.id) {
        editPendingId = null;
      }
      if (editingId === item.id) {
        editingId = null;
        editingDraft = null;
      }
      delete revealedSecrets[item.id];
      sendIpc({ type: "DeletePassword", id: item.id });
    });

    actions.appendChild(revealBtn);
    actions.appendChild(editBtn);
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

function updateVaultStatusUi(unlocked) {
  vaultUnlocked = Boolean(unlocked);
  if (vaultLockPill) {
    vaultLockPill.classList.toggle("ok", vaultUnlocked);
    vaultLockPill.textContent = vaultUnlocked ? tr("set.vault_unlocked") : tr("set.vault_locked");
  }
  if (btnLockVault) {
    btnLockVault.classList.toggle("hidden", !vaultUnlocked);
  }
}

function maskAllPasswords() {
  revealedSecrets = {};
  copyPendingId = null;
  editPendingId = null;
  editingId = null;
  editingDraft = null;
  updatePendingId = null;
  renderPasswords();
}

function handleVaultAuthStateChanged(unlocked, expiresInSecs) {
  if (vaultRelockTimer) {
    clearTimeout(vaultRelockTimer);
    vaultRelockTimer = null;
  }
  const isUnlocked = Boolean(unlocked);
  updateVaultStatusUi(isUnlocked);
  if (!isUnlocked) {
    maskAllPasswords();
    return;
  }
  const secs = Number(expiresInSecs);
  if (Number.isFinite(secs) && secs > 0) {
    vaultRelockTimer = setTimeout(() => {
      vaultRelockTimer = null;
      updateVaultStatusUi(false);
      maskAllPasswords();
      sendIpc({ type: "GetVaultAuthState" });
    }, secs * 1000);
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
    case "HistoryFtsResults":
      renderHistoryFtsResults(event.query, event.items);
      break;
    case "BrowsingDataCleared":
      showToast(event.ok ? tr("set.data_cleared") : (event.error || tr("set.data_clear_err")));
      sendIpc({ type: "GetHistory", query: historySearch.value || null, limit: 120 });
      if (historyFtsSection && historyFtsList) {
        historyFtsList.textContent = "";
        historyFtsSection.classList.add("hidden");
      }
      break;
    case "BookmarksImported":
      showToast(event.count > 0 ? tr("set.bm_imported", { count: event.count }) : tr("set.bm_imported_none"));
      break;
    case "ImportResult":
      handleImportResult(event);
      break;
    case "PasswordsList":
      passwordsState = Array.isArray(event.items) ? event.items : [];
      if (updatePendingId !== null) {
        delete revealedSecrets[updatePendingId];
        if (editingId === updatePendingId) {
          editingId = null;
          editingDraft = null;
        }
        updatePendingId = null;
        showToast(tr("set.pass_updated"));
      }
      renderPasswords();
      if (savePendingPassword) {
        savePendingPassword = false;
        const addPassForm = document.getElementById("add-password-form");
        if (addPassForm) {
          addPassForm.reset();
        }
        showToast(tr("set.pass_saved"));
      }
      break;
    case "PasswordRevealed":
      if (copyPendingId === event.id) {
        copyPendingId = null;
        navigator.clipboard && navigator.clipboard.writeText(event.password).catch(() => {});
        showToast(tr("set.pass_copied_clip"));
      } else if (editPendingId === event.id) {
        editPendingId = null;
        const target = passwordsState.find((item) => item.id === event.id);
        if (target) {
          revealedSecrets[event.id] = event.password;
          editingId = target.id;
          editingDraft = {
            origin: target.origin,
            username: target.username,
            password: event.password
          };
          renderPasswords();
        }
      } else {
        revealedSecrets[event.id] = event.password;
        renderPasswords();
      }
      break;
    case "PasswordError":
      copyPendingId = null;
      editPendingId = null;
      updatePendingId = null;
      savePendingPassword = false;
      showToast(event.error || tr("set.pass_error"));
      break;
    case "PasswordsExported":
      if (event.cancelled) {
        break;
      }
      if (event.error) {
        showToast(tr("set.export_pw_err", { err: event.error }));
      } else if (Number(event.unreadable_skipped || 0) > 0) {
        showToast(tr("set.export_pw_done_skipped", {
          count: Number(event.exported || 0),
          skipped: Number(event.unreadable_skipped || 0)
        }));
      } else {
        showToast(tr("set.export_pw_done", { count: Number(event.exported || 0) }));
      }
      break;
    case "PasswordVaultCleaned":
      if (event.error) {
        showToast(tr("set.clean_vault_err", { err: event.error }));
      } else {
        const unreadable = Number(event.unreadable_removed || 0);
        const duplicates = Number(event.duplicates_removed || 0);
        if (unreadable + duplicates === 0) {
          showToast(tr("set.clean_vault_none"));
        } else {
          showToast(tr("set.clean_vault_done", { unreadable, duplicates }));
        }
      }
      break;
    case "BookmarksExported":
      if (event.cancelled) {
        break;
      }
      if (event.error) {
        showToast(tr("set.bm_export_err", { err: event.error }));
      } else {
        showToast(tr("set.bm_export_done", { count: Number(event.count || 0) }));
      }
      break;
    case "VaultAuthStateChanged":
      handleVaultAuthStateChanged(event.unlocked, event.expires_in_secs);
      break;
    case "VaultAuthCancelled":
      copyPendingId = null;
      editPendingId = null;
      updatePendingId = null;
      showToast(tr("set.vault_auth_cancelled"));
      break;
    case "AdblockStateChanged":
      adblockEnabledCheckbox.checked = Boolean(event.enabled);
      break;
    case "AdblockStatusUpdated":
      renderAdblockStatus(event);
      break;
    case "AdblockListsUpdated":
      if (btnAdblockUpdateLists) {
        btnAdblockUpdateLists.disabled = false;
        btnAdblockUpdateLists.textContent = tr("set.adblock_update_btn");
      }
      if (event.ok) {
        showToast(
          tr("set.adblock_lists_ok", {
            count: Number(event.rules_count || 0).toLocaleString()
          })
        );
      } else {
        showToast(event.error || tr("set.adblock_lists_err"));
      }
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
    case "ProfileStateUpdated":
      renderProfileSettings(event);
      break;
    case "GoogleSyncResult":
      if (event.message) {
        showToast(event.message);
      }
      break;
    case "OpenSettingsSection":
      if (event.section && sections[event.section]) {
        switchSection(event.section);
      }
      break;
  }
};

function formatQuotaBytes(bytes) {
  const num = Number(bytes || 0);
  if (!Number.isFinite(num) || num <= 0) return "";
  const gib = 1024 * 1024 * 1024;
  const tib = gib * 1024;
  if (num >= tib * 0.9) return (num / tib).toFixed(num % tib === 0 ? 0 : 1) + " TB";
  if (num >= gib * 0.9) return (num / gib).toFixed(num >= 100 * gib ? 0 : 1) + " GB";
  return Math.max(1, Math.round(num / (1024 * 1024))) + " MB";
}

function renderProfileSettings(payload) {
  if (!payload || !payload.profile) return;
  lastProfilePayload = payload;
  const profile = payload.profile;
  const google = payload.google || {};
  const accounts = Array.isArray(payload.accounts) ? payload.accounts : [];
  const isPro = Boolean(google.is_pro || profile.google_is_pro);
  const connected = Boolean(google.connected);
  const syncing = Boolean(google.syncing);
  const displayName = profile.display_name || "NelHsito";

  if (setAvatarRing) {
    setAvatarRing.classList.remove("ring-pro", "ring-accent", "ring-none");
    const mode = String(profile.ring_mode || "auto");
    if (mode === "pro" || (mode === "auto" && isPro)) {
      setAvatarRing.classList.add("ring-pro");
    } else if (mode === "accent") {
      setAvatarRing.classList.add("ring-accent");
    } else {
      setAvatarRing.classList.add("ring-none");
    }
  }
  const initial = (displayName.trim().charAt(0) || "N").toUpperCase();
  if (setAvatarFallback) setAvatarFallback.textContent = initial;
  if (setAvatarImg) {
    if (payload.avatar_url) {
      setAvatarImg.onload = () => {
        setAvatarImg.classList.remove("hidden");
        if (setAvatarFallback) setAvatarFallback.classList.add("hidden");
      };
      setAvatarImg.onerror = () => {
        setAvatarImg.classList.add("hidden");
        if (setAvatarFallback) setAvatarFallback.classList.remove("hidden");
      };
      setAvatarImg.src = payload.avatar_url;
    } else {
      setAvatarImg.removeAttribute("src");
      setAvatarImg.classList.add("hidden");
      if (setAvatarFallback) setAvatarFallback.classList.remove("hidden");
    }
  }
  if (setProfileNamePreview) setProfileNamePreview.textContent = displayName;
  if (setProPill) setProPill.classList.toggle("hidden", !isPro);
  if (setGoogleQuotaPreview) {
    if (connected && Number(google.storage_limit_bytes || 0) > 0) {
      const used = formatQuotaBytes(google.storage_used_bytes);
      const limit = formatQuotaBytes(google.storage_limit_bytes);
      setGoogleQuotaPreview.textContent = used
        ? tr("prof.quota_used_fmt", { used, limit })
        : tr("prof.quota_fmt", { limit });
    } else {
      setGoogleQuotaPreview.textContent = connected ? tr("prof.connected") : tr("prof.local_account");
    }
  }
  if (profDisplayName && document.activeElement !== profDisplayName) {
    profDisplayName.value = displayName;
  }
  if (profPrimaryEmail && document.activeElement !== profPrimaryEmail) {
    profPrimaryEmail.value = profile.primary_email || "";
  }
  if (profRingMode && document.activeElement !== profRingMode) {
    profRingMode.value = profile.ring_mode || "auto";
  }
  if (googleCfgBadge) {
    googleCfgBadge.classList.toggle("ok", Boolean(google.configured));
    googleCfgBadge.textContent = google.configured
      ? tr("set.google_cfg_ok", { source: google.config_source || "file" })
      : tr("set.google_cfg_missing");
  }
  if (googleOauthCustomDetails && !googleOauthDetailsTouched) {
    googleOauthCustomDetails.open = !Boolean(google.configured);
  }
  if (googleConnStatus) {
    googleConnStatus.textContent = connected ? tr("prof.connected") : tr("prof.not_connected");
  }
  if (googleSyncDetail) {
    if (syncing) {
      googleSyncDetail.textContent = tr("prof.syncing");
    } else if (google.last_error) {
      googleSyncDetail.textContent = google.last_error;
    } else if (connected) {
      const planText = isPro ? tr("set.google_status_pro") : tr("set.google_status_std");
      const syncText = Number(google.last_sync_at || 0) > 0
        ? tr("prof.last_sync", { time: new Date(google.last_sync_at * 1000).toLocaleString() })
        : tr("prof.never_synced");
      googleSyncDetail.textContent = planText + " · " + syncText;
    } else {
      googleSyncDetail.textContent = "";
    }
  }
  if (googleAutosyncHint) {
    googleAutosyncHint.classList.toggle("hidden", !connected);
  }
  if (btnGoogleSignin) {
    btnGoogleSignin.classList.toggle("hidden", connected);
    btnGoogleSignin.disabled = syncing;
  }
  if (btnGoogleSync) {
    btnGoogleSync.classList.toggle("hidden", !connected);
    btnGoogleSync.disabled = syncing;
    btnGoogleSync.textContent = syncing ? tr("prof.syncing") : tr("prof.sync_now");
  }
  if (btnGoogleSignout) {
    btnGoogleSignout.classList.toggle("hidden", !connected);
    btnGoogleSignout.disabled = syncing;
  }
  renderLinkedAccounts(accounts);
}

function renderLinkedAccounts(accounts) {
  if (!linkedAccountsList) return;
  while (linkedAccountsList.firstChild) {
    linkedAccountsList.removeChild(linkedAccountsList.firstChild);
  }
  if (!accounts || accounts.length === 0) {
    const empty = document.createElement("li");
    empty.className = "empty-note";
    empty.textContent = tr("set.acc_empty");
    linkedAccountsList.appendChild(empty);
    return;
  }
  for (const acc of accounts) {
    const li = document.createElement("li");
    li.className = "password-row";
    const info = document.createElement("div");
    info.className = "pass-meta";
    const title = document.createElement("strong");
    title.textContent = acc.label || acc.email || acc.provider;
    const sub = document.createElement("span");
    sub.className = "pass-user";
    const slotText = acc.provider === "gmail" && acc.google_slot !== null && acc.google_slot !== undefined
      ? " · u/" + acc.google_slot
      : "";
    sub.textContent = (acc.email || acc.custom_url || "") + " (" + acc.provider + slotText + ")";
    info.appendChild(title);
    info.appendChild(sub);

    const actions = document.createElement("div");
    actions.className = "row-actions";
    const openBtn = document.createElement("button");
    openBtn.type = "button";
    openBtn.className = "btn secondary small";
    openBtn.textContent = tr("set.acc_open");
    openBtn.addEventListener("click", () => {
      sendIpc({ type: "OpenLinkedAccount", id: acc.id });
    });
    const delBtn = document.createElement("button");
    delBtn.type = "button";
    delBtn.className = "btn danger small";
    delBtn.textContent = tr("set.acc_remove");
    delBtn.addEventListener("click", () => {
      sendIpc({ type: "DeleteLinkedAccount", id: acc.id });
      showToast(tr("set.acc_removed"));
    });
    actions.appendChild(openBtn);
    actions.appendChild(delBtn);
    li.appendChild(info);
    li.appendChild(actions);
    linkedAccountsList.appendChild(li);
  }
}

if (btnPickLocalAvatar) {
  btnPickLocalAvatar.addEventListener("click", () => {
    sendIpc({ type: "PickLocalAvatar" });
  });
}
if (btnSaveProfile) {
  btnSaveProfile.addEventListener("click", () => {
    sendIpc({
      type: "UpdateProfile",
      display_name: profDisplayName ? profDisplayName.value : "NelHsito",
      primary_email: profPrimaryEmail ? profPrimaryEmail.value : "",
      ring_mode: profRingMode ? profRingMode.value : "auto"
    });
    showToast(tr("set.prof_saved"));
  });
}
if (googleOauthCustomDetails) {
  const oauthSummary = googleOauthCustomDetails.querySelector("summary");
  if (oauthSummary) {
    oauthSummary.addEventListener("click", () => {
      googleOauthDetailsTouched = true;
    });
  }
}

if (btnSaveGoogleCfg) {
  btnSaveGoogleCfg.addEventListener("click", () => {
    const cid = googleClientId ? googleClientId.value.trim() : "";
    const csec = googleClientSecret ? googleClientSecret.value.trim() : "";
    sendIpc({ type: "SaveGoogleOAuthConfig", client_id: cid, client_secret: csec });
    if (googleClientSecret) googleClientSecret.value = "";
  });
}
if (btnGoogleSignin) {
  btnGoogleSignin.addEventListener("click", () => {
    sendIpc({ type: "SignInGoogle" });
  });
}
if (btnGoogleSync) {
  btnGoogleSync.addEventListener("click", () => {
    sendIpc({ type: "SyncNowGoogle" });
  });
}
if (btnGoogleSignout) {
  btnGoogleSignout.addEventListener("click", () => {
    sendIpc({ type: "SignOutGoogle" });
  });
}
if (accProvider) {
  const syncProviderFields = () => {
    const prov = accProvider.value;
    if (accSlot) accSlot.classList.toggle("hidden", prov !== "gmail");
    if (accCustomUrl) accCustomUrl.classList.toggle("hidden", prov !== "custom");
  };
  accProvider.addEventListener("change", syncProviderFields);
  syncProviderFields();
}
if (addAccountForm) {
  addAccountForm.addEventListener("submit", (event) => {
    event.preventDefault();
    const prov = accProvider ? accProvider.value : "gmail";
    const slotVal = accSlot && accSlot.value.trim() !== "" ? Number(accSlot.value) : null;
    sendIpc({
      type: "UpsertLinkedAccount",
      account: {
        id: "",
        label: accLabel ? accLabel.value.trim() : "",
        email: accEmail ? accEmail.value.trim() : "",
        provider: prov,
        google_slot: prov === "gmail" && Number.isInteger(slotVal) && slotVal >= 0 ? slotVal : null,
        custom_url: prov === "custom" && accCustomUrl ? accCustomUrl.value.trim() : "",
        is_primary: false,
        sort_order: lastProfilePayload && Array.isArray(lastProfilePayload.accounts)
          ? lastProfilePayload.accounts.length
          : 0
      }
    });
    addAccountForm.reset();
    if (accProvider) accProvider.dispatchEvent(new Event("change"));
    showToast(tr("set.acc_saved"));
  });
}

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

if (smartscreenCheckbox) {
  smartscreenCheckbox.addEventListener("change", () => {
    pushSettingsUpdate({ smartscreen_enabled: smartscreenCheckbox.checked });
    showToast(tr("set.toast_restart_required"));
  });
}

if (hardwareAccelerationCheckbox) {
  hardwareAccelerationCheckbox.addEventListener("change", () => {
    pushSettingsUpdate({ hardware_acceleration: hardwareAccelerationCheckbox.checked });
    showToast(tr("set.toast_restart_required"));
  });
}

if (searchEngineSelect) {
  searchEngineSelect.addEventListener("change", () => {
    const engine = searchEngineSelect.value || "google";
    if (customSearchUrlRow) {
      customSearchUrlRow.classList.toggle("hidden", engine !== "custom");
    }
    if (engine !== "custom") {
      pushSettingsUpdate({ search_engine: engine });
      showToast(tr("set.toast_saved"));
    } else if (customSearchUrlInput && customSearchUrlInput.value.trim().startsWith("https://") && customSearchUrlInput.value.includes("%s")) {
      pushSettingsUpdate({ search_engine: "custom", custom_search_url: customSearchUrlInput.value.trim() });
      showToast(tr("set.toast_saved"));
    }
  });
}

if (customSearchUrlInput) {
  customSearchUrlInput.addEventListener("change", () => {
    const raw = customSearchUrlInput.value.trim();
    if (!raw.startsWith("https://") || !raw.includes("%s")) {
      showToast(tr("set.toast_custom_search_invalid"));
      return;
    }
    pushSettingsUpdate({ search_engine: "custom", custom_search_url: raw });
    showToast(tr("set.toast_saved"));
  });
}

if (startupBehaviorSelect) {
  startupBehaviorSelect.addEventListener("change", () => {
    const behavior = startupBehaviorSelect.value === "restore_session" ? "restore_session" : "new_tab";
    const startupMode = behavior === "restore_session" ? "restore" : "newtab";
    pushSettingsUpdate({ startup_behavior: behavior, startup_mode: startupMode });
    showToast(tr("set.toast_saved"));
  });
}

if (btnSetDefaultBrowser) {
  btnSetDefaultBrowser.addEventListener("click", () => {
    sendIpc({ type: "OpenDefaultBrowserSettings" });
    showToast(tr("set.toast_default_registered"));
  });
}

if (aiEnabledCheckbox) {
  aiEnabledCheckbox.addEventListener("change", () => {
    pushSettingsUpdate({ ai_enabled: aiEnabledCheckbox.checked });
    showToast(tr("set.toast_saved"));
  });
}

if (aiProviderSelect) {
  aiProviderSelect.addEventListener("change", () => {
    const provider = aiProviderSelect.value === "lm_studio" ? "lm_studio" : "ollama";
    const defaultEndpoint = provider === "lm_studio" ? "http://127.0.0.1:1234" : "http://127.0.0.1:11434";
    if (aiEndpointInput) {
      aiEndpointInput.value = defaultEndpoint;
    }
    pushSettingsUpdate({ ai_provider: provider, ai_endpoint: defaultEndpoint });
    showToast(tr("set.toast_saved"));
  });
}

if (aiEndpointInput) {
  aiEndpointInput.addEventListener("change", () => {
    pushSettingsUpdate({ ai_endpoint: aiEndpointInput.value.trim() });
    showToast(tr("set.toast_saved"));
  });
}

if (aiModelSelect) {
  aiModelSelect.addEventListener("change", () => {
    pushSettingsUpdate({ ai_model: aiModelSelect.value });
    showToast(tr("set.toast_saved"));
  });
}

if (btnAiDetectModels) {
  btnAiDetectModels.addEventListener("click", () => {
    const provider = aiProviderSelect ? aiProviderSelect.value : "ollama";
    const endpoint = aiEndpointInput ? aiEndpointInput.value.trim() : "";
    if (aiModelsStatus) {
      aiModelsStatus.textContent = tr("set.ai_detecting");
    }
    sendIpc({ type: "LocalAiListModels", provider, endpoint });
  });
}

const origReceive8b = window.__rustyNavReceive;
if (typeof origReceive8b === "function") {
  window.__rustyNavReceive = (event) => {
    if (event && event.type === "LocalAiModelsResult") {
      if (event.ok && Array.isArray(event.models)) {
        if (aiModelSelect) {
          const prev = currentSettings.ai_model || "";
          aiModelSelect.innerHTML = "";
          const placeholder = document.createElement("option");
          placeholder.value = "";
          placeholder.textContent = tr("set.ai_model_none");
          aiModelSelect.appendChild(placeholder);
          for (const name of event.models) {
            const opt = document.createElement("option");
            opt.value = name;
            opt.textContent = name;
            aiModelSelect.appendChild(opt);
          }
          if (prev && event.models.includes(prev)) {
            aiModelSelect.value = prev;
          } else if (event.models.length > 0) {
            aiModelSelect.value = event.models[0];
            pushSettingsUpdate({ ai_model: event.models[0] });
          }
        }
        if (aiModelsStatus) {
          aiModelsStatus.textContent = tr("set.ai_models_found", { count: event.models.length });
        }
      } else if (aiModelsStatus) {
        aiModelsStatus.textContent = String(event.error || tr("set.ai_models_err"));
      }
      return;
    }
    return origReceive8b(event);
  };
}

adblockEnabledCheckbox.addEventListener("change", () => {
  const enabled = adblockEnabledCheckbox.checked;
  sendIpc({ type: "ToggleAdblock", enabled });
  showToast(enabled ? tr("set.toast_adblock_on") : tr("set.toast_adblock_off"));
});

function renderAdblockStatus(status) {
  lastAdblockStatus = status;
  if (adblockEnabledCheckbox && typeof status.enabled === "boolean") {
    adblockEnabledCheckbox.checked = status.enabled;
  }
  if (adblockModeSelect && status.mode) {
    adblockModeSelect.value = status.mode === "aggressive" ? "aggressive" : "standard";
  }
  if (adblockLastUpdatedEl) {
    const ts = Number(status.updated_at || 0);
    const rules = Number(status.rules_count || 0);
    if (ts > 0) {
      const dateStr = new Date(ts * 1000).toLocaleString();
      adblockLastUpdatedEl.textContent = rules > 0
        ? tr("set.adblock_lists_updated_count", { date: dateStr, count: rules.toLocaleString() })
        : tr("set.adblock_lists_updated", { date: dateStr });
    } else {
      adblockLastUpdatedEl.textContent = tr("set.adblock_lists_never");
    }
  }
}

if (adblockModeSelect) {
  adblockModeSelect.addEventListener("change", () => {
    const mode = adblockModeSelect.value === "aggressive" ? "aggressive" : "standard";
    sendIpc({ type: "SetAdblockMode", mode });
    const label = mode === "aggressive"
      ? tr("set.adblock_mode_aggressive")
      : tr("set.adblock_mode_standard");
    showToast(tr("set.toast_adblock_mode", { mode: label }));
  });
}

if (btnAdblockUpdateLists) {
  btnAdblockUpdateLists.addEventListener("click", () => {
    btnAdblockUpdateLists.disabled = true;
    btnAdblockUpdateLists.textContent = tr("set.adblock_updating");
    sendIpc({ type: "UpdateAdblockLists" });
  });
}

if (requireOsAuthCheckbox) {
  requireOsAuthCheckbox.addEventListener("change", () => {
    if (!requireOsAuthCheckbox.checked) {
      requireOsAuthCheckbox.checked = true;
      sendIpc({ type: "SetRequireOsAuth", enabled: false });
    } else {
      sendIpc({ type: "SetRequireOsAuth", enabled: true });
    }
  });
}

if (btnLockVault) {
  btnLockVault.addEventListener("click", () => {
    sendIpc({ type: "LockVaultNow" });
  });
}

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

const btnPickNotesDir = document.getElementById("btn-pick-notes-dir");
if (btnPickNotesDir) {
  btnPickNotesDir.addEventListener("click", () => {
    sendIpc({ type: "PickNotesDir" });
  });
}
const btnOpenNotesDir = document.getElementById("btn-open-notes-dir");
if (btnOpenNotesDir) {
  btnOpenNotesDir.addEventListener("click", () => {
    sendIpc({ type: "OpenNotesDir" });
  });
}
const btnResetNotesDir = document.getElementById("btn-reset-notes-dir");
if (btnResetNotesDir) {
  btnResetNotesDir.addEventListener("click", () => {
    pushSettingsUpdate({ notes_dir: null });
    showToast(tr("set.toast_notes_dir_reset"));
  });
}

let historyFtsTimer = null;

function appendSnippetWithMarks(container, rawSnippet) {
  const text = String(rawSnippet || "");
  const startMark = "\uE000";
  const endMark = "\uE001";
  let idx = 0;
  while (idx < text.length) {
    const start = text.indexOf(startMark, idx);
    if (start === -1) {
      container.appendChild(document.createTextNode(text.slice(idx)));
      break;
    }
    if (start > idx) {
      container.appendChild(document.createTextNode(text.slice(idx, start)));
    }
    const end = text.indexOf(endMark, start + 1);
    if (end === -1) {
      container.appendChild(document.createTextNode(text.slice(start + 1)));
      break;
    }
    const mark = document.createElement("mark");
    mark.textContent = text.slice(start + 1, end);
    container.appendChild(mark);
    idx = end + 1;
  }
}

function renderHistoryFtsResults(query, items) {
  if (!historyFtsSection || !historyFtsList) return;
  const trimmedQuery = String(query || "").trim();
  const list = Array.isArray(items) ? items : [];
  historyFtsList.textContent = "";
  if (trimmedQuery.length < 2 || !list.length) {
    historyFtsSection.classList.add("hidden");
    return;
  }
  historyFtsSection.classList.remove("hidden");
  for (const hit of list) {
    const li = document.createElement("li");
    li.className = "data-row clickable-row";
    li.addEventListener("click", (event) => {
      event.preventDefault();
      openHistoryUrl(hit.url);
    });
    const main = document.createElement("div");
    main.className = "row-main";
    const title = document.createElement("span");
    title.className = "row-title";
    title.textContent = hit.title || hit.url;
    const sub = document.createElement("span");
    sub.className = "row-sub";
    sub.textContent = hit.url;
    main.appendChild(title);
    main.appendChild(sub);
    if (hit.snippet) {
      const snip = document.createElement("div");
      snip.className = "history-fts-snippet";
      appendSnippetWithMarks(snip, hit.snippet);
      main.appendChild(snip);
    }
    li.appendChild(main);
    historyFtsList.appendChild(li);
  }
}

if (indexPageContentFtsCheckbox) {
  indexPageContentFtsCheckbox.addEventListener("change", () => {
    pushSettingsUpdate({ index_page_content_fts: indexPageContentFtsCheckbox.checked });
  });
}

historySearch.addEventListener("input", () => {
  const q = historySearch.value.trim();
  sendIpc({ type: "GetHistory", query: q || null, limit: 120 });
  if (historyFtsTimer) {
    clearTimeout(historyFtsTimer);
    historyFtsTimer = null;
  }
  if (q.length >= 2) {
    historyFtsTimer = setTimeout(() => {
      sendIpc({ type: "SearchHistoryFts", query: q, limit: 20 });
    }, 180);
  } else if (historyFtsSection && historyFtsList) {
    historyFtsList.textContent = "";
    historyFtsSection.classList.add("hidden");
  }
});

document.getElementById("btn-import-chrome").addEventListener("click", () => {
  sendIpc({ type: "ImportChromeBookmarks" });
});

function setImportButtonsDisabled(disabled) {
  if (btnImportBookmarksHtml) btnImportBookmarksHtml.disabled = disabled;
  if (btnImportBookmarksHtmlProfile) btnImportBookmarksHtmlProfile.disabled = disabled;
  if (btnImportPasswordsCsv) btnImportPasswordsCsv.disabled = disabled;
  if (btnImportPasswordsCsvVault) btnImportPasswordsCsvVault.disabled = disabled;
}

function startBookmarksHtmlImport() {
  setImportButtonsDisabled(true);
  if (importResultStatus) {
    importResultStatus.classList.remove("hidden");
    importResultStatus.style.color = "var(--text-secondary)";
    importResultStatus.textContent = tr("set.import_running");
  }
  sendIpc({ type: "ImportBookmarksHtml" });
}

function startPasswordsCsvImport() {
  setImportButtonsDisabled(true);
  if (importResultStatus) {
    importResultStatus.classList.remove("hidden");
    importResultStatus.style.color = "var(--text-secondary)";
    importResultStatus.textContent = tr("set.import_running");
  }
  sendIpc({ type: "ImportPasswordsCsv" });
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
  btnImportBookmarksHtml.addEventListener("click", startBookmarksHtmlImport);
}

if (btnImportBookmarksHtmlProfile) {
  btnImportBookmarksHtmlProfile.addEventListener("click", startBookmarksHtmlImport);
}

if (btnExportBookmarksHtml) {
  btnExportBookmarksHtml.addEventListener("click", () => {
    sendIpc({ type: "ExportBookmarksHtml" });
  });
}

if (btnImportPasswordsCsv) {
  btnImportPasswordsCsv.addEventListener("click", startPasswordsCsvImport);
}

if (btnImportPasswordsCsvVault) {
  btnImportPasswordsCsvVault.addEventListener("click", startPasswordsCsvImport);
}

if (btnExportPasswordsCsv) {
  btnExportPasswordsCsv.addEventListener("click", () => {
    if (!window.confirm(tr("set.export_pw_confirm"))) {
      return;
    }
    sendIpc({ type: "ExportPasswordsCsv" });
  });
}

if (btnCleanPasswordVault) {
  btnCleanPasswordVault.addEventListener("click", () => {
    if (!window.confirm(tr("set.clean_vault_confirm"))) {
      return;
    }
    sendIpc({ type: "CleanPasswordVault" });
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
  if (!origin || !password) {
    showToast(tr("set.pass_error"));
    return;
  }
  savePendingPassword = true;
  sendIpc({ type: "SavePassword", origin, username, password });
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

function appendFormattedInline(parent, text) {
  const tokenRe = /(\*\*[^*]+\*\*|`[^`]+`)/g;
  let lastIndex = 0;
  let match = tokenRe.exec(text);
  while (match !== null) {
    if (match.index > lastIndex) {
      parent.appendChild(document.createTextNode(text.slice(lastIndex, match.index)));
    }
    const token = match[0];
    if (token.startsWith("**") && token.endsWith("**")) {
      const strong = document.createElement("strong");
      strong.textContent = token.slice(2, -2);
      parent.appendChild(strong);
    } else if (token.startsWith("`") && token.endsWith("`")) {
      const code = document.createElement("code");
      code.textContent = token.slice(1, -1);
      parent.appendChild(code);
    }
    lastIndex = match.index + token.length;
    match = tokenRe.exec(text);
  }
  if (lastIndex < text.length) {
    parent.appendChild(document.createTextNode(text.slice(lastIndex)));
  }
}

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
      appendFormattedInline(heading, line.replace(/^#{2,3}\s+/, "").trim());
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
      appendFormattedInline(item, line.slice(2).trim());
      listEl.appendChild(item);
      continue;
    }
    listEl = null;
    const para = document.createElement("p");
    para.className = "update-notes-para";
    appendFormattedInline(para, line);
    fragment.appendChild(para);
  }
  return fragment;
}

function renderUpdateStatus(event) {
  lastUpdateEvent = event;
  currentUpdateState = event.state || "idle";
  if (btnRestartUpdate) {
    btnRestartUpdate.classList.toggle("hidden", currentUpdateState !== "ready");
  }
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

if (btnRestartUpdate) {
  btnRestartUpdate.addEventListener("click", () => {
    sendIpc({ type: "ApplyUpdateAndRestart" });
  });
}

sendIpc({ type: "GetSettings" });
sendIpc({ type: "UiReady", surface: "settings" });
sendIpc({ type: "ListSecurityExceptions" });
sendIpc({ type: "GetMcpStatus" });
sendIpc({ type: "GetVaultAuthState" });
sendIpc({ type: "GetAdblockStatus" });
