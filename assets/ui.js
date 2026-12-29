const chromeShell = document.getElementById("chrome-shell");
const tabsEl = document.getElementById("tabs");
const omniboxForm = document.getElementById("omnibox-form");
const omniboxInput = document.getElementById("omnibox-input");
const siteIndicator = document.getElementById("site-indicator");
const bangPill = document.getElementById("bang-pill");
const btnBack = document.getElementById("btn-back");
const btnForward = document.getElementById("btn-forward");
const btnReload = document.getElementById("btn-reload");
const btnOpacity = document.getElementById("btn-opacity");
const btnAddons = document.getElementById("btn-addons");
const btnReader = document.getElementById("btn-reader");
const btnMore = document.getElementById("btn-more");
const moreMenu = document.getElementById("more-menu");
const btnProfile = document.getElementById("btn-profile");
const profileOverlay = document.getElementById("profile-overlay");
const toolbarAvatarImg = document.getElementById("toolbar-avatar-img");
const toolbarAvatarFallback = document.getElementById("toolbar-avatar-fallback");
const popAvatarRing = document.getElementById("pop-avatar-ring");
const popAvatarImg = document.getElementById("pop-avatar-img");
const popAvatarFallback = document.getElementById("pop-avatar-fallback");
const popDisplayName = document.getElementById("pop-display-name");
const popProPill = document.getElementById("pop-pro-pill");
const popPrimaryEmail = document.getElementById("pop-primary-email");
const popQuota = document.getElementById("pop-quota");
const popLastSync = document.getElementById("pop-last-sync");
const btnPopSync = document.getElementById("btn-pop-sync");
const btnPopSignin = document.getElementById("btn-pop-signin");
const popAccountsList = document.getElementById("pop-accounts-list");
const btnPopAddEmail = document.getElementById("btn-pop-add-email");
const btnPopPasswords = document.getElementById("btn-pop-passwords");
const btnPopSettings = document.getElementById("btn-pop-settings");
let currentProfileState = null;
const menuNewTab = document.getElementById("menu-new-tab");
const menuNewWindow = document.getElementById("menu-new-window");
const menuHistory = document.getElementById("menu-history");
const menuDownloads = document.getElementById("menu-downloads");
const menuBookmarks = document.getElementById("menu-bookmarks");
const menuReader = document.getElementById("menu-reader");
const menuAddons = document.getElementById("menu-addons");
const menuResources = document.getElementById("menu-resources");
const menuFind = document.getElementById("menu-find");
const menuScreenshot = document.getElementById("menu-screenshot");
const menuSettings = document.getElementById("menu-settings");
const menuCheckUpdates = document.getElementById("menu-check-updates");
const btnShield = document.getElementById("btn-shield");
const btnEco = document.getElementById("btn-eco");
const btnEcoOverlay = document.getElementById("btn-eco-overlay");
const shieldBadge = document.getElementById("shield-badge");
const btnZoomPill = document.getElementById("btn-zoom-pill");
const zoomToast = document.getElementById("zoom-toast");
const zoomToastPct = document.getElementById("zoom-toast-pct");
const btnZoomToastReset = document.getElementById("btn-zoom-toast-reset");
let zoomToastTimer = null;
let zoomToastFadeTimer = null;
const btnPin = document.getElementById("btn-pin");
const incognitoBadge = document.getElementById("incognito-badge");
const btnMcpPill = document.getElementById("btn-mcp-pill");
const aiDrawer = document.getElementById("ai-drawer");
const aiDrawerModel = document.getElementById("ai-drawer-model");
const aiDrawerDisabledBanner = document.getElementById("ai-drawer-disabled-banner");
const btnAiOpenSettings = document.getElementById("btn-ai-open-settings");
const aiDrawerMessages = document.getElementById("ai-drawer-messages");
const aiIncludePage = document.getElementById("ai-include-page");
const aiIncludeSelection = document.getElementById("ai-include-selection");
const aiDrawerInput = document.getElementById("ai-drawer-input");
const btnAiSend = document.getElementById("btn-ai-send");
const btnAiClose = document.getElementById("btn-ai-close");
let aiDrawerOpen = false;
let aiEnabled = false;
let aiReqSeq = 1;
let aiModelLabel = "";
let mcpAuthorizedCount = 0;
let mcpActiveAuthorized = false;

function updateMcpPillUi() {
  if (!btnMcpPill) return;
  btnMcpPill.classList.toggle("authorized", mcpActiveAuthorized);
  const base = mcpActiveAuthorized ? tr("ui.mcp_panel_on") : tr("ui.mcp_active");
  btnMcpPill.textContent = mcpAuthorizedCount > 0 ? `${base} (${mcpAuthorizedCount})` : base;
}

function appendAiMessage(role, text) {
  if (!aiDrawerMessages) return;
  const el = document.createElement("div");
  el.className = `ai-msg ${role}`;
  el.textContent = text;
  aiDrawerMessages.appendChild(el);
  aiDrawerMessages.scrollTop = aiDrawerMessages.scrollHeight;
}

function syncAiDrawerEnabledUi() {
  if (aiDrawerDisabledBanner) {
    aiDrawerDisabledBanner.classList.toggle("hidden", aiEnabled);
  }
  if (aiDrawerInput) {
    aiDrawerInput.disabled = !aiEnabled;
  }
  if (btnAiSend) {
    btnAiSend.disabled = !aiEnabled;
  }
}

function toggleAiDrawer(forceState, notifyHost) {
  if (!aiDrawer) return;
  const next = typeof forceState === "boolean" ? forceState : !aiDrawerOpen;
  aiDrawerOpen = next;
  aiDrawer.classList.toggle("hidden", !next);
  document.body.classList.toggle("ai-drawer-open", next);
  syncAiDrawerEnabledUi();
  if (notifyHost) {
    sendIpc({ type: "SetLocalAiDrawerOpen", open: next });
  }
  if (next) {
    if (aiDrawerModel) {
      aiDrawerModel.textContent = aiModelLabel || tr("ui.ai_no_model");
    }
    if (aiEnabled && aiDrawerInput) {
      aiDrawerInput.focus();
    }
  }
}

function submitAiPrompt() {
  if (!aiEnabled) {
    syncAiDrawerEnabledUi();
    return;
  }
  if (!aiDrawerInput) return;
  const prompt = aiDrawerInput.value.trim();
  if (!prompt) return;
  aiDrawerInput.value = "";
  appendAiMessage("user", prompt);
  const reqId = aiReqSeq++;
  sendIpc({
    type: "LocalAiChat",
    request_id: reqId,
    prompt,
    include_page_context: Boolean(aiIncludePage && aiIncludePage.checked),
    include_selection: Boolean(aiIncludeSelection && aiIncludeSelection.checked)
  });
}
const btnUpdatePill = document.getElementById("btn-update-pill");
const sessionRestoreOverlay = document.getElementById("session-restore-overlay");
const sessionRestoreText = document.getElementById("session-restore-text");
const updateOverlay = document.getElementById("update-overlay");
const updateBannerText = document.getElementById("update-banner-text");
const updateProgressTrack = document.getElementById("update-progress-track");
const updateProgressFill = document.getElementById("update-progress-fill");
const updateProgressPct = document.getElementById("update-progress-pct");
const btnUpdateReleases = document.getElementById("btn-update-releases");
const btnUpdateLater = document.getElementById("btn-update-later");
const btnUpdateNow = document.getElementById("btn-update-now");
const RELEASES_FALLBACK_URL = "https://github.com/NelHsitoJobs/NavIto/releases/latest";
const dlWarningOverlay = document.getElementById("dl-warning-overlay");
const dlWarningText = document.getElementById("dl-warning-text");
const btnStar = document.getElementById("btn-star");
const bookmarksBar = document.getElementById("bookmarks-bar");
const resourceOverlay = document.getElementById("resource-overlay");
const resourceSummary = document.getElementById("resource-summary");
const resourceEcoBadge = document.getElementById("resource-eco-badge");
const resourceError = document.getElementById("resource-error");
const resourceProcessesBody = document.getElementById("resource-processes-body");
const resourceList = document.getElementById("resource-list");
const ctxPinTabBtn = document.getElementById("ctx-pin-tab");
const btnSidebarToggle = document.getElementById("btn-sidebar-toggle");
const tilingOverlay = document.getElementById("tiling-overlay");
const tilingSplitsEl = document.getElementById("tiling-splits");
const dockOverlay = document.getElementById("dock-overlay");
const detachIndicator = document.getElementById("detach-indicator");
const tabContextMenu = document.getElementById("tab-context-menu");
const btnDownloads = document.getElementById("btn-downloads");
const downloadsDot = document.getElementById("downloads-dot");
const downloadsProgressTrack = document.getElementById("downloads-progress-track");
const downloadsProgressFill = document.getElementById("downloads-progress-fill");
const chromeToast = document.getElementById("chrome-toast");
const peekBackdrop = document.getElementById("peek-backdrop");
const peekHeader = document.getElementById("peek-header");
const peekDomainEl = document.getElementById("peek-domain");
const peekUrlEl = document.getElementById("peek-url");
const btnPeekTab = document.getElementById("btn-peek-tab");
const btnPeekSplit = document.getElementById("btn-peek-split");
const btnPeekCopy = document.getElementById("btn-peek-copy");
const btnPeekClose = document.getElementById("btn-peek-close");
const screenshotCard = document.getElementById("screenshot-card");
const screenshotDimsEl = document.getElementById("screenshot-dims");
const screenshotImgEl = document.getElementById("screenshot-img");
const btnShotCopy = document.getElementById("btn-shot-copy");
const btnShotSave = document.getElementById("btn-shot-save");
const btnShotClose = document.getElementById("btn-shot-close");
const permissionOverlay = document.getElementById("permission-overlay");
const permIconEl = document.getElementById("perm-icon");
const permTextEl = document.getElementById("perm-text");
const permRememberCheckbox = document.getElementById("perm-remember");
const findBar = document.getElementById("find-bar");
const findInput = document.getElementById("find-input");
const paletteOverlay = document.getElementById("palette-overlay");
const paletteInput = document.getElementById("palette-input");
const paletteResultsEl = document.getElementById("palette-results");
const paletteStatus = document.getElementById("palette-status");
const paletteHintBtns = Array.from(document.querySelectorAll(".palette-hint-btn"));
const snapshotNameInput = document.getElementById("snapshot-name-input");
const btnSaveSnapshot = document.getElementById("btn-save-snapshot");
const workspaceSnapshotsList = document.getElementById("workspace-snapshots-list");
const btnSiteControl = document.getElementById("btn-site-control");
const siteControlOverlay = document.getElementById("site-control-overlay");
const btnScClose = document.getElementById("btn-sc-close");
const scDomainLabel = document.getElementById("sc-domain-label");
const scEmptyState = document.getElementById("sc-empty-state");
const scControlsBody = document.getElementById("sc-controls-body");
const scAdblockEnabled = document.getElementById("sc-adblock-enabled");
const scAdblockCount = document.getElementById("sc-adblock-count");
const scHideShorts = document.getElementById("sc-hide-shorts");
const scForceDark = document.getElementById("sc-force-dark");
const scCleanMode = document.getElementById("sc-clean-mode");
const scCustomCss = document.getElementById("sc-custom-css");
const btnScApplyCss = document.getElementById("btn-sc-apply-css");
const btnNotes = document.getElementById("btn-notes");
const notesDot = document.getElementById("notes-dot");
const notesOverlay = document.getElementById("notes-overlay");
const btnNotesClose = document.getElementById("btn-notes-close");
const notesDomainLabel = document.getElementById("notes-domain-label");
const notesSaveStatus = document.getElementById("notes-save-status");
const notesEmptyState = document.getElementById("notes-empty-state");
const notesBody = document.getElementById("notes-body");
const notesTextarea = document.getElementById("notes-textarea");
const btnNotesCopy = document.getElementById("btn-notes-copy");
const btnNotesClear = document.getElementById("btn-notes-clear");
const notesFileSelect = document.getElementById("notes-file-select");
const btnNotesNew = document.getElementById("btn-notes-new");
const btnNotesInsertUrl = document.getElementById("btn-notes-insert-url");
const btnNotesOpenFolder = document.getElementById("btn-notes-open-folder");
const btnNotesPickFolder = document.getElementById("btn-notes-pick-folder");

const BANG_LABELS = {
  "!g": "Google",
  "!yt": "YouTube",
  "!gh": "GitHub",
  "!w": "Wikipedia",
  "!tg": "Telegram",
  "!ddg": "DuckDuckGo"
};

const BACKDROP_CYCLE = ["solid", "frosted_acrylic", "pure_transparent"];

const PERMISSION_ICONS = {
  microphone: `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><rect x="6" y="2" width="4" height="7.5" rx="2" /><path d="M3.5 7.5a4.5 4.5 0 0 0 9 0M8 12v2M5.8 14h4.4" /></svg>`,
  camera: `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"><rect x="2" y="4" width="8.5" height="8" rx="1.5" /><path d="M10.5 6.7l3.5-2v6.6l-3.5-2z" /></svg>`,
  notifications: `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M8 2.2a3.8 3.8 0 0 0-3.8 3.8v2.6L3 11h10l-1.2-2.4V6A3.8 3.8 0 0 0 8 2.2zM6.5 12.6a1.6 1.6 0 0 0 3 0" /></svg>`,
  clipboard_read: `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="3.5" y="3.5" width="9" height="10.5" rx="1.4" /><path d="M6 2.2h4v2.3H6z" /></svg>`
};

let currentTabs = [];
let activeTabId = null;
let peekOpen = false;
let loadingTabIds = new Set();
let tabFavicons = new Map();
let downloadProgressMap = new Map();
let hasCompletedDownloadDot = false;
let chromeToastTimer = null;
let tiledTabIds = new Set();
let enableTabDetach = true;
let enableTiling = true;
let lastHostResults = [];
let workspaceSnapshots = [];
let pendingSnapshotSave = false;
let paletteItems = [];
let paletteIndex = 0;
let paletteOpen = false;
let tilingOpen = false;
let downloadsOpen = false;
let findOpen = false;
let draggingTabId = null;
let isDragging = false;
let activeDragState = null;
let suppressTabClickId = null;
let contextTabId = null;
let resourceOpen = false;
let readerModeActive = false;
let siteControlOpen = false;
let notesOpen = false;
let currentNoteDomain = "";
let currentNoteHasNote = false;
let currentNoteFile = "";
let currentNotesDir = "";
let noteFiles = [];
let noteDeleteConfirmTimer = null;
let noteDirty = false;
let noteSaveTimer = null;
let currentScriptlets = {
  domain: "",
  hide_shorts: false,
  force_dark: false,
  clean_mode: false,
  custom_css: ""
};
let lastFtsResults = [];
let lastFtsQuery = "";
let ftsDebounceTimer = null;
let lastOverlayRectsSig = "";
let resourcePollTimer = null;
let ecoMode = false;
let lastInputWasDeletion = false;
let activeTabLoading = false;
let pendingDangerousDownloadId = null;
let dismissedUpdateVersion = null;
let lastBookmarksItems = [];
let lastIsCurrentBookmarked = false;
let lastActiveUrl = "app://newtab";
let omniboxUserDirty = false;
let lastShieldEvent = null;
let lastResourceEvent = null;
let lastDangerousDownloadName = "";
let lastUpdateEvent = null;
let lastRestoreCount = 0;
let lastSplitRoot = null;
let updateNotesPanel = null;

const RELOAD_ICON_SVG = `<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><polyline points="23 4 23 10 17 10"/><path d="M20.49 15a9 9 0 1 1-2.12-9.36L23 10"/></svg>`;
const STOP_ICON_SVG = `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>`;
const NAVITO_LOGO_SVG = `<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><polygon points="3 11 22 2 13 21 11 13 3 11"></polygon></svg>`;
const GLOBE_FALLBACK_SVG = `<svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/><path d="M2 8h12M8 2a9.5 9.5 0 0 1 0 12M8 2a9.5 9.5 0 0 0 0 12"/></svg>`;

function stripNavitoPrefix(title) {
  const trimmed = String(title || "").trim();
  const prefixes = ["navito - ", "navito – ", "navito — "];
  const lower = trimmed.toLowerCase();
  for (const prefix of prefixes) {
    if (lower.startsWith(prefix)) {
      const cleaned = trimmed.slice(prefix.length).trim();
      if (cleaned) {
        return cleaned;
      }
    }
  }
  return trimmed;
}

function showChromeToast(message) {
  if (!chromeToast) {
    return;
  }
  syncOverlayTopOffset();
  chromeToast.textContent = message;
  chromeToast.classList.remove("hidden");
  syncChromeOverlayRects();
  clearTimeout(chromeToastTimer);
  chromeToastTimer = setTimeout(() => {
    chromeToast.classList.add("hidden");
    syncChromeOverlayRects();
  }, 1600);
}

function isExternalHttpUrl(url) {
  const lower = String(url || "").trim().toLowerCase();
  return lower.startsWith("http://") || lower.startsWith("https://");
}

function updateReaderControls() {
  const allowed = isExternalHttpUrl(lastActiveUrl);
  if (btnReader) {
    btnReader.classList.toggle("hidden", !allowed);
    btnReader.disabled = !allowed;
    btnReader.classList.toggle("active", allowed && readerModeActive);
  }
  if (menuReader) {
    menuReader.disabled = !allowed;
    menuReader.classList.toggle("active", allowed && readerModeActive);
  }
  if (btnSiteControl) {
    btnSiteControl.classList.toggle("hidden", !allowed);
    const anyScriptlet = Boolean(
      currentScriptlets.hide_shorts ||
      currentScriptlets.force_dark ||
      currentScriptlets.clean_mode ||
      (currentScriptlets.custom_css && currentScriptlets.custom_css.trim())
    );
    btnSiteControl.classList.toggle("active", allowed && anyScriptlet);
  }
}

function normalizeSiteDomain(rawUrl) {
  const value = String(rawUrl || "").trim();
  if (!value || !isExternalHttpUrl(value)) {
    return "";
  }
  try {
    return new URL(value).hostname.toLowerCase().replace(/^www\./, "").replace(/\.$/, "");
  } catch {
    return "";
  }
}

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

function flushPendingDomainNote() {
  if (noteSaveTimer) {
    clearTimeout(noteSaveTimer);
    noteSaveTimer = null;
  }
  if (!noteDirty || !currentNoteFile || !notesTextarea) {
    return;
  }
  const content = notesTextarea.value;
  noteDirty = false;
  sendIpc({
    type: "SaveNoteFile",
    name: currentNoteFile,
    content
  });
  if (notesSaveStatus) {
    notesSaveStatus.textContent = tr("ui.notes_saved");
  }
}

function scheduleSaveDomainNote() {
  if (!currentNoteFile || !notesTextarea) {
    return;
  }
  noteDirty = true;
  if (notesSaveStatus) {
    notesSaveStatus.textContent = tr("ui.notes_saving");
  }
  if (noteSaveTimer) {
    clearTimeout(noteSaveTimer);
  }
  noteSaveTimer = setTimeout(() => {
    flushPendingDomainNote();
  }, 350);
}

