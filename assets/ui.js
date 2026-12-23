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
const btnSettings = document.getElementById("btn-settings");
const btnAddons = document.getElementById("btn-addons");
const btnShield = document.getElementById("btn-shield");
const shieldBadge = document.getElementById("shield-badge");
const btnZoomPill = document.getElementById("btn-zoom-pill");
const btnPin = document.getElementById("btn-pin");
const incognitoBadge = document.getElementById("incognito-badge");
const btnMcpPill = document.getElementById("btn-mcp-pill");
const btnUpdatePill = document.getElementById("btn-update-pill");
const sessionRestoreOverlay = document.getElementById("session-restore-overlay");
const sessionRestoreText = document.getElementById("session-restore-text");
const updateOverlay = document.getElementById("update-overlay");
const updateBannerText = document.getElementById("update-banner-text");
const btnUpdateLater = document.getElementById("btn-update-later");
const btnUpdateNow = document.getElementById("btn-update-now");
const dlWarningOverlay = document.getElementById("dl-warning-overlay");
const dlWarningText = document.getElementById("dl-warning-text");
const btnStar = document.getElementById("btn-star");
const bookmarksBar = document.getElementById("bookmarks-bar");
const resourceOverlay = document.getElementById("resource-overlay");
const resourceSummary = document.getElementById("resource-summary");
const resourceList = document.getElementById("resource-list");
const ctxPinTabBtn = document.getElementById("ctx-pin-tab");
const btnTiling = document.getElementById("btn-tiling");
const tilingOverlay = document.getElementById("tiling-overlay");
const tilingSplitsEl = document.getElementById("tiling-splits");
const dockOverlay = document.getElementById("dock-overlay");
const detachIndicator = document.getElementById("detach-indicator");
const tabContextMenu = document.getElementById("tab-context-menu");
const btnDownloads = document.getElementById("btn-downloads");
const downloadsDot = document.getElementById("downloads-dot");
const downloadsOverlay = document.getElementById("downloads-overlay");
const downloadsListEl = document.getElementById("downloads-list");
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

const BANG_LABELS = {
  "!g": "Google",
  "!yt": "YouTube",
  "!gh": "GitHub",
  "!w": "Wikipedia",
  "!tg": "Telegram",
  "!ddg": "DuckDuckGo"
};

const OPACITY_MODES = ["opacity-translucent", "opacity-glass", "opacity-solid"];
const OPACITY_LABELS = {
  "opacity-translucent": "Opacidad: Translúcida",
  "opacity-glass": "Opacidad: Cristal",
  "opacity-solid": "Opacidad: Sólida"
};

const PERMISSION_LABELS = {
  microphone: "Micrófono",
  camera: "Cámara",
  notifications: "Notificaciones",
  clipboard_read: "Portapapeles"
};

const PERMISSION_ICONS = {
  microphone: `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><rect x="6" y="2" width="4" height="7.5" rx="2" /><path d="M3.5 7.5a4.5 4.5 0 0 0 9 0M8 12v2M5.8 14h4.4" /></svg>`,
  camera: `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"><rect x="2" y="4" width="8.5" height="8" rx="1.5" /><path d="M10.5 6.7l3.5-2v6.6l-3.5-2z" /></svg>`,
  notifications: `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M8 2.2a3.8 3.8 0 0 0-3.8 3.8v2.6L3 11h10l-1.2-2.4V6A3.8 3.8 0 0 0 8 2.2zM6.5 12.6a1.6 1.6 0 0 0 3 0" /></svg>`,
  clipboard_read: `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="3.5" y="3.5" width="9" height="10.5" rx="1.4" /><path d="M6 2.2h4v2.3H6z" /></svg>`
};

let currentTabs = [];
let activeTabId = null;
let tiledTabIds = new Set();
let enableTabDetach = true;
let enableTiling = true;
let lastHostResults = [];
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
let lastInputWasDeletion = false;
let activeTabLoading = false;
let pendingDangerousDownloadId = null;
let updateBannerShownThisSession = false;

const RELOAD_ICON_SVG = `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M13 8a5 5 0 1 1-1.46-3.54L13 6" /><path d="M13 2.5V6H9.5" /></svg>`;
const STOP_ICON_SVG = `<svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"><path d="M4 4l8 8M12 4l-8 8" /></svg>`;