function resetNoteDeleteConfirm() {
  if (noteDeleteConfirmTimer) {
    clearTimeout(noteDeleteConfirmTimer);
    noteDeleteConfirmTimer = null;
  }
  if (btnNotesClear) {
    btnNotesClear.classList.remove("confirming");
    btnNotesClear.textContent = tr("ui.notes_delete");
  }
}

function renderNotesFileList(selectName) {
  if (notesDomainLabel) {
    notesDomainLabel.textContent = currentNotesDir || "";
    notesDomainLabel.title = currentNotesDir || "";
  }
  if (!notesFileSelect || !notesEmptyState || !notesBody) {
    return;
  }
  notesFileSelect.textContent = "";
  if (noteFiles.length === 0) {
    const opt = document.createElement("option");
    opt.value = "";
    opt.textContent = tr("ui.notes_select_ph");
    notesFileSelect.appendChild(opt);
    notesFileSelect.disabled = true;
    currentNoteFile = "";
    notesEmptyState.classList.remove("hidden");
    notesBody.classList.add("hidden");
    return;
  }
  notesFileSelect.disabled = false;
  notesEmptyState.classList.add("hidden");
  notesBody.classList.remove("hidden");
  for (const item of noteFiles) {
    const opt = document.createElement("option");
    opt.value = item.name;
    opt.textContent = item.title || item.name;
    notesFileSelect.appendChild(opt);
  }
  const preferred =
    (selectName && noteFiles.some((n) => n.name === selectName) && selectName) ||
    (currentNoteFile && noteFiles.some((n) => n.name === currentNoteFile) && currentNoteFile) ||
    noteFiles[0].name;
  const changed = preferred !== currentNoteFile;
  currentNoteFile = preferred;
  notesFileSelect.value = preferred;
  if (changed || selectName) {
    noteDirty = false;
    sendIpc({ type: "ReadNoteFile", name: preferred });
  }
}

function syncNotesUiForDomain() {
  renderNotesFileList(null);
}

function syncSiteControlUi() {
  const domain = normalizeSiteDomain(lastActiveUrl);
  const hasDomain = Boolean(domain);
  if (scDomainLabel) {
    scDomainLabel.textContent = hasDomain ? domain : "";
  }
  if (scEmptyState) {
    scEmptyState.classList.toggle("hidden", hasDomain);
  }
  if (scControlsBody) {
    scControlsBody.classList.toggle("hidden", !hasDomain);
  }
  if (scHideShorts) scHideShorts.checked = Boolean(currentScriptlets.hide_shorts);
  if (scForceDark) scForceDark.checked = Boolean(currentScriptlets.force_dark);
  if (scCleanMode) scCleanMode.checked = Boolean(currentScriptlets.clean_mode);
  if (scCustomCss && document.activeElement !== scCustomCss) {
    scCustomCss.value = currentScriptlets.custom_css || "";
  }
  syncSiteControlShieldUi();
  updateReaderControls();
}

function syncSiteControlShieldUi() {
  const activeDomain = normalizeSiteDomain(lastActiveUrl);
  const eventDomain = lastShieldEvent
    ? normalizeSiteDomain(lastShieldEvent.domain || "")
    : "";
  const matches = Boolean(lastShieldEvent && (!eventDomain || !activeDomain || eventDomain === activeDomain));
  const shieldActive = matches
    ? Boolean(lastShieldEvent.global_enabled && lastShieldEvent.site_enabled)
    : true;
  const count = matches ? Number(lastShieldEvent.blocked_count || 0) : 0;
  if (scAdblockEnabled) {
    scAdblockEnabled.checked = matches ? Boolean(lastShieldEvent.site_enabled) : true;
    scAdblockEnabled.disabled = Boolean(matches && !lastShieldEvent.global_enabled);
  }
  if (scAdblockCount) {
    scAdblockCount.textContent = count > 999 ? "999+" : String(count);
    scAdblockCount.classList.toggle("muted", !shieldActive);
  }
}

function closeSiteControl() {
  if (!siteControlOverlay || siteControlOverlay.classList.contains("hidden")) {
    return;
  }
  siteControlOpen = false;
  siteControlOverlay.classList.add("hidden");
  if (btnSiteControl) {
    btnSiteControl.classList.remove("open");
  }
  syncChromeOverlayRects();
}

function openSiteControl() {
  closeMoreMenu();
  closeProfileOverlay();
  closeNotesOverlay();
  closeResourceMonitor(false);
  closeTiling();
  closeFind();
  closePalette(false);
  closeDownloads();
  if (currentPanelMode !== "closed" && currentPanelMode !== "prompt") {
    sendIpc({ type: "CloseAddonsPanel" });
  }
  siteControlOpen = true;
  syncOverlayTopOffset();
  syncSiteControlUi();
  const domain = normalizeSiteDomain(lastActiveUrl);
  if (domain) {
    sendIpc({ type: "GetSiteScriptlets", domain });
  }
  siteControlOverlay.classList.remove("hidden");
  if (btnSiteControl) {
    btnSiteControl.classList.add("open");
  }
  syncChromeOverlayRects();
}

function saveCurrentSiteScriptlets() {
  const domain = normalizeSiteDomain(lastActiveUrl);
  if (!domain) {
    return;
  }
  const config = {
    domain,
    hide_shorts: Boolean(scHideShorts && scHideShorts.checked),
    force_dark: Boolean(scForceDark && scForceDark.checked),
    clean_mode: Boolean(scCleanMode && scCleanMode.checked),
    custom_css: scCustomCss ? scCustomCss.value : ""
  };
  currentScriptlets = config;
  updateReaderControls();
  sendIpc({ type: "SaveSiteScriptlets", config });
}

function closeNotesOverlay() {
  flushPendingDomainNote();
  resetNoteDeleteConfirm();
  if (!notesOverlay || notesOverlay.classList.contains("hidden")) {
    return;
  }
  notesOpen = false;
  notesOverlay.classList.add("hidden");
  if (btnNotes) {
    btnNotes.classList.remove("active");
  }
  syncChromeOverlayRects();
}

function openNotesOverlay() {
  closeMoreMenu();
  closeProfileOverlay();
  closeSiteControl();
  closeResourceMonitor(false);
  closeTiling();
  closeFind();
  closePalette(false);
  closeDownloads();
  if (currentPanelMode !== "closed" && currentPanelMode !== "prompt") {
    sendIpc({ type: "CloseAddonsPanel" });
  }
  notesOpen = true;
  resetNoteDeleteConfirm();
  syncOverlayTopOffset();
  renderNotesFileList(null);
  sendIpc({ type: "ListNotes" });
  notesOverlay.classList.remove("hidden");
  if (btnNotes) {
    btnNotes.classList.add("active");
  }
  syncChromeOverlayRects();
  if (currentNoteFile && notesTextarea) {
    notesTextarea.focus();
  }
}

function closeMoreMenu() {
  if (!moreMenu || moreMenu.classList.contains("hidden")) {
    return;
  }
  moreMenu.classList.add("hidden");
  if (btnMore) {
    btnMore.classList.remove("active");
  }
  syncChromeOverlayRects();
}

function closeProfileOverlay() {
  if (!profileOverlay || profileOverlay.classList.contains("hidden")) {
    return;
  }
  profileOverlay.classList.add("hidden");
  if (btnProfile) {
    btnProfile.classList.remove("active");
  }
  syncChromeOverlayRects();
}

function formatStorageQuota(bytes) {
  const num = Number(bytes || 0);
  if (!Number.isFinite(num) || num <= 0) return "";
  const gib = 1024 * 1024 * 1024;
  const tib = gib * 1024;
  if (num >= tib * 0.9) return (num / tib).toFixed(num % tib === 0 ? 0 : 1) + " TB";
  if (num >= gib * 0.9) return (num / gib).toFixed(num >= 100 * gib ? 0 : 1) + " GB";
  return Math.max(1, Math.round(num / (1024 * 1024))) + " MB";
}

function formatSyncTime(tsSeconds) {
  const num = Number(tsSeconds || 0);
  if (!Number.isFinite(num) || num <= 0) return tr("prof.never_synced");
  try {
    const dt = new Date(num * 1000);
    return tr("prof.last_sync", { time: dt.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) });
  } catch (_) {
    return tr("prof.never_synced");
  }
}

function applyRingClass(el, ringMode, isPro) {
  if (!el) return;
  el.classList.remove("ring-pro", "ring-accent", "ring-none");
  const mode = String(ringMode || "auto");
  if (mode === "pro" || (mode === "auto" && isPro)) {
    el.classList.add("ring-pro");
  } else if (mode === "accent") {
    el.classList.add("ring-accent");
  } else {
    el.classList.add("ring-none");
  }
}

function applyAvatarElement(imgEl, fallbackEl, avatarUrl, displayName) {
  const initial = (String(displayName || "N").trim().charAt(0) || "N").toUpperCase();
  if (fallbackEl) {
    fallbackEl.textContent = initial;
  }
  if (!imgEl) return;
  if (avatarUrl) {
    imgEl.onload = () => {
      imgEl.classList.remove("hidden");
      if (fallbackEl) fallbackEl.classList.add("hidden");
    };
    imgEl.onerror = () => {
      imgEl.classList.add("hidden");
      if (fallbackEl) fallbackEl.classList.remove("hidden");
    };
    imgEl.src = avatarUrl;
  } else {
    imgEl.removeAttribute("src");
    imgEl.classList.add("hidden");
    if (fallbackEl) fallbackEl.classList.remove("hidden");
  }
}

function renderProfileState(payload) {
  if (!payload || !payload.profile) return;
  currentProfileState = payload;
  const profile = payload.profile;
  const google = payload.google || {};
  const accounts = Array.isArray(payload.accounts) ? payload.accounts : [];
  const isPro = Boolean(google.is_pro || profile.google_is_pro);
  const connected = Boolean(google.connected);
  const syncing = Boolean(google.syncing);
  const displayName = profile.display_name || "NelHsito";

  applyRingClass(btnProfile, profile.ring_mode, isPro);
  applyRingClass(popAvatarRing, profile.ring_mode, isPro);
  applyAvatarElement(toolbarAvatarImg, toolbarAvatarFallback, payload.avatar_url, displayName);
  applyAvatarElement(popAvatarImg, popAvatarFallback, payload.avatar_url, displayName);

  if (popDisplayName) popDisplayName.textContent = displayName;
  if (popProPill) popProPill.classList.toggle("hidden", !isPro);
  if (popPrimaryEmail) {
    popPrimaryEmail.textContent = profile.primary_email || tr("prof.local_account");
  }
  if (popQuota) {
    if (connected && Number(google.storage_limit_bytes || 0) > 0) {
      const limit = formatStorageQuota(google.storage_limit_bytes);
      const used = formatStorageQuota(google.storage_used_bytes);
      popQuota.textContent = used
        ? tr("prof.quota_used_fmt", { used, limit })
        : tr("prof.quota_fmt", { limit });
    } else if (connected) {
      popQuota.textContent = tr("prof.connected");
    } else {
      popQuota.textContent = tr("prof.not_connected");
    }
  }
  if (popLastSync) {
    popLastSync.textContent = syncing ? tr("prof.syncing") : formatSyncTime(google.last_sync_at);
  }
  if (btnPopSync) {
    btnPopSync.classList.toggle("hidden", !connected);
    btnPopSync.disabled = syncing;
    btnPopSync.textContent = syncing ? tr("prof.syncing") : tr("prof.sync_now");
  }
  if (btnPopSignin) {
    btnPopSignin.classList.toggle("hidden", connected);
    btnPopSignin.disabled = syncing;
  }

  if (popAccountsList) {
    while (popAccountsList.firstChild) {
      popAccountsList.removeChild(popAccountsList.firstChild);
    }
    if (accounts.length === 0) {
      const empty = document.createElement("div");
      empty.className = "profile-empty-note";
      empty.textContent = tr("prof.emails_empty");
      popAccountsList.appendChild(empty);
    } else {
      for (const acc of accounts) {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "profile-account-item";
        btn.addEventListener("click", () => {
          closeProfileOverlay();
          sendIpc({ type: "OpenLinkedAccount", id: acc.id });
        });
        const badge = document.createElement("span");
        badge.className = "profile-account-badge";
        badge.textContent = String(acc.provider || "m").charAt(0).toUpperCase();
        const textWrap = document.createElement("span");
        textWrap.className = "profile-account-text";
        const lbl = document.createElement("span");
        lbl.className = "profile-account-label";
        lbl.textContent = acc.label || acc.email || acc.provider;
        const mail = document.createElement("span");
        mail.className = "profile-account-email";
        mail.textContent = acc.email || acc.custom_url || "";
        textWrap.appendChild(lbl);
        textWrap.appendChild(mail);
        btn.appendChild(badge);
        btn.appendChild(textWrap);
        popAccountsList.appendChild(btn);
      }
    }
  }
}

function syncOverlayTopOffset() {
  if (document.body.classList.contains("layout-sidebar")) {
    document.documentElement.style.setProperty("--resource-top", "0px");
    document.documentElement.style.setProperty("--overlay-top", "0px");
    return;
  }
  const topPx = Math.max(0, Math.round(chromeShell.getBoundingClientRect().bottom));
  document.documentElement.style.setProperty("--resource-top", topPx + "px");
  document.documentElement.style.setProperty("--overlay-top", topPx + "px");
}

function renderSessionRestoreText(count) {
  const safeCount = Number(count || 0);
  sessionRestoreText.textContent = safeCount === 1
    ? tr("ui.restore_one")
    : tr("ui.restore_many", { count: safeCount });
}

function syncChromeOverlayRects() {
  const candidates = [moreMenu, profileOverlay, siteControlOverlay, notesOverlay, paletteOverlay, tilingOverlay, permissionOverlay, sessionRestoreOverlay, updateOverlay, screenshotCard, chromeToast, updateNotesPanel, peekHeader];
  const anyVisible = candidates.some((el) => el && !el.classList.contains("hidden")) || peekOpen;
  document.documentElement.classList.toggle("overlay-open", anyVisible);
  document.body.classList.toggle("overlay-open", anyVisible);

  const rects = [];
  if (anyVisible) {
    syncOverlayTopOffset();
    for (const el of candidates) {
      if (!el || el.classList.contains("hidden")) {
        continue;
      }
      const r = el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0) {
        rects.push({
          x: Math.max(0, Math.floor(r.left)),
          y: Math.max(0, Math.floor(r.top)),
          width: Math.ceil(r.width),
          height: Math.ceil(r.height)
        });
      }
    }
  }

  const sig = JSON.stringify(rects);
  if (sig === lastOverlayRectsSig) {
    return;
  }
  lastOverlayRectsSig = sig;
  sendIpc({ type: "SetChromeOverlayRects", rects });
}

function buildTabFaviconElement(tab) {
  const wrap = document.createElement("span");
  wrap.className = "tab-favicon";
  if (loadingTabIds.has(tab.id)) {
    const spinner = document.createElement("span");
    spinner.className = "tab-spinner";
    wrap.appendChild(spinner);
    return wrap;
  }
  const url = String(tab.url || "").toLowerCase();
  if (url.startsWith("app://")) {
    wrap.classList.add("brand");
    wrap.innerHTML = NAVITO_LOGO_SVG;
    return wrap;
  }
  const favicon = tabFavicons.get(tab.id) || tab.favicon || "";
  if (favicon && (favicon.startsWith("data:image/") || favicon.startsWith("https://") || favicon.startsWith("http://"))) {
    const img = document.createElement("img");
    img.alt = "";
    img.draggable = false;
    img.setAttribute("draggable", "false");
    img.src = favicon;
    img.addEventListener("error", () => {
      wrap.classList.add("globe");
      wrap.innerHTML = GLOBE_FALLBACK_SVG;
    });
    wrap.appendChild(img);
    return wrap;
  }
  wrap.classList.add("globe");
  wrap.innerHTML = GLOBE_FALLBACK_SVG;
  return wrap;
}

function updateTabFaviconInPlace(tabId) {
  const tab = currentTabs.find((item) => item && item.id === tabId);
  if (!tab) {
    return;
  }
  const node = tabsEl.querySelector('.tab[data-tab-id="' + tabId + '"]');
  if (!node) {
    return;
  }
  const existing = node.querySelector(".tab-favicon");
  if (existing) {
    existing.replaceWith(buildTabFaviconElement(tab));
  }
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

function backdropLabel(mode) {
  switch (mode) {
    case "solid":
      return tr("ui.backdrop_solid");
    case "pure_transparent":
      return tr("ui.backdrop_transparent");
    default:
      return tr("ui.backdrop_acrylic");
  }
}

function permissionLabel(kind) {
  switch (kind) {
    case "microphone":
      return tr("ui.perm_microphone");
    case "camera":
      return tr("ui.perm_camera");
    case "notifications":
      return tr("ui.perm_notifications");
    case "clipboard_read":
      return tr("ui.perm_clipboard_read");
    default:
      return String(kind || "");
  }
}

function displayTabTitle(tab) {
  const raw = stripNavitoPrefix(tab && tab.title ? String(tab.title) : "");
  const url = tab && tab.url ? String(tab.url).toLowerCase() : "";
  if (url === "app://newtab" || raw === "Nueva pestaña" || raw === "New Tab") {
    return tr("ui.new_tab");
  }
  if (url === "app://settings" || raw === "Configuración" || raw === "Settings") {
    return tr("ui.settings");
  }
  if (url === "app://downloads" || raw === "Descargas" || raw === "Downloads") {
    return tr("ui.downloads");
  }
  return raw || tr("ui.new_tab");
}

function setReloadButtonState(isLoading) {
  activeTabLoading = Boolean(isLoading);
  btnReload.innerHTML = activeTabLoading ? STOP_ICON_SVG : RELOAD_ICON_SVG;
  btnReload.title = activeTabLoading ? tr("ui.stop") : tr("ui.reload");
  btnReload.setAttribute("aria-label", btnReload.title);
}

function triggerReloadSpin() {
  btnReload.classList.remove("spinning");
  void btnReload.offsetWidth;
  btnReload.classList.add("spinning");
}
let currentPanelMode = "closed";
let downloadsState = [];
let activePermission = null;
let currentBackdropMode = "frosted_acrylic";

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

function applyBackdropModeUi(mode) {
  currentBackdropMode = BACKDROP_CYCLE.includes(mode) ? mode : "frosted_acrylic";
  const cssAttr = backdropCssAttr(currentBackdropMode);
  document.documentElement.setAttribute("data-backdrop", cssAttr);
  document.body.setAttribute("data-backdrop", cssAttr);
  document.body.classList.toggle("solid-mode", currentBackdropMode === "solid");
  chromeShell.classList.remove("opacity-translucent", "opacity-glass", "opacity-solid");
  chromeShell.classList.add(currentBackdropMode === "solid" ? "opacity-solid" : "opacity-translucent");
  const label = backdropLabel(currentBackdropMode);
  btnOpacity.title = label;
  btnOpacity.setAttribute("aria-label", label);
}

function hexToRgbTriplet(hex) {
  const match = /^#?([0-9a-f]{6})$/i.exec(String(hex || "").trim());
  if (!match) {
    return null;
  }
  const num = parseInt(match[1], 16);
  return ((num >> 16) & 255) + ", " + ((num >> 8) & 255) + ", " + (num & 255);
}

function applyBrowserSettings(settings) {
  if (!settings) {
    return;
  }
  const root = document.documentElement;
  if (typeof settings.language === "string" && window.applyLanguage) {
    window.applyLanguage(settings.language);
    if (currentProfileState) {
      renderProfileState(currentProfileState);
    }
  }
  const accent = settings.accent_color || settings.theme_accent;
  if (accent) {
    root.style.setProperty("--accent", accent);
    const rgb = hexToRgbTriplet(accent);
    if (rgb) {
      root.style.setProperty("--accent-rgb", rgb);
    }
  }
  const backdropMode = resolveBackdropMode(settings);
  applyBackdropModeUi(backdropMode);
  if (typeof settings.glass_opacity === "number" && Number.isFinite(settings.glass_opacity)) {
    const acrylicAlpha = Math.min(0.65, Math.max(0.10, settings.glass_opacity));
    const frosted = Math.min(0.95, Math.max(0.76, settings.glass_opacity));
    root.style.setProperty("--acrylic-alpha", acrylicAlpha.toFixed(2));
    root.style.setProperty("--glass-opacity", frosted.toFixed(2));
    root.style.setProperty("--chrome-opacity", Math.min(0.96, frosted + 0.08).toFixed(2));
  }
  if (typeof settings.glass_blur_px === "number" && Number.isFinite(settings.glass_blur_px)) {
    root.style.setProperty("--glass-blur", Math.max(0, Math.min(32, settings.glass_blur_px)) + "px");
  }
  if (typeof settings.enable_tab_detach === "boolean") {
    enableTabDetach = settings.enable_tab_detach;
  }
  if (typeof settings.enable_tiling === "boolean") {
    enableTiling = settings.enable_tiling;
    if (!enableTiling && tilingOpen) {
      closeTiling();
    }
  }
  if (typeof settings.mcp_enabled === "boolean") {
    btnMcpPill.classList.toggle("hidden", !settings.mcp_enabled);
    updateMcpPillUi();
  }
  if (typeof settings.ai_enabled === "boolean") {
    aiEnabled = settings.ai_enabled;
    syncAiDrawerEnabledUi();
  }
  aiModelLabel = settings.ai_model || "";
  if (aiDrawerModel) {
    aiDrawerModel.textContent = aiModelLabel || tr("ui.ai_no_model");
  }
  if (typeof settings.eco_mode === "boolean") {
    applyEcoModeUi(settings.eco_mode);
    if (lastResourceEvent) {
      lastResourceEvent.eco_mode = settings.eco_mode;
    }
  }
  document.body.classList.remove("layout-top", "layout-compact", "layout-sidebar", "sidebar-collapsed");
  if (settings.layout_mode === "sidebar_left") {
    document.body.classList.add("layout-sidebar");
    if (settings.sidebar_collapsed) {
      document.body.classList.add("sidebar-collapsed");
    }
  } else if (settings.layout_mode === "compact_top") {
    document.body.classList.add("layout-compact");
  } else {
    document.body.classList.add("layout-top");
  }
  const showBar = Boolean(settings.show_bookmarks_bar) && settings.layout_mode !== "sidebar_left";
  const isSidebar = settings.layout_mode === "sidebar_left";
  if (btnSidebarToggle) {
    btnSidebarToggle.classList.toggle("hidden", !isSidebar);
    btnSidebarToggle.classList.toggle("active", isSidebar && Boolean(settings.sidebar_collapsed));
  }
  document.body.classList.toggle("with-bookmarks", showBar);
  bookmarksBar.classList.toggle("hidden", !showBar);
  if (showBar) {
    sendIpc({ type: "GetBookmarks" });
  }
  syncOverlayTopOffset();
  syncChromeOverlayRects();
  applyBackdropModeUi(backdropMode);
  setReloadButtonState(activeTabLoading);
  updateSiteIndicator(lastActiveUrl);
  renderTabs(currentTabs, activeTabId);
  renderBookmarks(lastBookmarksItems, lastIsCurrentBookmarked);
  if (lastShieldEvent) {
    applyShieldStats(lastShieldEvent);
  }
  if (activePermission) {
    showPermissionBanner(activePermission);
  }
  if (pendingDangerousDownloadId !== null) {
    dlWarningText.textContent = tr("ui.dl_danger_prompt", {
      name: lastDangerousDownloadName || tr("ui.dl_danger_fallback")
    });
  }
  if (resourceOpen && lastResourceEvent) {
    renderResourceMonitor(lastResourceEvent);
  }
  if (lastSplitRoot) {
    tilingSplitsEl.dataset.sig = "";
    renderSplitControls(lastSplitRoot);
  }
  if (lastUpdateEvent) {
    renderUpdateOverlay(lastUpdateEvent);
  }
  if (sessionRestoreOverlay && !sessionRestoreOverlay.classList.contains("hidden") && lastRestoreCount > 0) {
    renderSessionRestoreText(lastRestoreCount);
  }
}

function renderBookmarks(items, isCurrentBookmarked) {
  lastBookmarksItems = Array.isArray(items) ? items : [];
  lastIsCurrentBookmarked = Boolean(isCurrentBookmarked);
  btnStar.classList.toggle("bookmarked", lastIsCurrentBookmarked);
  bookmarksBar.innerHTML = "";
  const list = lastBookmarksItems;
  if (!list.length) {
    const empty = document.createElement("span");
    empty.className = "palette-empty";
    empty.textContent = tr("ui.bm_empty");
    bookmarksBar.appendChild(empty);
    return;
  }
  for (const item of list) {
    const chip = document.createElement("button");
    chip.type = "button";
    chip.className = "bm-chip";
    chip.title = item.url;
    chip.textContent = item.title || item.url;
    chip.addEventListener("click", () => sendIpc({ type: "Navigate", url: item.url }));
    bookmarksBar.appendChild(chip);
  }
}

function applyEcoModeUi(enabled) {
  ecoMode = Boolean(enabled);
  document.body.classList.toggle("eco-mode", ecoMode);
  if (btnEco) {
    btnEco.classList.toggle("active", ecoMode);
    btnEco.setAttribute("aria-pressed", String(ecoMode));
    btnEco.title = tr("ui.eco_toggle_title") + " — " + (ecoMode ? tr("ui.eco_on") : tr("ui.eco_off"));
  }
  if (btnEcoOverlay) {
    btnEcoOverlay.classList.toggle("active", ecoMode);
    btnEcoOverlay.setAttribute("aria-pressed", String(ecoMode));
  }
  if (resourceEcoBadge) {
    resourceEcoBadge.classList.toggle("hidden", !ecoMode);
    resourceEcoBadge.textContent = ecoMode ? tr("ui.eco_on") : tr("ui.eco_off");
  }
}

function isInternalResourceUrl(url) {
  const lower = String(url || "").trim().toLowerCase();
  return (
    lower.startsWith("app://") ||
    lower.startsWith("http://app.localhost") ||
    lower.startsWith("https://app.localhost") ||
    lower.startsWith("about:")
  );
}

function stopResourcePolling() {
  if (resourcePollTimer !== null) {
    clearInterval(resourcePollTimer);
    resourcePollTimer = null;
  }
}

function startResourcePolling() {
  stopResourcePolling();
  resourcePollTimer = setInterval(() => {
    if (!resourceOpen) {
      stopResourcePolling();
      return;
    }
    sendIpc({ type: "GetResourceStats" });
  }, 1500);
}

function showResourceError(message) {
  if (!resourceError) {
    return;
  }
  if (!message) {
    resourceError.textContent = "";
    resourceError.classList.add("hidden");
    return;
  }
  resourceError.textContent = message;
  resourceError.classList.remove("hidden");
}

function renderResourceMonitor(event) {
  lastResourceEvent = event;
  const list = Array.isArray(event.tabs) ? event.tabs : [];
  const procs = Array.isArray(event.processes) ? event.processes : [];
  const activeCount = Number(event.active_count || 0);
  const hibernatedCount = Number(event.hibernated_count || 0);
  const totalRam = Number(event.total_ram_mb || 0);
  const procCount = Number(event.process_count || procs.length || 0);
  if (typeof event.eco_mode === "boolean") {
    applyEcoModeUi(event.eco_mode);
  }
  resourceSummary.textContent = tr("ui.res_summary_full", {
    ram: totalRam.toFixed(1),
    procs: procCount,
    active: activeCount,
    hibernated: hibernatedCount
  });

  if (resourceProcessesBody) {
    resourceProcessesBody.innerHTML = "";
    if (!procs.length) {
      const trEl = document.createElement("tr");
      const tdEl = document.createElement("td");
      tdEl.colSpan = 5;
      tdEl.className = "res-empty-cell";
      tdEl.textContent = tr("ui.res_no_procs");
      trEl.appendChild(tdEl);
      resourceProcessesBody.appendChild(trEl);
    } else {
      for (const proc of procs) {
        const row = document.createElement("tr");

        const nameTd = document.createElement("td");
        nameTd.className = "res-proc-name";
        nameTd.textContent = String(proc.name || "");
        nameTd.title = String(proc.name || "") + " (PID " + String(proc.pid || "") + ")";

        const pidTd = document.createElement("td");
        pidTd.className = "num";
        pidTd.textContent = String(proc.pid || "");

        const ramTd = document.createElement("td");
        ramTd.className = "num";
        ramTd.textContent = Number(proc.ram_mb || 0).toFixed(1) + " MB";

        const cpuTd = document.createElement("td");
        cpuTd.className = "num";
        cpuTd.textContent = Number(proc.cpu_pct || 0).toFixed(1) + "%";

        const actTd = document.createElement("td");
        actTd.className = "act";
        if (proc.is_self) {
          const badge = document.createElement("span");
          badge.className = "res-proc-protected";
          badge.textContent = tr("ui.res_protected");
          actTd.appendChild(badge);
        } else {
          const endBtn = document.createElement("button");
          endBtn.type = "button";
          endBtn.className = "res-kill-btn";
          endBtn.textContent = tr("ui.res_end");
          endBtn.addEventListener("click", () => {
            showResourceError("");
            sendIpc({ type: "TerminateProcess", pid: Number(proc.pid) });
          });
          actTd.appendChild(endBtn);
        }

        row.append(nameTd, pidTd, ramTd, cpuTd, actTd);
        resourceProcessesBody.appendChild(row);
      }
    }
  }

  resourceList.innerHTML = "";

  for (const item of list) {
    const chip = document.createElement("div");
    chip.className = "res-chip";

    const meta = document.createElement("div");
    meta.className = "dl-meta";

    const name = document.createElement("span");
    name.className = "dl-name";
    name.textContent = (item.pinned ? "📌 " : "") + (item.is_playing_audio ? "🔊 " : "") + (displayTabTitle(item) || item.url);

    const status = document.createElement("span");
    status.className = "res-status " + item.status;
    status.textContent = item.status === "active"
      ? tr("ui.res_active")
      : item.status === "hibernated"
        ? tr("ui.res_hibernated")
        : tr("ui.res_background");

    meta.appendChild(name);
    meta.appendChild(status);
    chip.appendChild(meta);

    if (item.status === "background" && !item.is_playing_audio && !isInternalResourceUrl(item.url)) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "dl-action";
      btn.textContent = tr("ui.res_hibernate");
      btn.addEventListener("click", () => sendIpc({ type: "HibernateTab", tab_id: item.tab_id }));
      chip.appendChild(btn);
    }

    resourceList.appendChild(chip);
  }
}

function syncResourceTopOffset() {
  syncOverlayTopOffset();
}

function openResourceMonitor() {
  closeMoreMenu();
  closeProfileOverlay();
  closeSiteControl();
  closeNotesOverlay();
  closeTiling();
  closeDownloads();
  closeFind();
  closePalette(false);
  resourceOpen = true;
  syncOverlayTopOffset();
  document.documentElement.classList.add("resource-open");
  document.body.classList.add("resource-open");
  showResourceError("");
  resourceOverlay.classList.remove("hidden");
  syncChromeOverlayRects();
  sendIpc({ type: "GetResourceStats" });
  startResourcePolling();
}

function closeResourceMonitor(notifyBackend = true) {
  const wasOpen = resourceOpen;
  resourceOpen = false;
  stopResourcePolling();
  document.documentElement.classList.remove("resource-open");
  document.body.classList.remove("resource-open");
  showResourceError("");
  resourceOverlay.classList.add("hidden");
  syncChromeOverlayRects();
  if (notifyBackend && wasOpen) {
    sendIpc({ type: "CloseResourceMonitor" });
  }
}

function tabDomainInitial(tab) {
  try {
    if (tab.url && tab.url.startsWith("http")) {
      const host = new URL(tab.url).hostname.replace(/^www\./i, "");
      return (host[0] || "V").toUpperCase();
    }
  } catch (_) {}
  return ((tab.title || "V")[0] || "V").toUpperCase();
}

function isNewTabUrl(url) {
  const normalized = String(url ?? "").trim().toLowerCase();
  return (
    normalized === "" ||
    normalized === "about:blank" ||
    normalized === "app://newtab" ||
    normalized === "app://newtab/" ||
    normalized === "app://newtab/newtab.html" ||
    normalized === "http://app.localhost/newtab" ||
    normalized === "http://app.localhost/newtab/" ||
    normalized === "https://app.localhost/newtab" ||
    normalized === "https://app.localhost/newtab/"
  );
}

function formatOmniboxUrl(url) {
  return isNewTabUrl(url) ? "" : String(url);
}

function syncOmniboxForUrl(url, force) {
  if (force || document.activeElement !== omniboxInput) {
    omniboxInput.value = formatOmniboxUrl(url);
    omniboxUserDirty = false;
    updateBangPill(omniboxInput.value);
  }
}

function updateSiteIndicator(url) {
  lastActiveUrl = isNewTabUrl(url) ? "app://newtab" : String(url);
  const isNewtab = isNewTabUrl(lastActiveUrl);
  document.body.classList.toggle("on-newtab", isNewtab);
  const isSecure = typeof url === "string" && url.startsWith("https://");
  siteIndicator.classList.toggle("secure", isSecure);
  if (isSecure) {
    siteIndicator.title = tr("ui.site_secure");
  } else if (isNewtab) {
    siteIndicator.title = tr("ui.site_newtab");
  } else {
    siteIndicator.title = tr("ui.site_web");
  }
  updateReaderControls();
}

function updateBangPill(value) {
  const token = (value.trim().split(/\s+/)[0] || "").toLowerCase();
  const label = BANG_LABELS[token];
  if (label) {
    bangPill.textContent = label;
    bangPill.classList.remove("hidden");
  } else {
    bangPill.classList.add("hidden");
  }
}

function collectTiledIds(node, out) {
  if (!node || typeof node !== "object") {
    return;
  }
  if (node.kind === "leaf" && typeof node.tab_id === "number") {
    out.add(node.tab_id);
    return;
  }
  collectTiledIds(node.first, out);
  collectTiledIds(node.second, out);
}

function collectSplitNodes(node, out) {
  if (!node || typeof node !== "object" || node.kind !== "split") {
    return;
  }
  out.push({
    id: node.id,
    direction: node.direction,
    ratio: typeof node.ratio === "number" ? node.ratio : 0.5
  });
  collectSplitNodes(node.first, out);
  collectSplitNodes(node.second, out);
}

function renderSplitControls(root) {
  if (!tilingSplitsEl) {
    return;
  }
  const splits = [];
  collectSplitNodes(root, splits);
  if (splits.length === 0) {
    tilingSplitsEl.innerHTML = "";
    tilingSplitsEl.dataset.sig = "";
    tilingSplitsEl.classList.add("hidden");
    return;
  }
  tilingSplitsEl.classList.remove("hidden");
  const sig = splits.map((s) => s.id + ":" + s.direction).join(",");
  if (tilingSplitsEl.dataset.sig === sig) {
    splits.forEach((split) => {
      const slider = tilingSplitsEl.querySelector('input[data-split-id="' + split.id + '"]');
      const val = tilingSplitsEl.querySelector('span[data-split-val="' + split.id + '"]');
      const pct = Math.round(split.ratio * 100);
      if (slider && document.activeElement !== slider) {
        slider.value = String(pct);
      }
      if (val && document.activeElement !== slider) {
        val.textContent = pct + "%";
      }
    });
    return;
  }
  tilingSplitsEl.dataset.sig = sig;
  tilingSplitsEl.innerHTML = "";
  splits.forEach((split, idx) => {
    const wrap = document.createElement("div");
    wrap.className = "tile-split-control";

    const label = document.createElement("span");
    label.textContent = (split.direction === "vertical" ? "↕" : "↔") + " " + (idx + 1);

    const slider = document.createElement("input");
    slider.type = "range";
    slider.min = "20";
    slider.max = "80";
    slider.step = "1";
    slider.dataset.splitId = String(split.id);
    const pct = Math.round(split.ratio * 100);
    slider.value = String(pct);

    const val = document.createElement("span");
    val.className = "tile-split-val";
    val.dataset.splitVal = String(split.id);
    val.textContent = pct + "%";

    slider.addEventListener("input", () => {
      const nextPct = Number(slider.value);
      val.textContent = nextPct + "%";
      sendIpc({
        type: "SetSplitRatio",
        split_id: split.id,
        ratio: nextPct / 100
      });
    });

    const resetBtn = document.createElement("button");
    resetBtn.type = "button";
    resetBtn.className = "tile-split-reset";
    resetBtn.textContent = "50/50";
    resetBtn.title = tr("ui.split_reset_title");
    resetBtn.addEventListener("click", () => {
      slider.value = "50";
      val.textContent = "50%";
      sendIpc({
        type: "SetSplitRatio",
        split_id: split.id,
        ratio: 0.5
      });
    });

    wrap.append(label, slider, val, resetBtn);
    tilingSplitsEl.appendChild(wrap);
  });
}

function updateTileLayout(root, activeId) {
  lastSplitRoot = root;
  const next = new Set();
  collectTiledIds(root, next);
  tiledTabIds = next.size > 1 ? next : new Set();
  if (typeof activeId === "number") {
    activeTabId = activeId;
  }
  renderSplitControls(root);
  renderTabs(currentTabs, activeTabId);
}

function positionTilingOverlay() {
  if (!tilingOverlay) {
    return;
  }
  if (document.body.classList.contains("layout-sidebar")) {
    tilingOverlay.style.top = "";
    tilingOverlay.style.right = "";
    tilingOverlay.style.left = "";
    return;
  }
  const shellRect = chromeShell.getBoundingClientRect();
  const topPx = Math.max(0, Math.round(shellRect.bottom + 4));
  tilingOverlay.style.left = "";
  tilingOverlay.style.right = "12px";
  tilingOverlay.style.top = topPx + "px";
}

function openTiling() {
  if (!enableTiling) {
    return;
  }
  closeMoreMenu();
  closeProfileOverlay();
  closeSiteControl();
  closeNotesOverlay();
  closePalette(false);
  closeDownloads();
  closeFind();
  tilingOpen = true;
  renderWorkspaceSnapshots();
  syncOverlayTopOffset();
  positionTilingOverlay();
  tilingOverlay.classList.remove("hidden");
  syncChromeOverlayRects();
  sendIpc({ type: "ListWorkspaceSnapshots" });
}