function setReloadButtonState(isLoading) {
  activeTabLoading = Boolean(isLoading);
  btnReload.innerHTML = activeTabLoading ? STOP_ICON_SVG : RELOAD_ICON_SVG;
  btnReload.title = activeTabLoading ? "Detener carga (Esc)" : "Recargar (F5 / Ctrl+R)";
}

function triggerReloadSpin() {
  btnReload.classList.remove("spinning");
  void btnReload.offsetWidth;
  btnReload.classList.add("spinning");
}
let currentPanelMode = "closed";
let downloadsState = [];
let activePermission = null;
let opacityIdx = Math.max(0, OPACITY_MODES.indexOf(localStorage.getItem("rustynav_opacity") || "opacity-translucent"));

function sendIpc(payload) {
  window.ipc.postMessage(JSON.stringify(payload));
}

function applyOpacityMode() {
  for (const mode of OPACITY_MODES) {
    chromeShell.classList.remove(mode);
  }
  const activeMode = OPACITY_MODES[opacityIdx];
  chromeShell.classList.add(activeMode);
  btnOpacity.title = OPACITY_LABELS[activeMode];
  try {
    localStorage.setItem("rustynav_opacity", activeMode);
  } catch (_) {}
}

function applyBrowserSettings(settings) {
  if (!settings) {
    return;
  }
  const root = document.documentElement;
  if (settings.accent_color) {
    root.style.setProperty("--accent", settings.accent_color);
  }
  if (settings.surface_color) {
    root.style.setProperty("--surface", settings.surface_color);
  }
  if (typeof settings.glass_opacity === "number") {
    root.style.setProperty("--glass-opacity", String(settings.glass_opacity));
  }
  if (typeof settings.glass_blur_px === "number") {
    root.style.setProperty("--glass-blur", settings.glass_blur_px + "px");
  }
  if (typeof settings.enable_tab_detach === "boolean") {
    enableTabDetach = settings.enable_tab_detach;
  }
  if (typeof settings.enable_tiling === "boolean") {
    enableTiling = settings.enable_tiling;
    btnTiling.classList.toggle("hidden", !enableTiling);
    if (!enableTiling && tilingOpen) {
      closeTiling();
    }
  }
  if (typeof settings.mcp_enabled === "boolean") {
    btnMcpPill.classList.toggle("hidden", !settings.mcp_enabled);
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
  document.body.classList.toggle("with-bookmarks", showBar);
  bookmarksBar.classList.toggle("hidden", !showBar);
  if (showBar) {
    sendIpc({ type: "GetBookmarks" });
  }
}

function renderBookmarks(items, isCurrentBookmarked) {
  btnStar.classList.toggle("bookmarked", Boolean(isCurrentBookmarked));
  bookmarksBar.innerHTML = "";
  const list = Array.isArray(items) ? items : [];
  if (!list.length) {
    const empty = document.createElement("span");
    empty.className = "palette-empty";
    empty.textContent = "Sin marcadores todavía. Pulsa ★ o importa desde Chrome en Ajustes.";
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

function renderResourceMonitor(event) {
  const list = Array.isArray(event.tabs) ? event.tabs : [];
  const activeCount = Number(event.active_count || 0);
  const hibernatedCount = Number(event.hibernated_count || 0);
  resourceSummary.textContent = "Recursos · " + activeCount + " activas · " + hibernatedCount + " hibernadas";
  resourceList.innerHTML = "";

  for (const item of list) {
    const chip = document.createElement("div");
    chip.className = "res-chip";

    const meta = document.createElement("div");
    meta.className = "dl-meta";

    const name = document.createElement("span");
    name.className = "dl-name";
    name.textContent = (item.pinned ? "📌 " : "") + (item.is_playing_audio ? "🔊 " : "") + (item.title || item.url);

    const status = document.createElement("span");
    status.className = "res-status " + item.status;
    status.textContent = item.status === "active" ? "Activa" : item.status === "hibernated" ? "Hibernada" : "Fondo";

    meta.appendChild(name);
    meta.appendChild(status);
    chip.appendChild(meta);

    if (item.status === "background" && !item.is_playing_audio) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "dl-action";
      btn.textContent = "Hibernar";
      btn.addEventListener("click", () => sendIpc({ type: "HibernateTab", tab_id: item.tab_id }));
      chip.appendChild(btn);
    }

    resourceList.appendChild(chip);
  }
}

function openResourceMonitor() {
  closeTiling();
  closeDownloads();
  closeFind();
  closePalette();
  resourceOpen = true;
  resourceOverlay.classList.remove("hidden");
  sendIpc({ type: "GetResourceStats" });
}

function closeResourceMonitor() {
  resourceOpen = false;
  resourceOverlay.classList.add("hidden");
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

function updateSiteIndicator(url) {
  const isSecure = typeof url === "string" && url.startsWith("https://");
  siteIndicator.classList.toggle("secure", isSecure);
  if (isSecure) {
    siteIndicator.title = "Conexión segura HTTPS";
  } else if (url === "app://newtab") {
    siteIndicator.title = "Nueva pestaña transparente";
  } else {
    siteIndicator.title = "Sitio web";
  }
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
    resetBtn.title = "Centrar división al 50%";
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
  const next = new Set();
  collectTiledIds(root, next);
  tiledTabIds = next.size > 1 ? next : new Set();
  btnTiling.classList.toggle("active", tilingOpen || tiledTabIds.size > 1);
  if (typeof activeId === "number") {
    activeTabId = activeId;
  }
  renderSplitControls(root);
  renderTabs(currentTabs, activeTabId);
}

function openTiling() {
  if (!enableTiling) {
    return;
  }
  closePalette();
  closeDownloads();
  closeFind();
  tilingOpen = true;
  tilingOverlay.classList.remove("hidden");
  btnTiling.classList.add("active");
}

function closeTiling() {
  tilingOpen = false;
  tilingOverlay.classList.add("hidden");
  btnTiling.classList.toggle("active", tiledTabIds.size > 1);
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
  closePalette();
  contextTabId = tabId;
  const targetTab = currentTabs.find((t) => t.id === tabId);
  ctxPinTabBtn.textContent = targetTab && targetTab.pinned ? "Desfijar pestaña" : "Fijar pestaña";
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
  if ((enableTabDetach || enableTiling) && absDy > 32 && currentTabs.length > 1) {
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
  if (target.node) {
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
      sendIpc({ type: "ReorderTab", tab_id: snapshot.tabId, new_index: Math.max(0, newIndex) });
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

function renderTabs(tabs, activeId) {
  currentTabs = Array.isArray(tabs) ? tabs : [];
  activeTabId = activeId;
  tabsEl.innerHTML = "";

  for (const tab of currentTabs) {
    const isTiled = tiledTabIds.has(tab.id);
    const isPinned = Boolean(tab.pinned);
    const el = document.createElement("div");
    el.className =
      "tab" +
      (tab.id === activeId ? " active" : "") +
      (tab.is_transparent ? " transparent-tab" : "") +
      (isTiled ? " tiled-tab" : "") +
      (isPinned ? " pinned" : "") +
      (tab.hibernated ? " hibernated" : "");
    el.dataset.tabId = String(tab.id);
    el.title = tab.title || tab.url || "";
    el.setAttribute("draggable", "false");
    el.addEventListener("pointerdown", (event) => startTabPointerDrag(event, tab.id, el));
    el.addEventListener("contextmenu", (event) => openTabContextMenu(event, tab.id));
    el.addEventListener("click", () => {
      if (suppressTabClickId === tab.id) {
        suppressTabClickId = null;
        return;
      }
      sendIpc({ type: "SwitchTab", id: tab.id });
    });

    if (isPinned) {
      const initial = document.createElement("span");
      initial.className = "tab-initial";
      initial.textContent = tabDomainInitial(tab);
      el.appendChild(initial);
      tabsEl.appendChild(el);
    } else {
      const dot = document.createElement("span");
      dot.className = "tab-dot";

      const title = document.createElement("span");
      title.className = "tab-title";
      title.textContent = tab.title || "Nueva pestaña";

      let audioBtn = null;
      if (tab.is_playing_audio || tab.is_muted) {
        audioBtn = document.createElement("button");
        audioBtn.type = "button";
        audioBtn.className = "tab-audio" + (tab.is_muted ? " muted" : "");
        audioBtn.title = tab.is_muted ? "Activar sonido" : "Silenciar pestaña";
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

      el.appendChild(dot);
      el.appendChild(title);
      if (audioBtn) {
        el.appendChild(audioBtn);
      }
      el.appendChild(close);
      tabsEl.appendChild(el);
    }

    if (tab.id === activeId) {
      if (document.activeElement !== omniboxInput) {
        omniboxInput.value = tab.url === "app://newtab" ? "" : tab.url;
        updateBangPill(omniboxInput.value);
      }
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
    return "Calc";
  }
  switch (source) {
    case "history":
      return "Hist";
    case "bookmark":
      return "Marc";
    case "shortcut":
      return "Dial";
    case "tab":
      return "Tab";
    default:
      return "Web";
  }
}

function openPalette() {
  paletteOpen = true;
  paletteIndex = 0;
  paletteStatus.classList.add("hidden");
  paletteOverlay.classList.remove("hidden");
  paletteInput.value = "";
  paletteInput.focus();
  sendIpc({ type: "SearchQuery", query: "" });
  renderPalette();
}

function closePalette() {
  paletteOpen = false;
  paletteOverlay.classList.add("hidden");
  paletteInput.blur();
}

function downloadStatusText(status) {
  switch (status) {
    case "in_progress":
      return "Descargando...";
    case "completed":
      return "Completado";
    default:
      return "Error";
  }
}

function renderDownloads() {
  const hasActive = downloadsState.some((item) => item.status === "in_progress");
  downloadsDot.classList.toggle("hidden", !hasActive);
  downloadsListEl.innerHTML = "";

  if (!downloadsState.length) {
    const empty = document.createElement("span");
    empty.className = "palette-empty";
    empty.textContent = "No hay descargas recientes.";
    downloadsListEl.appendChild(empty);
    return;
  }

  for (const item of downloadsState) {
    const chip = document.createElement("div");
    chip.className = "dl-chip";

    const meta = document.createElement("div");
    meta.className = "dl-meta";

    const name = document.createElement("span");
    name.className = "dl-name";
    name.textContent = item.name || "archivo";

    const status = document.createElement("span");
    status.className = "dl-status " + item.status;
    status.textContent = downloadStatusText(item.status);

    meta.appendChild(name);
    meta.appendChild(status);
    chip.appendChild(meta);

    if (item.status === "completed") {
      const openBtn = document.createElement("button");
      openBtn.type = "button";
      openBtn.className = "dl-action";
      openBtn.textContent = "Abrir";
      openBtn.addEventListener("click", () => sendIpc({ type: "OpenDownloadedFile", id: item.id }));

      const folderBtn = document.createElement("button");
      folderBtn.type = "button";
      folderBtn.className = "dl-action";
      folderBtn.textContent = "Carpeta";
      folderBtn.addEventListener("click", () => sendIpc({ type: "ShowDownloadInFolder", id: item.id }));

      chip.appendChild(openBtn);
      chip.appendChild(folderBtn);
    }

    downloadsListEl.appendChild(chip);
  }
}

function openDownloads() {
  closePalette();
  closeFind();
  closeTiling();
  downloadsOpen = true;
  downloadsOverlay.classList.remove("hidden");
  btnDownloads.classList.add("active");
  renderDownloads();
}

function closeDownloads() {
  downloadsOpen = false;
  downloadsOverlay.classList.add("hidden");
  btnDownloads.classList.remove("active");
}

function pulseDownloadsIcon() {
  btnDownloads.classList.remove("pulse");
  void btnDownloads.offsetWidth;
  btnDownloads.classList.add("pulse");
}

function showPermissionBanner(event) {
  activePermission = event;
  const label = PERMISSION_LABELS[event.kind] || event.kind;
  permIconEl.innerHTML = PERMISSION_ICONS[event.kind] || PERMISSION_ICONS.notifications;
  permTextEl.textContent = (event.origin || "Este sitio") + " solicita permiso de " + label;
  permRememberCheckbox.checked = true;
  permissionOverlay.classList.remove("hidden");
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
}

function openFind() {
  closePalette();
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

function updateZoomPill(factor) {
  const num = Number(factor || 1);
  const pct = Math.round(num * 100);
  if (pct === 100) {
    btnZoomPill.classList.add("hidden");
  } else {
    btnZoomPill.textContent = pct + "%";
    btnZoomPill.classList.remove("hidden");
  }
}

function flashStatus(text) {
  paletteStatus.textContent = text;
  paletteStatus.classList.remove("hidden");
  setTimeout(() => paletteStatus.classList.add("hidden"), 1100);
}

function buildPaletteItems() {
  const query = paletteInput.value.trim().toLowerCase();
  const items = [];

  const calcItems = lastHostResults.filter((item) => item.url && item.url.startsWith("calc:"));
  for (const calc of calcItems) {
    items.push({
      kind: "calc",
      badge: "Calc",
      label: calc.title,
      value: calc.url.slice(5)
    });
  }

  for (const tab of currentTabs) {
    const titleMatch = (tab.title || "").toLowerCase().includes(query);
    const urlMatch = (tab.url || "").toLowerCase().includes(query);
    if (!query || titleMatch || urlMatch) {
      items.push({
        kind: "tab",
        badge: "Tab",
        label: tab.title || tab.url,
        tabId: tab.id
      });
    }
  }

  for (const res of lastHostResults) {
    if (res.url && res.url.startsWith("calc:")) {
      continue;
    }
    items.push({
      kind: "url",
      badge: sourceLabel(res.source, res.url),
      label: res.title || res.url,
      url: res.url
    });
  }

  return items;
}

function activatePaletteItem(item) {
  if (!item) {
    const raw = paletteInput.value.trim();
    if (raw) {
      sendIpc({ type: "Navigate", url: raw });
      closePalette();
    }
    return;
  }

  if (item.kind === "calc") {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(item.value).catch(() => {});
    }
    flashStatus("Copiado: " + item.value);
    return;
  }

  if (item.kind === "tab") {
    sendIpc({ type: "SwitchTab", id: item.tabId });
  } else if (item.kind === "url") {
    sendIpc({ type: "Navigate", url: item.url });
  }
  closePalette();
}

function renderPalette() {
  paletteItems = buildPaletteItems();
  if (paletteIndex >= paletteItems.length) {
    paletteIndex = 0;
  }
  paletteResultsEl.innerHTML = "";

  if (!paletteItems.length) {
    const empty = document.createElement("span");
    empty.className = "palette-empty";
    empty.textContent = "Sin coincidencias. Pulsa Enter para buscar en Google.";
    paletteResultsEl.appendChild(empty);
    return;
  }

  paletteItems.forEach((item, index) => {
    const chip = document.createElement("button");
    chip.type = "button";
    chip.className = "palette-chip" + (item.kind === "calc" ? " calc" : "") + (index === paletteIndex ? " selected" : "");

    const badge = document.createElement("span");
    badge.className = "palette-chip-badge";
    badge.textContent = item.badge;

    const label = document.createElement("span");
    label.className = "palette-chip-label";
    label.textContent = item.label;

    chip.appendChild(badge);
    chip.appendChild(label);
    chip.addEventListener("click", () => activatePaletteItem(item));
    paletteResultsEl.appendChild(chip);

    if (index === paletteIndex) {
      chip.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  });
}

window.__rustyNavReceive = (event) => {
  if (event.type === "TabsUpdated") {
    renderTabs(event.tabs, event.active_id);
  } else if (event.type === "UrlChanged") {
    if (document.activeElement !== omniboxInput) {
      omniboxInput.value = event.url === "app://newtab" ? "" : event.url;
      updateBangPill(omniboxInput.value);
    }
    updateSiteIndicator(event.url);
  } else if (event.type === "SearchResults") {
    if (paletteOpen) {
      lastHostResults = Array.isArray(event.results) ? event.results : [];
      renderPalette();
    }
  } else if (event.type === "PanelMode") {
    currentPanelMode = event.mode || "closed";
    btnAddons.classList.toggle("active", event.mode === "hub");
    btnShield.classList.toggle("open", event.mode === "shield");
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
      renderDownloads();
    }
  } else if (event.type === "PromptPermission") {
    showPermissionBanner(event);
  } else if (event.type === "ZoomChanged") {
    updateZoomPill(event.factor);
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
    dlWarningText.textContent = "¿Ejecutar archivo peligroso (" + (event.name || "ejecutable") + ")?";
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
    openResourceMonitor();
  } else if (event.type === "TabLoadingChanged") {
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
      ? "Escudo activo · " + count + " bloqueados"
      : "Escudo pausado";
  } else if (event.type === "AdblockStateChanged") {
    btnShield.classList.toggle("active", Boolean(event.enabled));
  } else if (event.type === "SessionRestoreAvailable") {
    const count = Number(event.tab_count || 0);
    sessionRestoreText.textContent = count === 1
      ? "NavIto no se cerró correctamente — ¿Restaurar la pestaña anterior?"
      : "NavIto no se cerró correctamente — ¿Restaurar las " + count + " pestañas anteriores?";
    sessionRestoreOverlay.classList.remove("hidden");
  } else if (event.type === "UpdateStatus") {
    const ready = event.state === "ready";
    const isError = event.state === "error" && Boolean(event.error);
    btnUpdatePill.classList.toggle("hidden", !ready);
    if (ready) {
      updateOverlay.classList.remove("error");
      btnUpdateNow.classList.remove("hidden");
      btnUpdateNow.disabled = false;
      btnUpdateNow.textContent = "Reiniciar y actualizar";
      btnUpdateLater.textContent = "Más tarde";
      const rawVer = event.latest_version ? String(event.latest_version).trim() : "";
      const verLabel = rawVer ? (/^v/i.test(rawVer) ? rawVer : "v" + rawVer) : "";
      btnUpdatePill.title = verLabel
        ? "Reiniciar para actualizar a " + verLabel
        : "Reiniciar para actualizar";
      if (!updateBannerShownThisSession) {
        updateBannerShownThisSession = true;
        updateBannerText.textContent = verLabel
          ? "Nueva actualización disponible (" + verLabel + ") — Se recomienda actualizar para mantener las mejoras de seguridad y rendimiento."
          : "Nueva actualización disponible — Se recomienda actualizar para mantener las mejoras de seguridad y rendimiento.";
        updateOverlay.classList.remove("hidden");
      }
    } else if (isError) {
      updateOverlay.classList.add("error");
      btnUpdateNow.classList.add("hidden");
      btnUpdateLater.textContent = "Cerrar";
      updateBannerText.textContent = "Error al actualizar: " + event.error;
      updateOverlay.classList.remove("hidden");
    } else {
      updateOverlay.classList.remove("error");
      updateOverlay.classList.add("hidden");
    }
  } else if (event.type === "FocusOmnibox") {
    if (paletteOpen) {
      closePalette();
    }
    const raw = (omniboxInput.value || "").trim().toLowerCase();
    omniboxInput.focus();
    if (!raw || raw === "app://newtab" || raw === "http://app.localhost/newtab") {
      omniboxInput.value = "";
    } else {
      omniboxInput.select();
    }
  } else if (event.type === "OpenCommandPalette") {
    openPalette();
  }
};

document.getElementById("btn-new-tab").addEventListener("click", () => sendIpc({ type: "NewTab" }));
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
document.getElementById("btn-palette").addEventListener("click", openPalette);
document.getElementById("btn-palette-close").addEventListener("click", closePalette);
btnAddons.addEventListener("click", () => sendIpc({ type: "ToggleAddonsPanel" }));
btnSettings.addEventListener("click", () => sendIpc({ type: "OpenSettings" }));
btnShield.addEventListener("click", () => sendIpc({ type: "ToggleShieldsPanel" }));
btnZoomPill.addEventListener("click", () => sendIpc({ type: "ResetZoom" }));
btnPin.addEventListener("click", () => sendIpc({ type: "ToggleAlwaysOnTop" }));
btnMcpPill.addEventListener("click", () => sendIpc({ type: "SetMcpEnabled", enabled: false }));
btnUpdatePill.addEventListener("click", () => sendIpc({ type: "ApplyUpdateAndRestart" }));
document.getElementById("btn-dismiss-restore").addEventListener("click", () => {
  sessionRestoreOverlay.classList.add("hidden");
  sendIpc({ type: "DismissSessionRestore" });
});
document.getElementById("btn-restore-session").addEventListener("click", () => {
  sessionRestoreOverlay.classList.add("hidden");
  sendIpc({ type: "RestorePreviousSession" });
});
btnUpdateLater.addEventListener("click", () => {
  updateOverlay.classList.add("hidden");
});
btnUpdateNow.addEventListener("click", () => {
  btnUpdateNow.disabled = true;
  btnUpdateNow.textContent = "Reiniciando...";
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
btnTiling.addEventListener("click", () => {
  if (tilingOpen) {
    closeTiling();
  } else {
    openTiling();
  }
});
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
document.getElementById("ctx-pin-tab").addEventListener("click", () => {
  if (contextTabId !== null) {
    sendIpc({ type: "TogglePinTab", tab_id: contextTabId });
  }
  closeTabContextMenu();
});
document.getElementById("btn-star").addEventListener("click", () => sendIpc({ type: "ToggleBookmarkCurrent" }));
document.getElementById("btn-resource-close").addEventListener("click", closeResourceMonitor);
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
  if (downloadsOpen) {
    closeDownloads();
  } else {
    openDownloads();
  }
});
document.getElementById("btn-downloads-close").addEventListener("click", closeDownloads);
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
  opacityIdx = (opacityIdx + 1) % OPACITY_MODES.length;
  applyOpacityMode();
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
  sendIpc({ type: "Navigate", url: omniboxInput.value });
  omniboxInput.blur();
});

paletteInput.addEventListener("input", () => {
  paletteIndex = 0;
  sendIpc({ type: "SearchQuery", query: paletteInput.value });
  renderPalette();
});

paletteInput.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    event.preventDefault();
    closePalette();
  } else if (event.key === "ArrowRight" || event.key === "ArrowDown") {
    if (paletteItems.length) {
      event.preventDefault();
      paletteIndex = (paletteIndex + 1) % paletteItems.length;
      renderPalette();
    }
  } else if (event.key === "ArrowLeft" || event.key === "ArrowUp") {
    if (paletteItems.length) {
      event.preventDefault();
      paletteIndex = (paletteIndex - 1 + paletteItems.length) % paletteItems.length;
      renderPalette();
    }
  } else if (event.key === "Enter") {
    event.preventDefault();
    activatePaletteItem(paletteItems[paletteIndex]);
  }
});

document.addEventListener("mousedown", (event) => {
  if (contextTabId !== null && !tabContextMenu.contains(event.target)) {
    closeTabContextMenu();
  }
  if (tilingOpen && !tilingOverlay.contains(event.target) && !btnTiling.contains(event.target)) {
    closeTiling();
  }
  if (downloadsOpen && !downloadsOverlay.contains(event.target) && !btnDownloads.contains(event.target)) {
    closeDownloads();
  }
  if (findOpen && !findBar.contains(event.target)) {
    closeFind();
  }
  if (paletteOpen && !paletteOverlay.contains(event.target) && !event.target.closest("#btn-palette")) {
    closePalette();
  }
  if (
    currentPanelMode !== "closed" &&
    currentPanelMode !== "prompt" &&
    !btnAddons.contains(event.target) &&
    !btnShield.contains(event.target)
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
    if (activeTabLoading) {
      event.preventDefault();
      sendIpc({ type: "StopLoading" });
      return;
    }
    if (resourceOpen) {
      event.preventDefault();
      closeResourceMonitor();
    } else if (contextTabId !== null) {
      event.preventDefault();
      closeTabContextMenu();
    } else if (findOpen) {
      event.preventDefault();
      closeFind();
    } else if (tilingOpen) {
      event.preventDefault();
      closeTiling();
    } else if (downloadsOpen) {
      event.preventDefault();
      closeDownloads();
    } else if (paletteOpen) {
      event.preventDefault();
      closePalette();
    }
    return;
  }
  if (!mod) {
    return;
  }
  const key = event.key.toLowerCase();
  if (key === "k") {
    event.preventDefault();
    if (paletteOpen) {
      closePalette();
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
  } else if (key === "t") {
    event.preventDefault();
    sendIpc({ type: "NewTab" });
  } else if (key === "w") {
    event.preventDefault();
    sendIpc({ type: "Shortcut", action: "close_active_tab" });
  } else if (key === "l") {
    event.preventDefault();
    if (paletteOpen) {
      closePalette();
    }
    omniboxInput.focus();
    omniboxInput.select();
  } else if (key === "r") {
    event.preventDefault();
    sendIpc({ type: "Reload" });
  }
});

applyOpacityMode();
sendIpc({ type: "GetSettings" });