function closeTiling() {
  const wasOpen = tilingOpen;
  tilingOpen = false;
  tilingOverlay.classList.add("hidden");
  if (wasOpen) {
    syncChromeOverlayRects();
  }
}

function clearDropClasses() {
  const nodes = tabsEl.querySelectorAll(".tab");
  nodes.forEach((node) => node.classList.remove("dragging", "drop-before", "drop-after"));
  dockOverlay.querySelectorAll(".dock-zone").forEach((z) => z.classList.remove("hot"));
}

function hideDragOverlays() {
  detachIndicator.classList.add("hidden");
  dockOverlay.classList.add("hidden");
  clearDropClasses();
}

function applyDockPreview(active, insertIndex) {
  clearDropClasses();
  chromeShell.classList.toggle("drop-target-active", active);
  if (!active) {
    return;
  }
  const tabNodes = Array.from(tabsEl.querySelectorAll(".tab"));
  if (tabNodes.length === 0) {
    return;
  }
  const clamped = Math.max(0, Math.min(insertIndex, tabNodes.length));
  if (clamped < tabNodes.length) {
    tabNodes[clamped].classList.add("drop-before");
  } else {
    tabNodes[tabNodes.length - 1].classList.add("drop-after");
  }
}

function computeDropTarget(clientX, clientY) {
  const isVertical = document.body.classList.contains("layout-sidebar");
  const tabNodes = Array.from(tabsEl.querySelectorAll(".tab"));
  for (let i = 0; i < tabNodes.length; i += 1) {
    const rect = tabNodes[i].getBoundingClientRect();
    const coord = isVertical ? clientY : clientX;
    const mid = isVertical ? rect.top + rect.height / 2 : rect.left + rect.width / 2;
    const end = isVertical ? rect.bottom : rect.right;
    if (coord < mid) {
      return { index: i, node: tabNodes[i], position: "before" };
    }
    if (coord <= end) {
      return { index: i + 1, node: tabNodes[i], position: "after" };
    }
  }
  const last = tabNodes[tabNodes.length - 1] || null;
  return { index: tabNodes.length, node: last, position: "after" };
}

function detectDockZone(clientX, clientY) {
  const zones = Array.from(dockOverlay.querySelectorAll(".dock-zone"));
  for (const zoneEl of zones) {
    const rect = zoneEl.getBoundingClientRect();
    if (clientX >= rect.left && clientX <= rect.right && clientY >= rect.top && clientY <= rect.bottom) {
      return { zone: zoneEl.dataset.zone, el: zoneEl };
    }
  }
  const width = window.innerWidth || 1;
  const height = window.innerHeight || 1;
  const relX = clientX / width;
  const relY = clientY / height;
  if (relX < 0.35) return { zone: "left", el: dockOverlay.querySelector('[data-zone="left"]') };
  if (relX > 0.65) return { zone: "right", el: dockOverlay.querySelector('[data-zone="right"]') };
  if (relY < 0.5) return { zone: "top", el: dockOverlay.querySelector('[data-zone="top"]') };
  return { zone: "bottom", el: dockOverlay.querySelector('[data-zone="bottom"]') };
}

function openTabContextMenu(event, tabId) {
  event.preventDefault();
  event.stopPropagation();
  closeTiling();
  closeDownloads();
  closeFind();
  closePalette(false);
  contextTabId = tabId;
  const targetTab = currentTabs.find((t) => t.id === tabId);
  ctxPinTabBtn.textContent = targetTab && targetTab.pinned ? tr("ui.ctx_unpin") : tr("ui.ctx_pin");
  tabContextMenu.classList.remove("hidden");

  const shellRect = chromeShell.getBoundingClientRect();
  const menuW = tabContextMenu.offsetWidth || 320;
  const menuH = tabContextMenu.offsetHeight || 34;
  const rawLeft = event.clientX - shellRect.left;
  const rawTop = event.clientY - shellRect.top + 6;
  const clampedLeft = Math.max(6, Math.min(rawLeft, shellRect.width - menuW - 6));
  const clampedTop = Math.max(6, Math.min(rawTop, shellRect.height - menuH - 4));
  tabContextMenu.style.left = clampedLeft + "px";
  tabContextMenu.style.top = clampedTop + "px";
}

function closeTabContextMenu() {
  contextTabId = null;
  tabContextMenu.classList.add("hidden");
}

let dragMoveRafId = null;
let pendingDragMove = null;
let pendingTabsRender = null;

function cancelPendingDragMove() {
  if (dragMoveRafId !== null) {
    cancelAnimationFrame(dragMoveRafId);
    dragMoveRafId = null;
  }
  pendingDragMove = null;
}

function scheduleTabDragMove(tabId, screenX, screenY) {
  pendingDragMove = { tab_id: tabId, screen_x: screenX, screen_y: screenY };
  if (dragMoveRafId !== null) {
    return;
  }
  dragMoveRafId = requestAnimationFrame(() => {
    dragMoveRafId = null;
    if (!pendingDragMove) {
      return;
    }
    const payload = pendingDragMove;
    pendingDragMove = null;
    sendIpc({
      type: "TabDragMove",
      tab_id: payload.tab_id,
      screen_x: payload.screen_x,
      screen_y: payload.screen_y
    });
  });
}

function resetDragState() {
  cancelPendingDragMove();
  if (activeDragState) {
    const { el, pointerId } = activeDragState;
    if (el && typeof pointerId === "number") {
      try {
        el.releasePointerCapture(pointerId);
      } catch (_) {}
    }
    activeDragState = null;
  }
  draggingTabId = null;
  isDragging = false;
  hideDragOverlays();
  if (pendingTabsRender) {
    const queued = pendingTabsRender;
    pendingTabsRender = null;
    renderTabs(queued.tabs, queued.activeId);
  }
}

function handleTabPointerMove(moveEvent) {
  const state = activeDragState;
  if (!state || moveEvent.pointerId !== state.pointerId || state.detached || draggingTabId !== state.tabId) {
    return;
  }
  const dx = moveEvent.clientX - state.startX;
  const dy = moveEvent.clientY - state.startY;
  const absDx = Math.abs(dx);
  const absDy = Math.abs(dy);
  const dist = Math.hypot(dx, dy);

  if (currentTabs.length === 1) {
    if (dist <= 6) {
      return;
    }
    const targetTabId = state.tabId;
    state.mode = "single-drag";
    state.detached = true;
    suppressTabClickId = targetTabId;
    setTimeout(() => {
      if (suppressTabClickId === targetTabId) {
        suppressTabClickId = null;
      }
    }, 150);
    resetDragState();
    sendIpc({ type: "StartSingleTabDrag" });
    return;
  }

  if (!state.moved && absDx <= 6 && absDy <= 6) {
    return;
  }
  state.moved = true;
  isDragging = true;
  state.el.classList.add("dragging");

  if (moveEvent.shiftKey && enableTiling) {
    state.mode = "dock";
    detachIndicator.classList.add("hidden");
    dockOverlay.classList.remove("hidden");
    clearDropClasses();
    state.el.classList.add("dragging");
    const hit = detectDockZone(moveEvent.clientX, moveEvent.clientY);
    state.dockZone = hit.zone;
    if (hit.el) {
      hit.el.classList.add("hot");
    }
    return;
  }

  dockOverlay.classList.add("hidden");
  if (document.body.classList.contains("layout-sidebar")) {
    const shellRect = chromeShell ? chromeShell.getBoundingClientRect() : null;
    const exitedSidebar = shellRect
      ? moveEvent.clientX > shellRect.right + 8 || moveEvent.clientX < shellRect.left - 8
      : absDx > 24;
    if ((enableTabDetach || enableTiling) && exitedSidebar && currentTabs.length > 1) {
      state.mode = "tile-or-detach";
      detachIndicator.classList.add("hidden");
      clearDropClasses();
      state.el.classList.add("dragging");
      scheduleTabDragMove(state.tabId, moveEvent.screenX, moveEvent.screenY);
      return;
    }
  } else if ((enableTabDetach || enableTiling) && absDy > 24 && currentTabs.length > 1) {
    state.mode = "tile-or-detach";
    detachIndicator.classList.add("hidden");
    clearDropClasses();
    state.el.classList.add("dragging");
    scheduleTabDragMove(state.tabId, moveEvent.screenX, moveEvent.screenY);
    return;
  }

  if (state.mode === "tile-or-detach") {
    cancelPendingDragMove();
    sendIpc({
      type: "TabDragMove",
      tab_id: state.tabId,
      screen_x: moveEvent.screenX,
      screen_y: moveEvent.screenY
    });
  }

  state.mode = "reorder";
  detachIndicator.classList.add("hidden");
  clearDropClasses();
  state.el.classList.add("dragging");
  const target = computeDropTarget(moveEvent.clientX, moveEvent.clientY);
  state.dropIndex = target.index;
  if (target.node && target.node.dataset.tabId !== String(state.tabId)) {
    target.node.classList.add(target.position === "before" ? "drop-before" : "drop-after");
  }
}

function handleTabPointerUp(upEvent) {
  const state = activeDragState;
  if (!state) {
    resetDragState();
    return;
  }
  if (upEvent && upEvent.pointerId !== state.pointerId) {
    return;
  }
  const snapshot = {
    tabId: state.tabId,
    moved: state.moved,
    detached: state.detached,
    mode: state.mode,
    dropIndex: state.dropIndex,
    dockZone: state.dockZone,
    screenX: upEvent ? upEvent.screenX : state.startX,
    screenY: upEvent ? upEvent.screenY : state.startY
  };
  resetDragState();

  if (snapshot.detached || !snapshot.moved) {
    return;
  }

  suppressTabClickId = snapshot.tabId;
  setTimeout(() => {
    if (suppressTabClickId === snapshot.tabId) {
      suppressTabClickId = null;
    }
  }, 120);

  if (snapshot.mode === "tile-or-detach") {
    sendIpc({
      type: "TabDragEnd",
      tab_id: snapshot.tabId,
      screen_x: snapshot.screenX,
      screen_y: snapshot.screenY
    });
  } else if (snapshot.mode === "dock" && snapshot.dockZone && enableTiling) {
    sendIpc({
      type: "TileAttachTab",
      tab_id: snapshot.tabId,
      zone: snapshot.dockZone
    });
  } else if (snapshot.mode === "reorder" && typeof snapshot.dropIndex === "number") {
    const fromIndex = currentTabs.findIndex((t) => t.id === snapshot.tabId);
    let newIndex = snapshot.dropIndex;
    if (fromIndex >= 0 && newIndex > fromIndex) {
      newIndex -= 1;
    }
    if (fromIndex >= 0 && newIndex !== fromIndex) {
      const targetTab = currentTabs[newIndex];
      if (!targetTab || targetTab.id !== snapshot.tabId) {
        sendIpc({ type: "ReorderTab", tab_id: snapshot.tabId, new_index: Math.max(0, newIndex) });
      }
    }
  }
}

function startTabPointerDrag(event, tabId, el) {
  if (event.button !== 0 || event.target.closest(".tab-close, .tab-audio")) {
    return;
  }
  event.stopPropagation();
  closeTabContextMenu();
  resetDragState();

  const pointerId = event.pointerId;
  draggingTabId = tabId;
  activeDragState = {
    tabId,
    el,
    pointerId,
    startX: event.clientX,
    startY: event.clientY,
    moved: false,
    detached: false,
    mode: "reorder",
    dropIndex: null,
    dockZone: null
  };
  try {
    el.setPointerCapture(pointerId);
  } catch (_) {}
}

window.addEventListener("pointermove", handleTabPointerMove);
window.addEventListener("pointerup", handleTabPointerUp);
window.addEventListener("pointercancel", resetDragState);
window.addEventListener("blur", resetDragState);
window.addEventListener("dragend", resetDragState);
if (tabsEl) {
  tabsEl.addEventListener("dragstart", (event) => {
    event.preventDefault();
  });
}

function renderTabs(tabs, activeId) {
  if (activeDragState) {
    pendingTabsRender = { tabs, activeId };
    return;
  }
  const prevActiveId = activeTabId;
  const tabSwitched = activeId !== prevActiveId;
  currentTabs = Array.isArray(tabs) ? tabs : [];
  activeTabId = activeId;
  const validIds = new Set(currentTabs.map((t) => t.id));
  for (const key of Array.from(tabFavicons.keys())) {
    if (!validIds.has(key)) {
      tabFavicons.delete(key);
    }
  }
  for (const key of Array.from(loadingTabIds)) {
    if (!validIds.has(key)) {
      loadingTabIds.delete(key);
    }
  }
  tabsEl.innerHTML = "";
  const pinnedCount = currentTabs.filter((tab) => tab && tab.pinned).length;
  const regularCount = currentTabs.length - pinnedCount;
  tabsEl.style.setProperty("--regular-tabs", String(regularCount));
  tabsEl.style.setProperty("--pinned-tabs", String(pinnedCount));
  tabsEl.style.setProperty("--tab-gaps", String(Math.max(0, currentTabs.length - 1)));

  for (const tab of currentTabs) {
    if (typeof tab.favicon === "string" && tab.favicon) {
      tabFavicons.set(tab.id, tab.favicon);
    }
    const isTiled = tiledTabIds.has(tab.id);
    const isPinned = Boolean(tab.pinned);
    const el = document.createElement("div");
    el.className =
      "tab" +
      (tab.id === activeId ? " active" : "") +
      (tab.is_transparent ? " transparent-tab" : "") +
      (isTiled ? " tiled-tab" : "") +
      (isPinned ? " pinned" : "") +
      (tab.hibernated && tab.id !== activeId ? " hibernated" : "");
    el.dataset.tabId = String(tab.id);
    el.title = displayTabTitle(tab) || tab.url || "";
    el.setAttribute("draggable", "false");
    el.addEventListener("pointerdown", (event) => startTabPointerDrag(event, tab.id, el));
    el.addEventListener("contextmenu", (event) => openTabContextMenu(event, tab.id));
    el.addEventListener("click", () => {
      if (suppressTabClickId === tab.id) {
        suppressTabClickId = null;
        return;
      }
      el.classList.remove("hibernated");
      sendIpc({ type: "SwitchTab", id: tab.id });
    });

    if (isPinned) {
      const initial = document.createElement("span");
      initial.className = "tab-initial";
      initial.textContent = tabDomainInitial(tab);
      el.appendChild(initial);
      tabsEl.appendChild(el);
    } else {
      const faviconEl = buildTabFaviconElement(tab);

      const title = document.createElement("span");
      title.className = "tab-title";
      title.textContent = displayTabTitle(tab);

      let audioBtn = null;
      if (tab.is_playing_audio || tab.is_muted) {
        audioBtn = document.createElement("button");
        audioBtn.type = "button";
        audioBtn.className = "tab-audio" + (tab.is_muted ? " muted" : "");
        audioBtn.title = tab.is_muted ? tr("ui.tab_unmute") : tr("ui.tab_mute");
        audioBtn.setAttribute("aria-label", audioBtn.title);
        audioBtn.innerHTML = tab.is_muted
          ? `<svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 6.2H5l3.2-2.7v9L5 9.8H2.5zM10.5 6l3.5 4M14 6l-3.5 4" /></svg>`
          : `<svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 6.2H5l3.2-2.7v9L5 9.8H2.5zM10.8 5.6a3.4 3.4 0 0 1 0 4.8M12.6 4a5.6 5.6 0 0 1 0 8" /></svg>`;
        audioBtn.addEventListener("click", (event) => {
          event.stopPropagation();
          sendIpc({ type: "ToggleTabMute", tab_id: tab.id });
        });
      }

      const close = document.createElement("button");
      close.className = "tab-close";
      close.type = "button";
      close.textContent = "×";
      close.addEventListener("click", (event) => {
        event.stopPropagation();
        sendIpc({ type: "CloseTab", id: tab.id });
      });

      el.appendChild(faviconEl);
      el.appendChild(title);
      if (audioBtn) {
        el.appendChild(audioBtn);
      }
      el.appendChild(close);
      tabsEl.appendChild(el);
    }

    if (tab.id === activeId) {
      syncOmniboxForUrl(tab.url, tabSwitched);
      updateSiteIndicator(tab.url);
      btnBack.disabled = !tab.can_go_back;
      btnForward.disabled = !tab.can_go_forward;
    }
  }

  if (paletteOpen) {
    renderPalette();
  }
}

function sourceLabel(source, url) {
  if (typeof url === "string" && url.startsWith("calc:")) {
    return tr("ui.src_calc");
  }
  switch (source) {
    case "history":
      return tr("ui.src_hist");
    case "bookmark":
      return tr("ui.src_mark");
    case "shortcut":
      return tr("ui.src_dial");
    case "tab":
      return tr("ui.src_tab");
    default:
      return tr("ui.src_web");
  }
}

function openPalette() {
  closeMoreMenu();
  closeProfileOverlay();
  closeSiteControl();
  closeNotesOverlay();
  closeTiling();
  closeFind();
  closeDownloads();
  if (currentPanelMode !== "closed" && currentPanelMode !== "prompt") {
    sendIpc({ type: "CloseAddonsPanel" });
  }
  paletteOpen = true;
  paletteIndex = 0;
  paletteStatus.classList.add("hidden");
  syncOverlayTopOffset();
  paletteOverlay.classList.remove("hidden");
  paletteInput.value = "";
  updatePaletteHintState("");
  paletteInput.focus();
  sendIpc({ type: "SearchQuery", query: "" });
  sendIpc({ type: "ListWorkspaceSnapshots" });
  renderPalette();
  syncChromeOverlayRects();
}

function closePalette(restoreFocus = true) {
  const wasOpen = paletteOpen;
  paletteOpen = false;
  paletteOverlay.classList.add("hidden");
  paletteInput.blur();
  if (wasOpen) {
    syncChromeOverlayRects();
    if (restoreFocus) {
      sendIpc({ type: "FocusActiveTab" });
    }
  }
}

function shortDomainFromUrl(rawUrl) {
  const value = String(rawUrl || "").trim();
  if (!value) {
    return "";
  }
  if (value.startsWith("app://")) {
    return value.split(/[?#]/)[0];
  }
  try {
    return new URL(value).hostname.replace(/^www\./, "");
  } catch {
    return value;
  }
}

function renderWorkspaceSnapshots() {
  if (!workspaceSnapshotsList) {
    return;
  }
  workspaceSnapshotsList.textContent = "";
  if (!workspaceSnapshots.length) {
    const empty = document.createElement("div");
    empty.className = "snapshot-empty";
    empty.textContent = tr("ui.snapshot_empty");
    workspaceSnapshotsList.appendChild(empty);
    return;
  }

  for (const snap of workspaceSnapshots) {
    const row = document.createElement("div");
    row.className = "snapshot-item";

    const restoreBtn = document.createElement("button");
    restoreBtn.type = "button";
    restoreBtn.className = "snapshot-restore-btn";
    restoreBtn.title = tr("ui.snapshot_restore_title");

    const nameEl = document.createElement("span");
    nameEl.className = "snapshot-name";
    nameEl.textContent = snap.name || snap.id;

    const countEl = document.createElement("span");
    countEl.className = "snapshot-count";
    const tabCount = Number(snap.tab_count || 1);
    countEl.textContent = tabCount === 1
      ? tr("ui.snapshot_panes_one")
      : tr("ui.snapshot_panes_many", { count: tabCount });

    restoreBtn.append(nameEl, countEl);
    restoreBtn.addEventListener("click", () => {
      sendIpc({ type: "RestoreWorkspaceSnapshot", id: snap.id });
      closeTiling();
    });

    const delBtn = document.createElement("button");
    delBtn.type = "button";
    delBtn.className = "snapshot-del-btn";
    delBtn.title = tr("ui.snapshot_delete_title");
    delBtn.setAttribute("aria-label", tr("ui.snapshot_delete_title"));
    delBtn.textContent = "×";
    delBtn.addEventListener("click", (event) => {
      event.stopPropagation();
      sendIpc({ type: "DeleteWorkspaceSnapshot", id: snap.id });
    });

    row.append(restoreBtn, delBtn);
    workspaceSnapshotsList.appendChild(row);
  }
}

function submitSaveSnapshot(rawName) {
  const clean = String(rawName || "").trim();
  pendingSnapshotSave = true;
  sendIpc({
    type: "SaveWorkspaceSnapshot",
    name: clean ? clean.slice(0, 60) : null
  });
  if (snapshotNameInput) {
    snapshotNameInput.value = "";
  }
}

function renderDownloads() {
  const activeItems = [];
  const seenIds = new Set();

  for (const [id, prog] of downloadProgressMap.entries()) {
    if (prog && prog.state === "InProgress") {
      activeItems.push({
        received: Number(prog.received_bytes || 0),
        total: Number(prog.total_bytes || 0)
      });
      seenIds.add(id);
    }
  }
  for (const item of downloadsState) {
    if (item && item.status === "in_progress" && !seenIds.has(item.id)) {
      activeItems.push({
        received: Number(item.received_bytes || 0),
        total: Number(item.total_bytes || 0)
      });
    }
  }

  if (activeItems.length > 0) {
    downloadsDot.classList.add("hidden");
    downloadsProgressTrack.classList.remove("hidden");
    let hasUnknown = false;
    let sumReceived = 0;
    let sumTotal = 0;
    for (const entry of activeItems) {
      if (!entry.total || entry.total <= 0) {
        hasUnknown = true;
      } else {
        sumReceived += Math.min(entry.received, entry.total);
        sumTotal += entry.total;
      }
    }
    if (hasUnknown || sumTotal <= 0) {
      downloadsProgressFill.classList.add("indeterminate");
      downloadsProgressFill.style.width = "";
    } else {
      const pct = Math.max(2, Math.min(100, Math.round((sumReceived / sumTotal) * 100)));
      downloadsProgressFill.classList.remove("indeterminate");
      downloadsProgressFill.style.width = pct + "%";
    }
    return;
  }

  downloadsProgressTrack.classList.add("hidden");
  downloadsProgressFill.classList.remove("indeterminate");
  downloadsProgressFill.style.width = "0%";
  downloadsDot.classList.toggle("hidden", !hasCompletedDownloadDot);
}

function openDownloads() {
  closeMoreMenu();
  closeProfileOverlay();
  closeSiteControl();
  closeNotesOverlay();
  closePalette(false);
  closeFind();
  closeTiling();
  hasCompletedDownloadDot = false;
  renderDownloads();
  const rect = btnDownloads.getBoundingClientRect();
  sendIpc({
    type: "ToggleDownloadsPanel",
    anchor_x: rect.left,
    anchor_right: rect.right,
    anchor_bottom: rect.bottom
  });
}

function closeDownloads() {
  downloadsOpen = false;
  btnDownloads.classList.remove("active");
  if (currentPanelMode === "downloads") {
    sendIpc({ type: "CloseAddonsPanel" });
  }
}

function applyShieldStats(event) {
  lastShieldEvent = event;
  const active = Boolean(event.global_enabled && event.site_enabled);
  btnShield.classList.toggle("active", active);
  const count = Number(event.blocked_count || 0);
  if (active && count > 0) {
    shieldBadge.textContent = count > 99 ? "99+" : String(count);
    shieldBadge.classList.remove("hidden");
  } else {
    shieldBadge.classList.add("hidden");
  }
  btnShield.title = active
    ? tr("ui.shield_active_count", { count })
    : tr("ui.shield_paused");
  btnShield.setAttribute("aria-label", btnShield.title);
  syncSiteControlShieldUi();
}

function pulseDownloadsIcon() {
  btnDownloads.classList.remove("pulse");
  void btnDownloads.offsetWidth;
  btnDownloads.classList.add("pulse");
}

function showPermissionBanner(event) {
  activePermission = event;
  const label = permissionLabel(event.kind);
  permIconEl.innerHTML = PERMISSION_ICONS[event.kind] || PERMISSION_ICONS.notifications;
  permTextEl.textContent = tr("ui.perm_request", {
    origin: event.origin || tr("ui.this_site"),
    perm: label
  });
  permRememberCheckbox.checked = true;
  syncOverlayTopOffset();
  permissionOverlay.classList.remove("hidden");
  syncChromeOverlayRects();
}

function respondPermission(allow) {
  if (!activePermission) {
    return;
  }
  sendIpc({
    type: "RespondPermission",
    request_id: activePermission.request_id,
    allow,
    remember: Boolean(permRememberCheckbox.checked)
  });
  activePermission = null;
  permissionOverlay.classList.add("hidden");
  syncChromeOverlayRects();
}

function openFind() {
  closeMoreMenu();
  closeProfileOverlay();
  closeSiteControl();
  closeNotesOverlay();
  closePalette(false);
  closeDownloads();
  closeTiling();
  findOpen = true;
  findBar.classList.remove("hidden");
  findInput.focus();
  findInput.select();
}

function closeFind() {
  if (!findOpen) {
    return;
  }
  findOpen = false;
  findBar.classList.add("hidden");
  findInput.blur();
  sendIpc({ type: "ClearFind" });
}

function updateZoomPill(factor, percent) {
  const num = Number(factor || 1);
  const pct = Number.isFinite(Number(percent)) && Number(percent) > 0
    ? Math.round(Number(percent))
    : Math.round(num * 100);
  if (pct === 100) {
    btnZoomPill.classList.add("hidden");
  } else {
    btnZoomPill.textContent = pct + "%";
    btnZoomPill.classList.remove("hidden");
  }
  if (zoomToast && zoomToastPct) {
    zoomToastPct.textContent = pct + "%";
    zoomToast.classList.remove("hidden", "fading");
    clearTimeout(zoomToastTimer);
    clearTimeout(zoomToastFadeTimer);
    zoomToastTimer = setTimeout(() => {
      zoomToast.classList.add("fading");
      zoomToastFadeTimer = setTimeout(() => {
        zoomToast.classList.add("hidden");
        zoomToast.classList.remove("fading");
      }, 240);
    }, 1800);
  }
}

function flashStatus(text) {
  paletteStatus.textContent = text;
  paletteStatus.classList.remove("hidden");
  setTimeout(() => paletteStatus.classList.add("hidden"), 1100);
}

const PALETTE_PREFIXES = [">", "@", "#", "?"];

function parsePaletteQuery(raw) {
  const value = String(raw || "");
  if (value.startsWith(">")) {
    return { prefix: ">", mode: "action", query: value.slice(1).trim().toLowerCase() };
  }
  if (value.startsWith("@")) {
    return { prefix: "@", mode: "tab", query: value.slice(1).trim().toLowerCase() };
  }
  if (value.startsWith("#")) {
    return { prefix: "#", mode: "snapshot", query: value.slice(1).trim().toLowerCase() };
  }
  if (value.startsWith("?")) {
    return { prefix: "?", mode: "fts", query: value.slice(1).trim().toLowerCase() };
  }
  return { prefix: "", mode: "all", query: value.trim().toLowerCase() };
}

function updatePaletteHintState(prefix) {
  for (const btn of paletteHintBtns) {
    btn.classList.toggle("active", Boolean(prefix) && btn.dataset.prefix === prefix);
  }
}

function fuzzyScore(text, query) {
  if (!query) {
    return 1;
  }
  const hay = String(text || "").toLowerCase();
  if (!hay) {
    return -1;
  }
  if (hay.startsWith(query)) {
    return 100 + Math.max(0, 20 - (hay.length - query.length) * 0.1);
  }
  const subIdx = hay.indexOf(query);
  if (subIdx >= 0) {
    return 75 - Math.min(subIdx, 40) * 0.5;
  }
  const tokens = query.split(/\s+/).filter(Boolean);
  if (tokens.length > 1 && tokens.every((tok) => hay.includes(tok))) {
    return 60;
  }
  let qIdx = 0;
  let streak = 0;
  let score = 0;
  for (let i = 0; i < hay.length && qIdx < query.length; i += 1) {
    if (hay[i] === query[qIdx]) {
      qIdx += 1;
      streak += 1;
      score += 2 + streak;
    } else {
      streak = 0;
    }
  }
  if (qIdx === query.length) {
    return Math.min(55, 15 + score * 0.5);
  }
  return -1;
}

function getQuickActions() {
  const canReader = isExternalHttpUrl(lastActiveUrl);
  const actions = [
    {
      id: "new_tab",
      label: tr("ui.act_new_tab"),
      sub: "Ctrl+T",
      keywords: "new tab open",
      run: () => sendIpc({ type: "NewTab" })
    },
    {
      id: "split_h",
      label: tr("ui.act_split_h"),
      sub: "BSP",
      keywords: "split horizontal pane side",
      run: () => sendIpc({ type: "SplitTab", direction: "horizontal" })
    },
    {
      id: "split_v",
      label: tr("ui.act_split_v"),
      sub: "BSP",
      keywords: "split vertical pane stack",
      run: () => sendIpc({ type: "SplitTab", direction: "vertical" })
    },
    {
      id: "rebalance",
      label: tr("ui.act_rebalance"),
      sub: "BSP",
      keywords: "rebalance grid 2x2 bsp balance",
      run: () => sendIpc({ type: "TileGrid2x2" })
    },
    {
      id: "element_zapper",
      label: tr("ui.act_element_zapper"),
      sub: "CSS",
      keywords: "element zapper hide block remove popup banner",
      run: () => sendIpc({ type: "StartElementZapper" })
    },
    {
      id: "clear_zapped",
      label: tr("ui.act_clear_zapped"),
      sub: "CSS",
      keywords: "clear reset restore zapped hidden elements",
      run: () => sendIpc({ type: "ClearZappedElements", host: "" })
    },
    {
      id: "single_view",
      label: tr("ui.act_single_view"),
      sub: "BSP",
      keywords: "single view exit split",
      run: () => sendIpc({ type: "ExitSplit" })
    },
    {
      id: "reader",
      label: tr("ui.act_reader"),
      sub: canReader ? shortDomainFromUrl(lastActiveUrl) : "",
      keywords: "reader mode article",
      run: () => {
        if (isExternalHttpUrl(lastActiveUrl)) {
          sendIpc({ type: "ToggleReaderMode" });
        }
      }
    },
    {
      id: "eco",
      label: tr("ui.act_eco"),
      sub: ecoMode ? tr("ui.eco_on") : "",
      keywords: "eco gaming mode hibernate ram battery",
      run: () => sendIpc({ type: "ToggleEcoMode" })
    },
    {
      id: "backdrop",
      label: tr("ui.act_backdrop"),
      sub: backdropLabel(currentBackdropMode),
      keywords: "backdrop solid acrylic transparent glass",
      run: () => {
        const idx = BACKDROP_CYCLE.indexOf(currentBackdropMode);
        const next = BACKDROP_CYCLE[(idx + 1) % BACKDROP_CYCLE.length];
        applyBackdropModeUi(next);
        sendIpc({ type: "SetBackdropMode", mode: next });
      }
    },
    {
      id: "resources",
      label: tr("ui.act_resources"),
      sub: "Shift+Esc",
      keywords: "resource monitor ram cpu process task",
      run: () => openResourceMonitor(),
      keepFocusOverride: true
    },
    {
      id: "screenshot",
      label: tr("ui.act_screenshot"),
      sub: "Ctrl+Shift+S",
      keywords: "screenshot capture png image snap",
      run: () => sendIpc({ type: "CaptureScreenshot" })
    },
    {
      id: "save_snapshot",
      label: tr("ui.act_save_snapshot"),
      sub: tr("ui.workspaces_title"),
      keywords: "save workspace snapshot layout bsp",
      run: () => submitSaveSnapshot(null)
    },
    {
      id: "settings",
      label: tr("ui.act_settings"),
      sub: "app://settings",
      keywords: "settings preferences options",
      run: () => sendIpc({ type: "OpenSettings" })
    }
  ];
  return actions;
}

function buildPaletteItems() {
  const { prefix, mode, query } = parsePaletteQuery(paletteInput.value);
  updatePaletteHintState(prefix);
  const items = [];

  if (mode === "all") {
    const calcItems = lastHostResults.filter((item) => item.url && item.url.startsWith("calc:"));
    for (const calc of calcItems) {
      items.push({
        kind: "calc",
        badge: tr("ui.src_calc"),
        label: calc.title,
        sub: "",
        value: calc.url.slice(5),
        score: 200
      });
    }
  }

  if (mode === "all" || mode === "tab") {
    for (const tab of currentTabs) {
      const titleText = displayTabTitle(tab);
      const domain = shortDomainFromUrl(tab.url);
      const score = Math.max(
        fuzzyScore(titleText, query),
        fuzzyScore(tab.url || "", query),
        fuzzyScore(domain, query)
      );
      if (!query || score >= 0) {
        items.push({
          kind: "tab",
          badge: tr("ui.src_tab"),
          label: titleText || tab.url,
          sub: domain,
          meta: tiledTabIds.has(tab.id) ? tr("ui.src_split") : "",
          tabId: tab.id,
          score: query ? score + 6 : 40
        });
      }
    }
  }

  if (mode === "all" || mode === "action") {
    for (const action of getQuickActions()) {
      const score = Math.max(
        fuzzyScore(action.label, query),
        fuzzyScore(action.keywords, query)
      );
      if (!query || score >= 0) {
        items.push({
          kind: "action",
          badge: tr("ui.src_action"),
          label: action.label,
          sub: action.sub,
          action,
          score: mode === "action" ? score + 10 : (query ? score + 2 : 25)
        });
      }
    }
  }

  if (mode === "all" || mode === "snapshot") {
    for (const snap of workspaceSnapshots) {
      const tabCount = Number(snap.tab_count || 1);
      const sub = tabCount === 1
        ? tr("ui.snapshot_panes_one")
        : tr("ui.snapshot_panes_many", { count: tabCount });
      const score = fuzzyScore(snap.name || snap.id, query);
      if (!query || score >= 0) {
        items.push({
          kind: "snapshot",
          badge: tr("ui.src_workspace"),
          label: snap.name || snap.id,
          sub,
          snapshotId: snap.id,
          score: mode === "snapshot" ? score + 10 : (query ? score + 3 : 30)
        });
      }
    }
  }

  if (mode === "all") {
    for (const res of lastHostResults) {
      if (res.url && res.url.startsWith("calc:")) {
        continue;
      }
      const titleText = res.title || res.url;
      const score = Math.max(
        fuzzyScore(titleText, query),
        fuzzyScore(res.url || "", query)
      );
      items.push({
        kind: "url",
        badge: sourceLabel(res.source, res.url),
        label: titleText,
        sub: shortDomainFromUrl(res.url),
        url: res.url,
        score: Math.max(score, 0)
      });
    }
  }

  if (query) {
    items.sort((a, b) => (b.score || 0) - (a.score || 0));
  }

  if ((mode === "fts" || (mode === "all" && query.length >= 2)) && lastFtsQuery === query && lastFtsResults.length) {
    if (mode === "all") {
      items.push({
        kind: "section",
        label: tr("ui.palette_fts_section")
      });
    }
    for (const hit of lastFtsResults) {
      items.push({
        kind: "fts",
        badge: tr("ui.src_content"),
        label: hit.title || hit.url,
        sub: hit.domain || shortDomainFromUrl(hit.url),
        snippet: hit.snippet || "",
        url: hit.url
      });
    }
  }
  return items;
}

function activatePaletteItem(item, openInNewTab = false) {
  const { mode, query } = parsePaletteQuery(paletteInput.value);
  if (!item) {
    if (mode === "all" && query) {
      const raw = paletteInput.value.trim();
      if (openInNewTab) {
        sendIpc({ type: "NewTab", url: raw });
      } else {
        sendIpc({ type: "Navigate", url: raw });
      }
      closePalette(false);
    }
    return;
  }

  if (item.kind === "calc") {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(item.value).catch(() => {});
    }
    flashStatus(tr("ui.copied", { val: item.value }));
    return;
  }

  if (item.kind === "section") {
    return;
  }
  if (item.kind === "tab") {
    closePalette(false);
    sendIpc({ type: "SwitchTab", id: item.tabId });
  } else if (item.kind === "action" && item.action) {
    const keepOverlay = Boolean(item.action.keepFocusOverride);
    closePalette(!keepOverlay);
    item.action.run();
  } else if (item.kind === "snapshot") {
    closePalette(false);
    sendIpc({ type: "RestoreWorkspaceSnapshot", id: item.snapshotId });
  } else if (item.kind === "url" || item.kind === "fts") {
    closePalette(false);
    if (openInNewTab) {
      sendIpc({ type: "NewTab", url: item.url });
    } else {
      sendIpc({ type: "Navigate", url: item.url });
    }
  }
}

function renderPalette() {
  const { mode } = parsePaletteQuery(paletteInput.value);
  paletteItems = buildPaletteItems();
  if (paletteIndex >= paletteItems.length) {
    paletteIndex = 0;
  }
  if (paletteItems.length && paletteItems[paletteIndex] && paletteItems[paletteIndex].kind === "section") {
    const nextValid = paletteItems.findIndex((item) => item.kind !== "section");
    paletteIndex = nextValid >= 0 ? nextValid : 0;
  }
  paletteResultsEl.textContent = "";

  if (!paletteItems.length) {
    const empty = document.createElement("div");
    empty.className = "palette-empty";
    empty.textContent = mode === "fts"
      ? tr("ui.palette_fts_empty")
      : (mode === "all" ? tr("ui.palette_empty") : tr("ui.palette_empty_prefix"));
    paletteResultsEl.appendChild(empty);
    if (paletteOpen) {
      syncChromeOverlayRects();
    }
    return;
  }

  paletteItems.forEach((item, index) => {
    if (item.kind === "section") {
      const label = document.createElement("div");
      label.className = "palette-section-label";
      label.textContent = item.label;
      paletteResultsEl.appendChild(label);
      return;
    }
    const row = document.createElement("button");
    row.type = "button";
    row.setAttribute("role", "option");
    row.setAttribute("aria-selected", index === paletteIndex ? "true" : "false");
    row.className = "palette-row " + item.kind + (index === paletteIndex ? " selected" : "");

    const badge = document.createElement("span");
    badge.className = "palette-row-badge";
    badge.textContent = item.badge;

    const main = document.createElement("div");
    main.className = "palette-row-main";

    const title = document.createElement("span");
    title.className = "palette-row-title";
    title.textContent = item.label;
    main.appendChild(title);

    if (item.sub) {
      const sub = document.createElement("span");
      sub.className = "palette-row-sub";
      sub.textContent = item.sub;
      main.appendChild(sub);
    }

    if (item.snippet) {
      const snip = document.createElement("span");
      snip.className = "palette-row-snippet";
      appendSnippetWithMarks(snip, item.snippet);
      main.appendChild(snip);
    }

    row.append(badge, main);

    if (item.meta) {
      const meta = document.createElement("span");
      meta.className = "palette-row-meta";
      meta.textContent = item.meta;
      row.appendChild(meta);
    }

    row.addEventListener("click", (event) => {
      activatePaletteItem(item, event.ctrlKey || event.metaKey);
    });
    paletteResultsEl.appendChild(row);

    if (index === paletteIndex) {
      row.scrollIntoView({ block: "nearest" });
    }
  });

  if (paletteOpen) {
    syncChromeOverlayRects();
  }
}

window.__rustyNavReceive = (event) => {
  if (!event || typeof event !== "object") {
    return;
  }
  if (event.type === "TabsUpdated") {
    renderTabs(event.tabs, event.active_id);
  } else if (event.type === "UrlChanged") {
    const isTabChange = typeof event.tab_id === "number" && event.tab_id !== activeTabId;
    if (isTabChange) {
      activeTabId = event.tab_id;
    }
    const nextDomain = normalizeSiteDomain(event.url);
    if (nextDomain !== currentNoteDomain) {
      flushPendingDomainNote();
      currentNoteDomain = nextDomain;
      if (notesOpen) {
        syncNotesUiForDomain(nextDomain);
        if (nextDomain) {
          sendIpc({ type: "GetDomainNote", domain: nextDomain });
        }
      }
    }
    syncOmniboxForUrl(event.url, isTabChange);
    updateSiteIndicator(event.url);
    if (siteControlOpen) {
      syncSiteControlUi();
      if (nextDomain) {
        sendIpc({ type: "GetSiteScriptlets", domain: nextDomain });
      }
    }
  } else if (event.type === "TabUrlUpdated") {
    if (event.tab_id === activeTabId) {
      const nextDomain = normalizeSiteDomain(event.url);
      if (nextDomain !== currentNoteDomain) {
        flushPendingDomainNote();
        currentNoteDomain = nextDomain;
        if (notesOpen) {
          syncNotesUiForDomain(nextDomain);
        }
        if (nextDomain) {
          sendIpc({ type: "GetDomainNote", domain: nextDomain });
          sendIpc({ type: "GetSiteScriptlets", domain: nextDomain });
        } else {
          currentNoteHasNote = false;
          if (notesDot) notesDot.classList.add("hidden");
          if (notesTextarea && !noteDirty) notesTextarea.value = "";
          if (notesSaveStatus && !noteDirty) notesSaveStatus.textContent = "";
          currentScriptlets = {
            domain: "",
            hide_shorts: false,
            force_dark: false,
            clean_mode: false,
            custom_css: ""
          };
        }
      }
      syncOmniboxForUrl(event.url, false);
      updateSiteIndicator(event.url);
      if (siteControlOpen && nextDomain) {
        syncSiteControlUi();
      }
      if (typeof event.can_go_back === "boolean") {
        btnBack.disabled = !event.can_go_back;
      }
      if (typeof event.can_go_forward === "boolean") {
        btnForward.disabled = !event.can_go_forward;
      }
    }
  } else if (event.type === "TabFaviconUpdated") {
    if (typeof event.tab_id === "number") {
      const nextFav = typeof event.favicon === "string" ? event.favicon : "";
      if (nextFav) {
        tabFavicons.set(event.tab_id, nextFav);
      } else {
        tabFavicons.delete(event.tab_id);
      }
      const tab = currentTabs.find((item) => item && item.id === event.tab_id);
      if (tab) {
        tab.favicon = nextFav;
      }
      updateTabFaviconInPlace(event.tab_id);
    }
  } else if (event.type === "CleanUrlCopied") {
    showChromeToast(tr("ui.clean_url_copied"));
  } else if (event.type === "PeekStateChanged") {
    peekOpen = Boolean(event.open);
    if (peekBackdrop && peekHeader) {
      if (peekOpen) {
        if (peekDomainEl) {
          peekDomainEl.textContent = event.domain || event.title || "";
        }
        if (peekUrlEl) {
          peekUrlEl.textContent = event.url || "";
          peekUrlEl.title = event.url || "";
        }
        if (event.backdrop) {
          peekBackdrop.style.left = `${event.backdrop.x}px`;
          peekBackdrop.style.top = `${event.backdrop.y}px`;
          peekBackdrop.style.right = "auto";
          peekBackdrop.style.bottom = "auto";
          peekBackdrop.style.width = `${event.backdrop.width}px`;
          peekBackdrop.style.height = `${event.backdrop.height}px`;
        }
        if (event.header) {
          peekHeader.style.left = `${event.header.x}px`;
          peekHeader.style.top = `${event.header.y}px`;
          peekHeader.style.width = `${event.header.width}px`;
          peekHeader.style.height = `${event.header.height}px`;
        }
        peekBackdrop.classList.remove("hidden");
        peekHeader.classList.remove("hidden");
      } else {
        peekBackdrop.classList.add("hidden");
        peekHeader.classList.add("hidden");
      }
      syncChromeOverlayRects();
    }
  } else if (event.type === "ScreenshotPreviewReady") {
    if (screenshotCard && screenshotImgEl) {
      screenshotImgEl.src = event.data_url || "";
      screenshotImgEl.alt = tr("ui.screenshot_preview_alt");
      if (screenshotDimsEl) {
        const w = Number(event.width || 0);
        const h = Number(event.height || 0);
        screenshotDimsEl.textContent = w > 0 && h > 0 ? `${w} × ${h}` : "";
      }
      screenshotCard.classList.remove("hidden");
      syncChromeOverlayRects();
    }
  } else if (event.type === "ScreenshotActionResult") {
    const action = event.action || "";
    if (event.ok) {
      if (action === "copy") {
        showChromeToast(tr("ui.shot_copied"));
      } else if (action === "save") {
        showChromeToast(tr("ui.shot_saved", { path: event.message || "" }));
      }
    } else if (action === "copy") {
      showChromeToast(tr("ui.shot_copy_err", { err: event.message || "" }));
    } else if (action === "save") {
      showChromeToast(tr("ui.shot_save_err", { err: event.message || "" }));
    } else if (action === "capture") {
      showChromeToast(tr("ui.shot_capture_err", { err: event.message || "" }));
    }
  } else if (event.type === "SearchResults") {
    if (paletteOpen) {
      lastHostResults = Array.isArray(event.results) ? event.results : [];
      renderPalette();
    }
  } else if (event.type === "HistoryFtsResults") {
    if (paletteOpen) {
      lastFtsQuery = String(event.query || "").trim().toLowerCase();
      lastFtsResults = Array.isArray(event.items) ? event.items : [];
      renderPalette();
    }
  } else if (event.type === "DomainNoteUpdated") {
    const evtDomain = String(event.domain || "");
    const activeDomain = normalizeSiteDomain(lastActiveUrl);
    if (!evtDomain || evtDomain === activeDomain) {
      currentNoteHasNote = Boolean(event.has_note);
      if (notesDot) {
        notesDot.classList.toggle("hidden", !currentNoteHasNote || !activeDomain);
      }
    }
  } else if (event.type === "NotesListUpdated") {
    currentNotesDir = String(event.dir || "");
    noteFiles = Array.isArray(event.items) ? event.items : [];
    renderNotesFileList(event.select_name || null);
    if (event.error && notesSaveStatus) {
      notesSaveStatus.textContent = tr("ui.notes_error");
      notesSaveStatus.title = String(event.error);
    } else if (notesSaveStatus && !noteDirty) {
      notesSaveStatus.title = "";
    }
  } else if (event.type === "NoteContentUpdated") {
    if (event.name === currentNoteFile && notesTextarea && !noteDirty) {
      notesTextarea.value = String(event.content || "");
      if (notesSaveStatus) {
        if (event.error) {
          notesSaveStatus.textContent = tr("ui.notes_error");
          notesSaveStatus.title = String(event.error);
        } else {
          notesSaveStatus.textContent = tr("ui.notes_saved");
          notesSaveStatus.title = "";
        }
      }
    }
  } else if (event.type === "NoteSaveStatus") {
    if (notesSaveStatus && (!event.name || event.name === currentNoteFile)) {
      if (event.ok) {
        notesSaveStatus.textContent = tr("ui.notes_saved");
        notesSaveStatus.title = "";
      } else {
        notesSaveStatus.textContent = tr("ui.notes_error");
        notesSaveStatus.title = String(event.error || "");
      }
    }
  } else if (event.type === "SiteScriptletsUpdated") {
    if (event.config && typeof event.config === "object") {
      const cfgDomain = String(event.config.domain || "").toLowerCase().replace(/^www\./, "").replace(/\.$/, "");
      const activeDomain = normalizeSiteDomain(lastActiveUrl);
      if (!cfgDomain || cfgDomain === activeDomain) {
        currentScriptlets = {
          domain: cfgDomain,
          hide_shorts: Boolean(event.config.hide_shorts),
          force_dark: Boolean(event.config.force_dark),
          clean_mode: Boolean(event.config.clean_mode),
          custom_css: String(event.config.custom_css || "")
        };
        syncSiteControlUi();
      }
    }
  } else if (event.type === "ToggleStickyNotes") {
    if (notesOpen) {
      closeNotesOverlay();
    } else {
      openNotesOverlay();
    }
  } else if (event.type === "ToggleSiteControl") {
    if (siteControlOpen) {
      closeSiteControl();
    } else {
      openSiteControl();
    }
  } else if (event.type === "WorkspaceSnapshotsUpdated") {
    workspaceSnapshots = Array.isArray(event.items) ? event.items : [];
    renderWorkspaceSnapshots();
    if (pendingSnapshotSave) {
      pendingSnapshotSave = false;
      showChromeToast(tr("ui.snapshot_saved"));
    }
    if (tilingOpen) {
      syncChromeOverlayRects();
    }
    if (paletteOpen) {
      renderPalette();
    }
  } else if (event.type === "WorkspaceSnapshotError") {
    pendingSnapshotSave = false;
    showChromeToast(event.error || tr("ui.snapshot_error"));
  } else if (event.type === "PanelMode") {
    currentPanelMode = event.mode || "closed";
    downloadsOpen = currentPanelMode === "downloads";
    if (downloadsOpen) {
      hasCompletedDownloadDot = false;
      renderDownloads();
    }
    btnAddons.classList.toggle("active", event.mode === "hub");
    if (menuAddons) {
      menuAddons.classList.toggle("active", event.mode === "hub");
    }
    btnShield.classList.toggle("open", event.mode === "shield");
    btnDownloads.classList.toggle("active", downloadsOpen);
  } else if (event.type === "DownloadsList") {
    downloadsState = Array.isArray(event.items) ? event.items : [];
    renderDownloads();
  } else if (event.type === "DownloadProgress") {
    if (typeof event.id === "number") {
      if (event.state === "InProgress") {
        downloadProgressMap.set(event.id, {
          received_bytes: Number(event.received_bytes || 0),
          total_bytes: Number(event.total_bytes || 0),
          state: "InProgress"
        });
      } else {
        downloadProgressMap.delete(event.id);
        if (event.state === "Completed" && !downloadsOpen) {
          hasCompletedDownloadDot = true;
        }
      }
      renderDownloads();
    }
  } else if (event.type === "DownloadUpdated") {
    const dl = event.download;
    if (dl && typeof dl.id === "number") {
      const idx = downloadsState.findIndex((item) => item.id === dl.id);
      if (idx >= 0) {
        downloadsState[idx] = dl;
      } else {
        downloadsState.unshift(dl);
        if (downloadsState.length > 20) {
          downloadsState.pop();
        }
        if (dl.status === "in_progress") {
          pulseDownloadsIcon();
        }
      }
      if (dl.status === "completed") {
        downloadProgressMap.delete(dl.id);
        if (!downloadsOpen) {
          hasCompletedDownloadDot = true;
        }
      } else if (dl.status === "failed") {
        downloadProgressMap.delete(dl.id);
      }
      renderDownloads();
    }
  } else if (event.type === "PromptPermission") {
    showPermissionBanner(event);
  } else if (event.type === "ZoomChanged") {
    updateZoomPill(event.factor, event.percent);
  } else if (event.type === "McpPanelAuthChanged") {
    mcpActiveAuthorized = Boolean(event.authorized);
    mcpAuthorizedCount = Number(event.count || 0);
    updateMcpPillUi();
    if (event.error) {
      flashStatus(String(event.error));
    } else {
      flashStatus(event.authorized ? tr("ui.mcp_toast_authorized") : tr("ui.mcp_toast_revoked"));
    }
  } else if (event.type === "ToggleLocalAiDrawer") {
    toggleAiDrawer();
  } else if (event.type === "LocalAiReply") {
    if (event.ok) {
      appendAiMessage("assistant", String(event.reply || ""));
    } else {
      appendAiMessage("error", String(event.error || tr("ui.ai_error")));
    }
  } else if (event.type === "SettingsUpdated") {
    applyBrowserSettings(event.settings);
  } else if (event.type === "TileLayoutUpdated") {
    updateTileLayout(event.root, event.active_id);
  } else if (event.type === "DropTargetHighlight") {
    chromeShell.classList.toggle("drop-target-active", Boolean(event.active));
  } else if (event.type === "DockPreview") {
    applyDockPreview(Boolean(event.active), Number(event.insert_index || 0));
  } else if (event.type === "WindowModeChanged") {
    const isIncog = Boolean(event.is_incognito);
    chromeShell.classList.toggle("incognito", isIncog);
    incognitoBadge.classList.toggle("hidden", !isIncog);
    btnPin.classList.toggle("active", Boolean(event.always_on_top));
  } else if (event.type === "DownloadSecurityWarning") {
    pendingDangerousDownloadId = event.id;
    lastDangerousDownloadName = event.name || "";
    dlWarningText.textContent = tr("ui.dl_danger_prompt", {
      name: lastDangerousDownloadName || tr("ui.dl_danger_fallback")
    });
    dlWarningOverlay.classList.remove("hidden");
  } else if (event.type === "BookmarksUpdated") {
    renderBookmarks(event.items, event.is_current_bookmarked);
  } else if (event.type === "InlineAutocomplete") {
    if (
      !lastInputWasDeletion &&
      document.activeElement === omniboxInput &&
      event.completion &&
      omniboxInput.value.toLowerCase() === String(event.prefix || "").toLowerCase() &&
      event.completion.length > omniboxInput.value.length &&
      event.completion.toLowerCase().startsWith(omniboxInput.value.toLowerCase())
    ) {
      const typedLen = omniboxInput.value.length;
      omniboxInput.value = event.completion;
      omniboxInput.setSelectionRange(typedLen, event.completion.length);
    }
  } else if (event.type === "OpenResourceMonitor") {
    if (resourceOpen) {
      closeResourceMonitor(false);
    } else {
      openResourceMonitor();
    }
  } else if (event.type === "CloseResourceMonitor") {
    closeResourceMonitor(false);
  } else if (event.type === "CloseMoreMenu") {
    closeMoreMenu();
    closeProfileOverlay();
    closeSiteControl();
    closeNotesOverlay();
    closeTiling();
  } else if (event.type === "ProfileStateUpdated") {
    renderProfileState(event);
  } else if (event.type === "GoogleSyncResult") {
    if (event.message) {
      showChromeToast(event.message);
    }
  } else if (event.type === "ReaderModeChanged") {
    if (event.tab_id === activeTabId) {
      readerModeActive = Boolean(event.active);
      updateReaderControls();
    }
  } else if (event.type === "ProcessTerminateError") {
    const msg = tr("ui.res_kill_error", {
      pid: event.pid,
      err: event.error || ""
    });
    if (resourceOpen) {
      showResourceError(msg);
    }
    showChromeToast(msg);
  } else if (event.type === "TabLoadingChanged") {
    if (typeof event.tab_id === "number") {
      const targetTab = currentTabs.find((item) => item && item.id === event.tab_id);
      if (event.is_loading) {
        loadingTabIds.add(event.tab_id);
        if (targetTab) {
          targetTab.is_loading = true;
        }
      } else {
        loadingTabIds.delete(event.tab_id);
        if (targetTab) {
          targetTab.is_loading = false;
        }
      }
      const node = tabsEl.querySelector('.tab[data-tab-id="' + event.tab_id + '"]');
      if (node) {
        node.classList.toggle("loading", Boolean(event.is_loading));
      }
      updateTabFaviconInPlace(event.tab_id);
    }
    if (event.tab_id === activeTabId) {
      setReloadButtonState(event.is_loading);
    }
  } else if (event.type === "ResourceStatsUpdated") {
    if (resourceOpen) {
      renderResourceMonitor(event);
    }
  } else if (event.type === "OpenFind") {
    openFind();
  } else if (event.type === "AdblockStatsUpdated") {
    applyShieldStats(event);
  } else if (event.type === "AdblockStateChanged") {
    btnShield.classList.toggle("active", Boolean(event.enabled));
  } else if (event.type === "SessionRestoreAvailable") {
    lastRestoreCount = Number(event.tab_count || 0);
    syncOverlayTopOffset();
    renderSessionRestoreText(lastRestoreCount);
    sessionRestoreOverlay.classList.remove("hidden");
    syncChromeOverlayRects();
  } else if (event.type === "UpdateStatus") {
    lastUpdateEvent = event;
    renderUpdateOverlay(event);
  } else if (event.type === "FocusOmnibox") {
    if (paletteOpen) {
      closePalette(false);
    }
    const activeTab = currentTabs.find((t) => t.id === activeTabId);
    const activeUrl = activeTab ? activeTab.url : lastActiveUrl;
    const raw = (omniboxInput.value || "").trim();
    if (isNewTabUrl(raw) || (isNewTabUrl(activeUrl) && !omniboxUserDirty)) {
      omniboxInput.value = "";
      omniboxUserDirty = false;
      updateBangPill("");
      omniboxInput.focus();
    } else {
      omniboxInput.focus();
      omniboxInput.select();
    }
  } else if (event.type === "OpenCommandPalette") {
    if (paletteOpen) {
      closePalette(true);
    } else {
      openPalette();
    }
  }
};

document.getElementById("btn-new-tab").addEventListener("click", () => {
  omniboxInput.value = "";
  omniboxUserDirty = false;
  updateBangPill("");
  sendIpc({ type: "NewTab" });
});
btnBack.addEventListener("click", () => sendIpc({ type: "Back" }));
btnForward.addEventListener("click", () => sendIpc({ type: "Forward" }));
btnReload.addEventListener("click", () => {
  if (activeTabLoading) {
    sendIpc({ type: "StopLoading" });
  } else {
    triggerReloadSpin();
    sendIpc({ type: "Reload" });
  }
});
document.getElementById("btn-min").addEventListener("click", () => sendIpc({ type: "WindowMinimize" }));
document.getElementById("btn-max").addEventListener("click", () => sendIpc({ type: "WindowMaximize" }));
document.getElementById("btn-close").addEventListener("click", () => sendIpc({ type: "WindowClose" }));
const btnPalette = document.getElementById("btn-palette");
if (btnPalette) {
  btnPalette.addEventListener("click", () => {
    closeMoreMenu();
    openPalette();
  });
}
document.getElementById("btn-palette-close").addEventListener("click", () => closePalette(true));
for (const btn of paletteHintBtns) {
  btn.addEventListener("click", () => {
    const pfx = btn.dataset.prefix || "";
    const current = paletteInput.value;
    if (current.startsWith(pfx)) {
      paletteInput.value = current.slice(1).trimStart();
    } else {
      const stripped = PALETTE_PREFIXES.some((p) => current.startsWith(p)) ? current.slice(1).trimStart() : current;
      paletteInput.value = pfx + (stripped ? " " + stripped : "");
    }
    paletteIndex = 0;
    paletteInput.focus();
    renderPalette();
  });
}
if (btnMore && moreMenu) {
  btnMore.addEventListener("click", (event) => {
    event.stopPropagation();
    const opening = moreMenu.classList.contains("hidden");
    if (opening) {
      closeTabContextMenu();
      closeProfileOverlay();
      closeSiteControl();
      closeNotesOverlay();
      closeTiling();
      closeFind();
      closePalette(false);
      if (currentPanelMode !== "closed" && currentPanelMode !== "prompt") {
        sendIpc({ type: "CloseAddonsPanel" });
      }
      syncOverlayTopOffset();
      moreMenu.classList.remove("hidden");
      btnMore.classList.add("active");
      syncChromeOverlayRects();
    } else {
      closeMoreMenu();
    }
  });
}
if (btnProfile && profileOverlay) {
  btnProfile.addEventListener("click", (event) => {
    event.stopPropagation();
    const opening = profileOverlay.classList.contains("hidden");
    if (opening) {
      closeTabContextMenu();
      closeMoreMenu();
      closeSiteControl();
      closeNotesOverlay();
      closeResourceMonitor(false);
      closeTiling();
      closeFind();
      closePalette(false);
      if (currentPanelMode !== "closed" && currentPanelMode !== "prompt") {
        sendIpc({ type: "CloseAddonsPanel" });
      }
      syncOverlayTopOffset();
      profileOverlay.classList.remove("hidden");
      btnProfile.classList.add("active");
      syncChromeOverlayRects();
      sendIpc({ type: "GetProfileState" });
    } else {
      closeProfileOverlay();
    }
  });
}
if (btnPopSync) {
  btnPopSync.addEventListener("click", () => {
    sendIpc({ type: "SyncNowGoogle" });
  });
}
if (btnPopSignin) {
  btnPopSignin.addEventListener("click", () => {
    closeProfileOverlay();
    sendIpc({ type: "SignInGoogle" });
  });
}
if (btnPopAddEmail) {
  btnPopAddEmail.addEventListener("click", () => {
    closeProfileOverlay();
    sendIpc({ type: "OpenSettingsSection", section: "profile" });
  });
}
if (btnPopPasswords) {
  btnPopPasswords.addEventListener("click", () => {
    closeProfileOverlay();
    sendIpc({ type: "OpenSettingsSection", section: "passwords" });
  });
}
if (btnPopSettings) {
  btnPopSettings.addEventListener("click", () => {
    closeProfileOverlay();
    sendIpc({ type: "OpenSettingsSection", section: "profile" });
  });
}
btnAddons.addEventListener("click", () => {
  closeMoreMenu();
  closeProfileOverlay();
  sendIpc({ type: "ToggleAddonsPanel" });
});
if (btnReader) {
  btnReader.addEventListener("click", () => {
    if (!isExternalHttpUrl(lastActiveUrl)) {
      return;
    }
    closeMoreMenu();
    sendIpc({ type: "ToggleReaderMode" });
  });
}
if (menuNewTab) {
  menuNewTab.addEventListener("click", () => {
    closeMoreMenu();
    omniboxInput.value = "";
    omniboxUserDirty = false;
    updateBangPill("");
    sendIpc({ type: "NewTab" });
  });
}
if (menuNewWindow) {
  menuNewWindow.addEventListener("click", () => {
    closeMoreMenu();
    sendIpc({ type: "NewWindow" });
  });
}
if (menuHistory) {
  menuHistory.addEventListener("click", () => {
    closeMoreMenu();
    sendIpc({ type: "OpenSettings" });
  });
}
if (menuDownloads) {
  menuDownloads.addEventListener("click", () => {
    closeMoreMenu();
    sendIpc({ type: "OpenDownloadsPage" });
  });
}
if (menuBookmarks) {
  menuBookmarks.addEventListener("click", () => {
    closeMoreMenu();
    sendIpc({ type: "ToggleBookmarksBar" });
  });
}
if (menuReader) {
  menuReader.addEventListener("click", () => {
    if (!isExternalHttpUrl(lastActiveUrl)) {
      return;
    }
    closeMoreMenu();
    sendIpc({ type: "ToggleReaderMode" });
  });
}
if (menuAddons) {
  menuAddons.addEventListener("click", () => {
    closeMoreMenu();
    sendIpc({ type: "ToggleAddonsPanel" });
  });
}
if (menuResources) {
  menuResources.addEventListener("click", () => {
    closeMoreMenu();
    sendIpc({ type: "OpenResourceMonitor" });
  });
}
if (menuFind) {
  menuFind.addEventListener("click", () => {
    closeMoreMenu();
    openFind();
  });
}
if (menuScreenshot) {
  menuScreenshot.addEventListener("click", () => {
    closeMoreMenu();
    sendIpc({ type: "CaptureScreenshot" });
  });
}
if (peekBackdrop) {
  peekBackdrop.addEventListener("click", () => sendIpc({ type: "ClosePeek" }));
}
if (btnPeekTab) {
  btnPeekTab.addEventListener("click", () => sendIpc({ type: "PromotePeekToTab" }));
}
if (btnPeekSplit) {
  btnPeekSplit.addEventListener("click", () => sendIpc({ type: "PromotePeekToSplit" }));
}
if (btnPeekCopy) {
  btnPeekCopy.addEventListener("click", () => sendIpc({ type: "CopyPeekCleanUrl" }));
}
if (btnPeekClose) {
  btnPeekClose.addEventListener("click", () => sendIpc({ type: "ClosePeek" }));
}
if (btnShotCopy) {
  btnShotCopy.addEventListener("click", () => sendIpc({ type: "CopyPendingScreenshot" }));
}
if (btnShotSave) {
  btnShotSave.addEventListener("click", () => sendIpc({ type: "SavePendingScreenshot" }));
}
if (btnShotClose) {
  btnShotClose.addEventListener("click", () => {
    if (screenshotCard) {
      screenshotCard.classList.add("hidden");
    }
    if (screenshotImgEl) {
      screenshotImgEl.removeAttribute("src");
    }
    sendIpc({ type: "DismissPendingScreenshot" });
    syncChromeOverlayRects();
  });
}
if (menuSettings) {
  menuSettings.addEventListener("click", () => {
    closeMoreMenu();
    sendIpc({ type: "OpenSettings" });
  });
}
if (menuCheckUpdates) {
  menuCheckUpdates.addEventListener("click", () => {
    closeMoreMenu();
    sendIpc({ type: "CheckForUpdates" });
    showChromeToast(tr("ui.menu_checking_updates"));
  });
}
btnShield.addEventListener("click", () => {
  closeProfileOverlay();
  sendIpc({ type: "ToggleShieldsPanel" });
});
if (btnEco) {
  btnEco.addEventListener("click", () => sendIpc({ type: "ToggleEcoMode" }));
}
if (btnEcoOverlay) {
  btnEcoOverlay.addEventListener("click", () => sendIpc({ type: "ToggleEcoMode" }));
}
window.addEventListener("beforeunload", stopResourcePolling);
btnZoomPill.addEventListener("click", () => sendIpc({ type: "ResetZoom" }));
if (btnZoomToastReset) {
  btnZoomToastReset.addEventListener("click", () => sendIpc({ type: "ResetZoom" }));
}
btnPin.addEventListener("click", () => {
  closeMoreMenu();
  sendIpc({ type: "ToggleAlwaysOnTop" });
});
btnMcpPill.addEventListener("click", (event) => {
  if (event.shiftKey) {
    sendIpc({ type: "SetMcpEnabled", enabled: false });
  } else {
    sendIpc({ type: "ToggleMcpPanelAuth" });
  }
});
if (btnAiClose) {
  btnAiClose.addEventListener("click", () => toggleAiDrawer(false, true));
}
if (btnAiOpenSettings) {
  btnAiOpenSettings.addEventListener("click", () => {
    sendIpc({ type: "OpenSettingsSection", section: "ai" });
  });
}
if (btnAiSend) {
  btnAiSend.addEventListener("click", submitAiPrompt);
}
if (aiDrawerInput) {
  aiDrawerInput.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      submitAiPrompt();
    } else if (event.key === "Escape") {
      event.preventDefault();
      toggleAiDrawer(false, true);
    }
  });
}
function formatVersionTag(raw) {
  const clean = raw ? String(raw).trim() : "";
  return clean ? (/^v/i.test(clean) ? clean : "v" + clean) : "";
}

function setUpdateProgress(mode, percent) {
  if (!updateProgressTrack || !updateProgressFill || !updateProgressPct) return;
  if (mode === "determinate") {
    const clamped = Math.max(0, Math.min(100, Math.round(Number(percent || 0))));
    updateProgressTrack.classList.remove("hidden");
    updateProgressFill.classList.remove("indeterminate");
    updateProgressFill.style.width = clamped + "%";
    updateProgressTrack.setAttribute("aria-valuenow", String(clamped));
    updateProgressPct.textContent = clamped + "%";
    updateProgressPct.classList.remove("hidden");
  } else if (mode === "indeterminate") {
    updateProgressTrack.classList.remove("hidden");
    updateProgressFill.classList.add("indeterminate");
    updateProgressFill.style.width = "";
    updateProgressTrack.removeAttribute("aria-valuenow");
    updateProgressPct.textContent = "";
    updateProgressPct.classList.add("hidden");
  } else {
    updateProgressTrack.classList.add("hidden");
    updateProgressFill.classList.remove("indeterminate");
    updateProgressFill.style.width = "0%";
    updateProgressPct.textContent = "";
    updateProgressPct.classList.add("hidden");
  }
}

function ensureUpdateNotesPanel() {
  if (updateNotesPanel) {
    return updateNotesPanel;
  }
  const existing = document.getElementById("update-notes-panel");
  if (existing) {
    updateNotesPanel = existing;
    return existing;
  }
  const panel = document.createElement("div");
  panel.id = "update-notes-panel";
  panel.className = "update-notes-panel hidden";
  panel.setAttribute("role", "region");
  panel.setAttribute("aria-label", tr("ui.update_pill"));
  const actions = updateOverlay ? updateOverlay.querySelector(".update-actions") : null;
  if (updateOverlay && actions) {
    updateOverlay.insertBefore(panel, actions);
  } else if (updateOverlay) {
    updateOverlay.appendChild(panel);
  } else {
    document.body.appendChild(panel);
  }
  updateNotesPanel = panel;
  return panel;
}

function hideUpdateNotesPanel() {
  if (updateNotesPanel) {
    updateNotesPanel.classList.add("hidden");
  }
}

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

function renderUpdateOverlay(event) {
  const state = event.state || "idle";
  const ready = state === "ready";
  const isError = state === "error" && Boolean(event.error);
  const verLabel = formatVersionTag(event.latest_version);

  btnUpdatePill.classList.toggle("hidden", !ready);
  updateBannerText.title = "";
  if (btnUpdateReleases) {
    btnUpdateReleases.classList.add("hidden");
  }

  if (state === "downloading") {
    updateOverlay.classList.remove("error");
    updateOverlay.classList.add("busy");
    btnUpdateNow.classList.remove("hidden");
    btnUpdateNow.disabled = true;
    btnUpdateNow.textContent = tr("ui.update_now");
    btnUpdateLater.classList.add("hidden");
    const hasPct = typeof event.percent === "number" && Number.isFinite(event.percent);
    setUpdateProgress(hasPct ? "determinate" : "indeterminate", hasPct ? event.percent : 0);
    updateBannerText.textContent = verLabel
      ? tr("ui.update_downloading", { ver: verLabel })
      : tr("ui.update_downloading_generic");
    updateOverlay.classList.remove("hidden");
    hideUpdateNotesPanel();
  } else if (state === "verifying") {
    updateOverlay.classList.remove("error");
    updateOverlay.classList.add("busy");
    btnUpdateNow.classList.remove("hidden");
    btnUpdateNow.disabled = true;
    btnUpdateNow.textContent = tr("ui.update_now");
    btnUpdateLater.classList.add("hidden");
    setUpdateProgress("indeterminate", 0);
    updateBannerText.textContent = tr("ui.update_verifying");
    updateOverlay.classList.remove("hidden");
    hideUpdateNotesPanel();
  } else if (state === "applying") {
    updateOverlay.classList.remove("error");
    updateOverlay.classList.add("busy");
    btnUpdateNow.classList.remove("hidden");
    btnUpdateNow.disabled = true;
    btnUpdateNow.textContent = tr("ui.restarting");
    btnUpdateLater.classList.add("hidden");
    setUpdateProgress("indeterminate", 0);
    updateBannerText.textContent = tr("ui.update_applying");
    updateOverlay.classList.remove("hidden");
    hideUpdateNotesPanel();
  } else if (ready) {
    updateOverlay.classList.remove("error", "busy");
    setUpdateProgress("hidden", 0);
    btnUpdateNow.classList.remove("hidden");
    btnUpdateNow.disabled = false;
    btnUpdateNow.textContent = tr("ui.update_now");
    btnUpdateLater.classList.remove("hidden");
    btnUpdateLater.textContent = tr("ui.update_later");
    const rawVer = event.latest_version ? String(event.latest_version).trim() : "";
    const verKey = rawVer || "latest";
    updateOverlay.dataset.version = verKey;
    btnUpdatePill.title = verLabel
      ? tr("ui.update_pill_title") + " (" + verLabel + ")"
      : tr("ui.update_pill_title");
    const rawNotes = typeof event.release_notes === "string" ? event.release_notes.trim() : "";
    if (dismissedUpdateVersion !== verKey) {
      updateBannerText.textContent = verLabel
        ? tr("ui.update_ready_ver", { ver: verLabel })
        : tr("ui.update_ready");
      updateOverlay.classList.remove("hidden");
      if (rawNotes) {
        const panel = ensureUpdateNotesPanel();
        panel.setAttribute("aria-label", verLabel ? tr("ui.update_pill") + " " + verLabel : tr("ui.update_pill"));
        panel.textContent = "";
        panel.appendChild(renderReleaseNotesSafe(rawNotes));
        panel.classList.remove("hidden");
      } else {
        hideUpdateNotesPanel();
      }
    } else {
      hideUpdateNotesPanel();
    }
  } else if (isError) {
    updateOverlay.classList.remove("busy");
    updateOverlay.classList.add("error");
    setUpdateProgress("hidden", 0);
    btnUpdateNow.classList.add("hidden");
    btnUpdateNow.disabled = false;
    if (btnUpdateReleases) {
      btnUpdateReleases.classList.remove("hidden");
    }
    btnUpdateLater.classList.remove("hidden");
    btnUpdateLater.textContent = tr("ui.close");
    const logPath = event.log_path ? String(event.log_path).trim() : "";
    const msg = logPath
      ? tr("ui.update_error_log", { err: event.error, log: logPath })
      : tr("ui.update_error", { err: event.error });
    updateBannerText.textContent = msg;
    updateBannerText.title = msg;
    updateOverlay.classList.remove("hidden");
    hideUpdateNotesPanel();
  } else {
    updateOverlay.classList.remove("error", "busy");
    setUpdateProgress("hidden", 0);
    updateOverlay.classList.add("hidden");
    hideUpdateNotesPanel();
  }
  syncChromeOverlayRects();
}

btnUpdatePill.addEventListener("click", () => sendIpc({ type: "ApplyUpdateAndRestart" }));
if (btnUpdateReleases) {
  btnUpdateReleases.addEventListener("click", () => {
    sendIpc({ type: "NewTab", url: RELEASES_FALLBACK_URL });
  });
}
document.getElementById("btn-dismiss-restore").addEventListener("click", () => {
  lastRestoreCount = 0;
  sessionRestoreOverlay.classList.add("hidden");
  syncChromeOverlayRects();
  sendIpc({ type: "DismissSessionRestore" });
});
document.getElementById("btn-restore-session").addEventListener("click", () => {
  lastRestoreCount = 0;
  sessionRestoreOverlay.classList.add("hidden");
  syncChromeOverlayRects();
  sendIpc({ type: "RestorePreviousSession" });
});
btnUpdateLater.addEventListener("click", () => {
  if (!updateOverlay.classList.contains("error") && updateOverlay.dataset.version) {
    dismissedUpdateVersion = updateOverlay.dataset.version;
  }
  updateOverlay.classList.add("hidden");
  hideUpdateNotesPanel();
  syncChromeOverlayRects();
});
btnUpdateNow.addEventListener("click", () => {
  btnUpdateNow.disabled = true;
  btnUpdateNow.textContent = tr("ui.restarting");
  hideUpdateNotesPanel();
  syncChromeOverlayRects();
  sendIpc({ type: "ApplyUpdateAndRestart" });
});
document.getElementById("btn-dl-warn-cancel").addEventListener("click", () => {
  pendingDangerousDownloadId = null;
  dlWarningOverlay.classList.add("hidden");
});
document.getElementById("btn-dl-warn-open").addEventListener("click", () => {
  if (pendingDangerousDownloadId !== null) {
    sendIpc({ type: "ConfirmOpenDownloadedFile", id: pendingDangerousDownloadId });
  }
  pendingDangerousDownloadId = null;
  dlWarningOverlay.classList.add("hidden");
});
if (btnSidebarToggle) {
  btnSidebarToggle.addEventListener("click", () => {
    sendIpc({ type: "ToggleVerticalTabsCollapsed" });
  });
}
document.getElementById("btn-tiling-close").addEventListener("click", closeTiling);
document.getElementById("btn-tile-vertical").addEventListener("click", () => {
  sendIpc({ type: "SplitTab", direction: "vertical" });
  closeTiling();
});
document.getElementById("btn-tile-horizontal").addEventListener("click", () => {
  sendIpc({ type: "SplitTab", direction: "horizontal" });
  closeTiling();
});
document.getElementById("btn-tile-grid").addEventListener("click", () => {
  sendIpc({ type: "TileGrid2x2" });
  closeTiling();
});
document.getElementById("btn-tile-single").addEventListener("click", () => {
  sendIpc({ type: "ExitSplit" });
  closeTiling();
});
if (btnSaveSnapshot) {
  btnSaveSnapshot.addEventListener("click", () => {
    submitSaveSnapshot(snapshotNameInput ? snapshotNameInput.value : "");
  });
}
if (snapshotNameInput) {
  snapshotNameInput.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      submitSaveSnapshot(snapshotNameInput.value);
    } else if (event.key === "Escape") {
      event.preventDefault();
      closeTiling();
    }
  });
}
document.getElementById("ctx-pin-tab").addEventListener("click", () => {
  if (contextTabId !== null) {
    sendIpc({ type: "TogglePinTab", tab_id: contextTabId });
  }
  closeTabContextMenu();
});
document.getElementById("btn-star").addEventListener("click", () => sendIpc({ type: "ToggleBookmarkCurrent" }));
document.getElementById("btn-resource-close").addEventListener("click", () => closeResourceMonitor(true));
window.addEventListener("resize", () => {
  syncOverlayTopOffset();
  if (tilingOpen) {
    positionTilingOverlay();
  }
  syncChromeOverlayRects();
});
document.getElementById("btn-hibernate-all").addEventListener("click", () => sendIpc({ type: "HibernateAllInactive" }));
document.getElementById("ctx-move-window").addEventListener("click", () => {
  if (contextTabId !== null) {
    sendIpc({ type: "MoveTabToNewWindow", tab_id: contextTabId });
  }
  closeTabContextMenu();
});
document.getElementById("ctx-split-right").addEventListener("click", () => {
  if (contextTabId !== null) {
    if (contextTabId !== activeTabId) {
      sendIpc({ type: "SwitchTab", id: contextTabId });
    }
    sendIpc({ type: "SplitTab", direction: "horizontal" });
  }
  closeTabContextMenu();
});
document.getElementById("ctx-close-tab").addEventListener("click", () => {
  if (contextTabId !== null) {
    sendIpc({ type: "CloseTab", id: contextTabId });
  }
  closeTabContextMenu();
});
btnDownloads.addEventListener("click", () => {
  if (downloadsOpen || currentPanelMode === "downloads") {
    closeDownloads();
  } else {
    openDownloads();
  }
});
document.getElementById("btn-perm-allow").addEventListener("click", () => respondPermission(true));
document.getElementById("btn-perm-deny").addEventListener("click", () => respondPermission(false));
document.getElementById("btn-find-prev").addEventListener("click", () => {
  if (findInput.value) {
    sendIpc({ type: "FindInPage", query: findInput.value, forward: false });
  }
});
document.getElementById("btn-find-next").addEventListener("click", () => {
  if (findInput.value) {
    sendIpc({ type: "FindInPage", query: findInput.value, forward: true });
  }
});
document.getElementById("btn-find-close").addEventListener("click", closeFind);

findInput.addEventListener("input", () => {
  if (findInput.value) {
    sendIpc({ type: "FindInPage", query: findInput.value, forward: true });
  } else {
    sendIpc({ type: "ClearFind" });
  }
});

findInput.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    event.preventDefault();
    closeFind();
  } else if (event.key === "Enter") {
    event.preventDefault();
    if (findInput.value) {
      sendIpc({ type: "FindInPage", query: findInput.value, forward: !event.shiftKey });
    }
  }
});

btnOpacity.addEventListener("click", () => {
  closeMoreMenu();
  const idx = BACKDROP_CYCLE.indexOf(currentBackdropMode);
  const next = BACKDROP_CYCLE[(idx + 1) % BACKDROP_CYCLE.length];
  applyBackdropModeUi(next);
  sendIpc({ type: "SetBackdropMode", mode: next });
});

const tabBar = document.getElementById("tab-bar");
let pendingDrag = null;

function clearPendingDrag() {
  if (!pendingDrag) {
    return;
  }
  window.removeEventListener("mousemove", pendingDrag.onMove);
  window.removeEventListener("mouseup", pendingDrag.onUp);
  pendingDrag = null;
}

tabBar.addEventListener("mousedown", (event) => {
  if (event.button !== 0 || event.target.closest(".tab, button, input")) {
    return;
  }
  if (event.detail === 2) {
    event.preventDefault();
    clearPendingDrag();
    sendIpc({ type: "WindowMaximize" });
    return;
  }
  if (event.detail !== 1) {
    return;
  }
  clearPendingDrag();
  const startX = event.screenX;
  const startY = event.screenY;
  const onMove = (moveEvent) => {
    const dx = Math.abs(moveEvent.screenX - startX);
    const dy = Math.abs(moveEvent.screenY - startY);
    if (dx >= 3 || dy >= 3) {
      clearPendingDrag();
      sendIpc({ type: "WindowDrag" });
    }
  };
  const onUp = () => clearPendingDrag();
  pendingDrag = { onMove, onUp };
  window.addEventListener("mousemove", onMove);
  window.addEventListener("mouseup", onUp);
});

omniboxInput.addEventListener("input", (event) => {
  const inputType = event.inputType || "";
  lastInputWasDeletion = inputType.startsWith("delete");
  omniboxUserDirty = true;
  updateBangPill(omniboxInput.value);
  const val = omniboxInput.value;
  if (!lastInputWasDeletion && val.length >= 2 && !val.includes(" ") && !val.startsWith("!")) {
    sendIpc({ type: "OmniboxAutocomplete", prefix: val });
  }
});
omniboxInput.addEventListener("keydown", (event) => {
  if (event.key !== "Tab" || event.shiftKey) {
    return;
  }
  const value = omniboxInput.value;
  const start = omniboxInput.selectionStart ?? value.length;
  const end = omniboxInput.selectionEnd ?? value.length;
  const hasInlineSelection = start > 0 && end > start && end === value.length;
  if (hasInlineSelection) {
    event.preventDefault();
    omniboxInput.setSelectionRange(value.length, value.length);
    updateBangPill(value);
    return;
  }
  if (value.trim().length > 0 && !value.includes(" ")) {
    event.preventDefault();
    omniboxInput.setSelectionRange(value.length, value.length);
    if (value.trim().length >= 2 && !value.trim().startsWith("!")) {
      sendIpc({ type: "OmniboxAutocomplete", prefix: value.trim() });
    }
  }
});
omniboxInput.addEventListener("focus", () => omniboxInput.select());

omniboxForm.addEventListener("submit", (event) => {
  event.preventDefault();
  omniboxUserDirty = false;
  sendIpc({ type: "Navigate", url: omniboxInput.value });
  omniboxInput.blur();
});

paletteInput.addEventListener("input", () => {
  paletteIndex = 0;
  const { mode, query } = parsePaletteQuery(paletteInput.value);
  if (mode === "all") {
    sendIpc({ type: "SearchQuery", query });
  }
  if (ftsDebounceTimer) {
    clearTimeout(ftsDebounceTimer);
    ftsDebounceTimer = null;
  }
  if ((mode === "fts" || mode === "all") && query.length >= 2) {
    ftsDebounceTimer = setTimeout(() => {
      sendIpc({ type: "SearchHistoryFts", query, limit: mode === "fts" ? 20 : 6 });
    }, 180);
  } else {
    lastFtsResults = [];
    lastFtsQuery = "";
  }
  renderPalette();
});

paletteInput.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    event.preventDefault();
    closePalette(true);
  } else if (event.key === "Tab") {
    event.preventDefault();
    const current = paletteInput.value;
    const { prefix } = parsePaletteQuery(current);
    const nextIdx = prefix ? (PALETTE_PREFIXES.indexOf(prefix) + 1) % (PALETTE_PREFIXES.length + 1) : 0;
    const nextPrefix = nextIdx < PALETTE_PREFIXES.length ? PALETTE_PREFIXES[nextIdx] : "";
    const rest = prefix ? current.slice(1).trimStart() : current.trimStart();
    paletteInput.value = nextPrefix ? (rest ? nextPrefix + " " + rest : nextPrefix) : rest;
    paletteIndex = 0;
    renderPalette();
  } else if (event.key === "ArrowDown") {
    if (paletteItems.some((item) => item.kind !== "section")) {
      event.preventDefault();
      let next = paletteIndex;
      for (let i = 0; i < paletteItems.length; i += 1) {
        next = (next + 1) % paletteItems.length;
        if (paletteItems[next].kind !== "section") break;
      }
      paletteIndex = next;
      renderPalette();
    }
  } else if (event.key === "ArrowUp") {
    if (paletteItems.some((item) => item.kind !== "section")) {
      event.preventDefault();
      let prev = paletteIndex;
      for (let i = 0; i < paletteItems.length; i += 1) {
        prev = (prev - 1 + paletteItems.length) % paletteItems.length;
        if (paletteItems[prev].kind !== "section") break;
      }
      paletteIndex = prev;
      renderPalette();
    }
  } else if (event.key === "Enter") {
    event.preventDefault();
    activatePaletteItem(paletteItems[paletteIndex], event.ctrlKey || event.metaKey);
  }
});

document.addEventListener("mousedown", (event) => {
  if (moreMenu && !moreMenu.classList.contains("hidden") && !moreMenu.contains(event.target) && (!btnMore || !btnMore.contains(event.target))) {
    closeMoreMenu();
  }
  if (profileOverlay && !profileOverlay.classList.contains("hidden") && !profileOverlay.contains(event.target) && (!btnProfile || !btnProfile.contains(event.target))) {
    closeProfileOverlay();
  }
  if (siteControlOpen && siteControlOverlay && !siteControlOverlay.contains(event.target) && (!btnSiteControl || !btnSiteControl.contains(event.target))) {
    closeSiteControl();
  }
  if (notesOpen && notesOverlay && !notesOverlay.contains(event.target) && (!btnNotes || !btnNotes.contains(event.target))) {
    closeNotesOverlay();
  }
  if (contextTabId !== null && !tabContextMenu.contains(event.target)) {
    closeTabContextMenu();
  }
  if (resourceOpen && !resourceOverlay.contains(event.target) && (!btnEco || !btnEco.contains(event.target))) {
    closeResourceMonitor(true);
  }
  if (tilingOpen && !tilingOverlay.contains(event.target)) {
    closeTiling();
  }
  if (findOpen && !findBar.contains(event.target)) {
    closeFind();
  }
  if (paletteOpen && !paletteOverlay.contains(event.target) && !event.target.closest("#btn-palette")) {
    closePalette(true);
  }
  if (
    currentPanelMode !== "closed" &&
    currentPanelMode !== "prompt" &&
    !btnAddons.contains(event.target) &&
    !btnShield.contains(event.target) &&
    !btnDownloads.contains(event.target) &&
    (!moreMenu || !moreMenu.contains(event.target))
  ) {
    sendIpc({ type: "CloseAddonsPanel" });
  }
});

document.addEventListener("keydown", (event) => {
  const mod = event.ctrlKey || event.metaKey;
  if (event.key === "F5") {
    event.preventDefault();
    triggerReloadSpin();
    if (mod || event.shiftKey) {
      sendIpc({ type: "HardReload" });
    } else {
      sendIpc({ type: "Reload" });
    }
    return;
  }
  if (event.key === "Escape") {
    if (peekOpen) {
      event.preventDefault();
      sendIpc({ type: "ClosePeek" });
      return;
    }
    if (activeTabLoading) {
      event.preventDefault();
      sendIpc({ type: "StopLoading" });
      return;
    }
    if (aiDrawerOpen) {
      event.preventDefault();
      toggleAiDrawer(false, true);
    } else if (moreMenu && !moreMenu.classList.contains("hidden")) {
      event.preventDefault();
      closeMoreMenu();
    } else if (profileOverlay && !profileOverlay.classList.contains("hidden")) {
      event.preventDefault();
      closeProfileOverlay();
    } else if (siteControlOpen) {
      event.preventDefault();
      closeSiteControl();
    } else if (notesOpen) {
      event.preventDefault();
      closeNotesOverlay();
    } else if (resourceOpen) {
      event.preventDefault();
      closeResourceMonitor(true);
    } else if (contextTabId !== null) {
      event.preventDefault();
      closeTabContextMenu();
    } else if (findOpen) {
      event.preventDefault();
      closeFind();
    } else if (tilingOpen) {
      event.preventDefault();
      closeTiling();
    } else if (currentPanelMode !== "closed" && currentPanelMode !== "prompt") {
      event.preventDefault();
      sendIpc({ type: "CloseAddonsPanel" });
    } else if (paletteOpen) {
      event.preventDefault();
      closePalette(true);
    }
    return;
  }
  if (event.altKey && !event.ctrlKey && !event.shiftKey && !event.metaKey && event.key.toLowerCase() === "n") {
    event.preventDefault();
    if (notesOpen) {
      closeNotesOverlay();
    } else {
      openNotesOverlay();
    }
    return;
  }
  if (event.altKey && !event.ctrlKey && !event.shiftKey && !event.metaKey && event.key.toLowerCase() === "s") {
    event.preventDefault();
    if (siteControlOpen) {
      closeSiteControl();
    } else {
      openSiteControl();
    }
    return;
  }
  if (event.altKey && !event.ctrlKey && !event.shiftKey && !event.metaKey && event.key.toLowerCase() === "a") {
    event.preventDefault();
    sendIpc({ type: "Shortcut", action: "toggle_mcp_panel" });
    return;
  }
  if (event.altKey && !event.ctrlKey && !event.shiftKey && !event.metaKey && event.key.toLowerCase() === "i") {
    event.preventDefault();
    sendIpc({ type: "Shortcut", action: "toggle_local_ai" });
    return;
  }
  if (!mod) {
    return;
  }
  const key = event.key.toLowerCase();
  if (key === "k") {
    event.preventDefault();
    if (paletteOpen) {
      closePalette(true);
    } else {
      openPalette();
    }
  } else if (key === "f") {
    event.preventDefault();
    openFind();
  } else if (event.key === "+" || event.key === "=") {
    event.preventDefault();
    sendIpc({ type: "SetZoom", delta: 0.1 });
  } else if (event.key === "-") {
    event.preventDefault();
    sendIpc({ type: "SetZoom", delta: -0.1 });
  } else if (key === "0") {
    event.preventDefault();
    sendIpc({ type: "ResetZoom" });
  } else if (key === "t" && event.shiftKey) {
    event.preventDefault();
    sendIpc({ type: "ReopenClosedTab" });
  } else if (key === "t") {
    event.preventDefault();
    omniboxInput.value = "";
    omniboxUserDirty = false;
    updateBangPill("");
    sendIpc({ type: "NewTab" });
  } else if (key === "w") {
    event.preventDefault();
    sendIpc({ type: "Shortcut", action: "close_active_tab" });
  } else if (key === "l") {
    event.preventDefault();
    if (paletteOpen) {
      closePalette(false);
    }
    omniboxInput.focus();
    omniboxInput.select();
  } else if (key === "r") {
    event.preventDefault();
    sendIpc({ type: "Reload" });
  } else if (key === "c" && event.shiftKey) {
    event.preventDefault();
    sendIpc({ type: "CopyCleanUrl" });
  }
});

if (btnSiteControl) {
  btnSiteControl.addEventListener("click", (event) => {
    event.stopPropagation();
    if (siteControlOpen) {
      closeSiteControl();
    } else {
      openSiteControl();
    }
  });
}
if (btnScClose) {
  btnScClose.addEventListener("click", () => closeSiteControl());
}
if (scAdblockEnabled) {
  scAdblockEnabled.addEventListener("change", () => {
    const domain = normalizeSiteDomain(lastActiveUrl);
    if (!domain) {
      return;
    }
    sendIpc({ type: "ToggleAdblockSite", domain });
  });
}
for (const toggle of [scHideShorts, scForceDark, scCleanMode]) {
  if (toggle) {
    toggle.addEventListener("change", () => {
      saveCurrentSiteScriptlets();
    });
  }
}
if (btnScApplyCss) {
  btnScApplyCss.addEventListener("click", () => {
    saveCurrentSiteScriptlets();
    showChromeToast(tr("ui.sc_saved"));
  });
}

if (btnNotes) {
  btnNotes.addEventListener("click", (event) => {
    event.stopPropagation();
    if (notesOpen) {
      closeNotesOverlay();
    } else {
      openNotesOverlay();
    }
  });
}
if (btnNotesClose) {
  btnNotesClose.addEventListener("click", () => closeNotesOverlay());
}
if (notesTextarea) {
  notesTextarea.addEventListener("input", () => {
    scheduleSaveDomainNote();
  });
}
if (btnNotesCopy) {
  btnNotesCopy.addEventListener("click", () => {
    const text = notesTextarea ? notesTextarea.value : "";
    if (!text) return;
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).catch(() => {});
    }
    showChromeToast(tr("ui.notes_copied"));
  });
}
if (btnNotesClear) {
  btnNotesClear.addEventListener("click", () => {
    if (!currentNoteFile) return;
    if (!btnNotesClear.classList.contains("confirming")) {
      btnNotesClear.classList.add("confirming");
      btnNotesClear.textContent = tr("ui.notes_delete_confirm");
      noteDeleteConfirmTimer = setTimeout(resetNoteDeleteConfirm, 3000);
      return;
    }
    const target = currentNoteFile;
    resetNoteDeleteConfirm();
    noteDirty = false;
    if (notesSaveTimer) {
      clearTimeout(notesSaveTimer);
      notesSaveTimer = null;
    }
    sendIpc({ type: "DeleteNoteFile", name: target });
  });
}
if (notesFileSelect) {
  notesFileSelect.addEventListener("change", () => {
    flushPendingDomainNote();
    resetNoteDeleteConfirm();
    const nextName = notesFileSelect.value;
    if (!nextName) return;
    currentNoteFile = nextName;
    noteDirty = false;
    sendIpc({ type: "ReadNoteFile", name: nextName });
  });
}
if (btnNotesNew) {
  btnNotesNew.addEventListener("click", () => {
    flushPendingDomainNote();
    resetNoteDeleteConfirm();
    sendIpc({ type: "CreateNoteFile" });
  });
}
if (btnNotesInsertUrl) {
  btnNotesInsertUrl.addEventListener("click", () => {
    if (!notesTextarea || !currentNoteFile) return;
    const rawUrl = String(lastActiveUrl || "").trim();
    if (!rawUrl || (!rawUrl.startsWith("http://") && !rawUrl.startsWith("https://"))) {
      return;
    }
    const activeTab = currentTabs.find((t) => t.id === activeTabId);
    const label = activeTab && activeTab.title ? activeTab.title.trim() : rawUrl;
    const snippet = label && label !== rawUrl ? `[${label}](${rawUrl})` : rawUrl;
    const start = notesTextarea.selectionStart || 0;
    const end = notesTextarea.selectionEnd || 0;
    const before = notesTextarea.value.slice(0, start);
    const after = notesTextarea.value.slice(end);
    const sep = before.length > 0 && !before.endsWith("\n") && !before.endsWith(" ") ? "\n" : "";
    notesTextarea.value = `${before}${sep}${snippet}${after}`;
    const caret = before.length + sep.length + snippet.length;
    notesTextarea.setSelectionRange(caret, caret);
    notesTextarea.focus();
    scheduleSaveDomainNote();
  });
}
if (btnNotesOpenFolder) {
  btnNotesOpenFolder.addEventListener("click", () => {
    sendIpc({ type: "OpenNotesDir" });
  });
}
if (btnNotesPickFolder) {
  btnNotesPickFolder.addEventListener("click", () => {
    sendIpc({ type: "PickNotesDir" });
  });
}

applyBackdropModeUi(currentBackdropMode);
syncOverlayTopOffset();
sendIpc({ type: "GetSettings" });
sendIpc({ type: "UiReady", surface: "chrome" });
