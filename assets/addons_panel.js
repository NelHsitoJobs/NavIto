const hubView = document.getElementById("hub-view");
const promptView = document.getElementById("prompt-view");
const shieldView = document.getElementById("shield-view");
const downloadsView = document.getElementById("downloads-view");
const dlPopListEl = document.getElementById("dl-pop-list");
const shieldHeadIcon = document.getElementById("shield-head-icon");
const shieldDomainEl = document.getElementById("shield-domain");
const shieldCountEl = document.getElementById("shield-count");
const shieldSiteToggle = document.getElementById("shield-site-toggle");
const btnZapperStart = document.getElementById("btn-zapper-start");
const zapperActionsRow = document.getElementById("zapper-actions-row");
const btnZapperUndo = document.getElementById("btn-zapper-undo");
const btnZapperClear = document.getElementById("btn-zapper-clear");
let currentZapperCount = 0;
const shieldSiteState = document.getElementById("shield-site-state");
const shieldGlobalToggle = document.getElementById("shield-global-toggle");
const btnUpdateLists = document.getElementById("btn-update-lists");
const shieldUpdateStatus = document.getElementById("shield-update-status");
const adblockCheckbox = document.getElementById("adblock-checkbox");
const btnStoreEdge = document.getElementById("btn-store-edge");
const crxForm = document.getElementById("crx-form");
const crxInput = document.getElementById("crx-input");
const addonsListEl = document.getElementById("addons-list");
const addonsCountEl = document.getElementById("addons-count");
const panelToast = document.getElementById("panel-toast");

const promptKind = document.getElementById("prompt-kind");
const promptVersion = document.getElementById("prompt-version");
const promptName = document.getElementById("prompt-name");
const promptDesc = document.getElementById("prompt-desc");
const promptMatches = document.getElementById("prompt-matches");

let pendingAddon = null;
let currentShieldDomain = "";
let toastTimer = null;
let panelOpenedAt = 0;
let recentDownloads = [];
let lastAddons = [];
let isDraggingDownload = false;
let dragResetTimer = null;

function clearDraggingDownloadFlag() {
  isDraggingDownload = false;
  if (dragResetTimer) {
    clearTimeout(dragResetTimer);
    dragResetTimer = null;
  }
}

function attachDownloadDrag(row, downloadId) {
  row.classList.add("draggable");
  row.setAttribute("draggable", "false");
  row.title = tr("dl.drag_hint");
  row.addEventListener("pointerdown", (event) => {
    if (event.button !== 0 || event.target.closest("button")) {
      return;
    }
    const startX = event.clientX;
    const startY = event.clientY;
    let dispatched = false;

    const cleanup = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onEnd);
      window.removeEventListener("pointercancel", onEnd);
    };

    const onMove = (moveEvent) => {
      if (dispatched) {
        return;
      }
      if (Math.hypot(moveEvent.clientX - startX, moveEvent.clientY - startY) >= 6) {
        dispatched = true;
        cleanup();
        isDraggingDownload = true;
        if (dragResetTimer) {
          clearTimeout(dragResetTimer);
        }
        dragResetTimer = setTimeout(clearDraggingDownloadFlag, 800);
        sendIpc({ type: "StartDownloadDrag", download_id: downloadId });
      }
    };

    const onEnd = () => {
      cleanup();
      if (!dispatched) {
        clearDraggingDownloadFlag();
      }
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onEnd);
    window.addEventListener("pointercancel", onEnd);
  });
}

function tr(key, vars) {
  if (typeof window.t === "function") {
    return window.t(key, vars);
  }
  return key;
}

function hexToRgbTriplet(hex) {
  const match = /^#?([0-9a-f]{6})$/i.exec(String(hex || "").trim());
  if (!match) {
    return null;
  }
  const num = parseInt(match[1], 16);
  return ((num >> 16) & 255) + ", " + ((num >> 8) & 255) + ", " + (num & 255);
}

function applyPanelTheme(settings) {
  if (!settings || typeof settings !== "object") {
    return;
  }
  const root = document.documentElement;
  const accent = settings.accent_color || settings.theme_accent;
  if (accent) {
    root.style.setProperty("--accent", accent);
    const rgb = hexToRgbTriplet(accent);
    if (rgb) {
      root.style.setProperty("--accent-rgb", rgb);
    }
  }
  document.body.classList.toggle("solid-mode", settings.transparent_mode === false);
  if (typeof settings.glass_opacity === "number" && Number.isFinite(settings.glass_opacity)) {
    const frosted = Math.min(0.95, Math.max(0.76, settings.glass_opacity));
    root.style.setProperty("--glass-opacity", frosted.toFixed(2));
  }
  if (typeof settings.glass_blur_px === "number" && Number.isFinite(settings.glass_blur_px)) {
    root.style.setProperty("--glass-blur", Math.max(0, Math.min(32, settings.glass_blur_px)) + "px");
  }
}

function sendIpc(payload) {
  if (window.ipc && typeof window.ipc.postMessage === "function") {
    window.ipc.postMessage(JSON.stringify(payload));
  }
}

function formatBytes(bytes) {
  const value = Number(bytes || 0);
  if (!Number.isFinite(value) || value <= 0) {
    return tr("dl.unknown_size");
  }
  const units = ["B", "KB", "MB", "GB"];
  let size = value;
  let unit = 0;
  while (size >= 1024 && unit < units.length - 1) {
    size /= 1024;
    unit += 1;
  }
  return (unit === 0 ? String(Math.round(size)) : size.toFixed(size >= 10 ? 1 : 2)) + " " + units[unit];
}

function reportDownloadsHeight() {
  if (document.body.dataset.mode !== "downloads") {
    return;
  }
  requestAnimationFrame(() => {
    const header = downloadsView.querySelector(".dl-pop-header");
    const footer = downloadsView.querySelector(".dl-pop-footer");
    const headerH = header ? header.offsetHeight : 44;
    const footerH = footer ? footer.offsetHeight : 38;
    const listH = Math.min(316, Math.max(84, dlPopListEl.scrollHeight + 2));
    const total = Math.min(420, Math.max(168, headerH + footerH + listH + 18));
    sendIpc({ type: "SetDownloadsPanelHeight", height: total });
  });
}

function renderRecentDownloads() {
  const items = Array.isArray(recentDownloads)
    ? recentDownloads.filter((item) => item && typeof item === "object").slice(0, 5)
    : [];
  dlPopListEl.innerHTML = "";

  if (!items.length) {
    const empty = document.createElement("div");
    empty.className = "dl-empty";
    empty.innerHTML = `<svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" opacity="0.65"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg>`;
    const title = document.createElement("span");
    title.className = "dl-empty-title";
    title.textContent = tr("dl.empty_title");
    const sub = document.createElement("span");
    sub.className = "dl-empty-sub";
    sub.textContent = tr("dl.empty_sub");
    empty.appendChild(title);
    empty.appendChild(sub);
    dlPopListEl.appendChild(empty);
    reportDownloadsHeight();
    return;
  }

  for (const item of items) {
    const status = String(item.status || "in_progress");
    const row = document.createElement("div");
    row.className = "dl-pop-item";
    if (status === "completed") {
      attachDownloadDrag(row, item.id);
    }

    const icon = document.createElement("span");
    icon.className = "dl-file-icon " + status;
    icon.innerHTML = status === "completed"
      ? `<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.9"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><polyline points="14 2 14 8 20 8"/></svg>`
      : `<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.9"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg>`;

    const meta = document.createElement("div");
    meta.className = "dl-pop-meta";

    const name = document.createElement("span");
    name.className = "dl-pop-name";
    name.title = item.name || item.path || "";
    name.textContent = item.name || "file";

    const sub = document.createElement("span");
    sub.className = "dl-pop-sub " + status;
    const received = Number(item.received_bytes || 0);
    const total = item.total_bytes ? Number(item.total_bytes) : 0;

    if (status === "in_progress") {
      if (total > 0) {
        const pct = Math.max(0, Math.min(100, Math.round((received / total) * 100)));
        sub.textContent = pct + "% · " + formatBytes(received) + " / " + formatBytes(total);
      } else if (received > 0) {
        sub.textContent = tr("dl.in_progress") + " · " + formatBytes(received);
      } else {
        sub.textContent = tr("dl.in_progress");
      }
    } else if (status === "completed") {
      const sizeText = formatBytes(total > 0 ? total : received);
      sub.textContent = sizeText !== tr("dl.unknown_size")
        ? tr("dl.completed") + " · " + sizeText
        : tr("dl.completed");
    } else {
      sub.textContent = tr("dl.failed");
    }

    meta.appendChild(name);
    if (status === "in_progress") {
      const track = document.createElement("div");
      track.className = "dl-progress-track";
      const fill = document.createElement("div");
      if (total > 0) {
        const pct = Math.max(2, Math.min(100, Math.round((received / total) * 100)));
        fill.className = "dl-progress-fill";
        fill.style.width = pct + "%";
      } else {
        fill.className = "dl-progress-fill indeterminate";
      }
      track.appendChild(fill);
      meta.appendChild(track);
    }
    meta.appendChild(sub);

    const actions = document.createElement("div");
    actions.className = "dl-pop-actions";

    if (status === "completed") {
      const openBtn = document.createElement("button");
      openBtn.type = "button";
      openBtn.className = "dl-icon-btn";
      openBtn.title = tr("dl.open");
      openBtn.setAttribute("aria-label", tr("dl.open"));
      openBtn.innerHTML = `<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2"><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/><polyline points="15 3 21 3 21 9"/><line x1="10" y1="14" x2="21" y2="3"/></svg>`;
      openBtn.addEventListener("click", () => {
        sendIpc({ type: "OpenDownloadedFile", id: item.id });
        sendIpc({ type: "CloseAddonsPanel" });
      });
      actions.appendChild(openBtn);
    }

    const folderBtn = document.createElement("button");
    folderBtn.type = "button";
    folderBtn.className = "dl-icon-btn";
    folderBtn.title = tr("dl.show_folder");
    folderBtn.setAttribute("aria-label", tr("dl.show_folder"));
    folderBtn.innerHTML = `<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>`;
    folderBtn.addEventListener("click", () => {
      sendIpc({ type: "ShowDownloadInFolder", id: item.id });
      sendIpc({ type: "CloseAddonsPanel" });
    });
    actions.appendChild(folderBtn);

    row.appendChild(icon);
    row.appendChild(meta);
    row.appendChild(actions);
    dlPopListEl.appendChild(row);
  }
  reportDownloadsHeight();
}

function showToast(message, isError) {
  panelToast.textContent = message;
  panelToast.classList.toggle("error", Boolean(isError));
  panelToast.classList.remove("hidden");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => panelToast.classList.add("hidden"), 2400);
}

function setMode(mode) {
  if (mode !== "closed") {
    panelOpenedAt = Date.now();
  }
  document.body.dataset.mode = mode;
  hubView.classList.toggle("hidden", mode !== "hub");
  promptView.classList.toggle("hidden", mode !== "prompt");
  shieldView.classList.toggle("hidden", mode !== "shield");
  downloadsView.classList.toggle("hidden", mode !== "downloads");
  if (mode === "downloads") {
    renderRecentDownloads();
  }
}

function updateShieldVisualState(globalEnabled, siteEnabled) {
  const active = Boolean(globalEnabled && siteEnabled);
  shieldHeadIcon.classList.toggle("active", active);
  shieldView.classList.toggle("paused", !active);
  if (!currentShieldDomain) {
    shieldSiteState.textContent = tr("add.internal");
    shieldSiteToggle.title = "";
  } else if (!globalEnabled) {
    shieldSiteState.textContent = tr("add.paused_global");
    shieldSiteToggle.title = "";
  } else {
    shieldSiteState.textContent = siteEnabled ? tr("add.disable_site") : tr("add.enable_site");
    shieldSiteToggle.title = shieldSiteState.textContent;
  }
}

function renderShieldStats(event) {
  if (!event || typeof event !== "object") {
    return;
  }
  currentShieldDomain = event.domain || "";
  shieldDomainEl.textContent = currentShieldDomain || tr("add.internal");
  shieldCountEl.textContent = String(event.blocked_count || 0);
  shieldGlobalToggle.checked = Boolean(event.global_enabled);
  shieldSiteToggle.checked = Boolean(event.site_enabled);
  shieldSiteToggle.disabled = !currentShieldDomain;
  if (btnZapperStart) {
    btnZapperStart.disabled = !currentShieldDomain;
  }
  updateShieldVisualState(event.global_enabled, event.site_enabled);
}

function renderZapperStats(event) {
  if (!event || typeof event !== "object") {
    return;
  }
  currentZapperCount = Number(event.count || 0);
  if (zapperActionsRow) {
    zapperActionsRow.classList.toggle("hidden", currentZapperCount <= 0);
  }
  if (btnZapperClear) {
    btnZapperClear.textContent = tr("add.zap_clear_count", { count: currentZapperCount });
  }
}

function kindShortLabel(kind) {
  switch (kind) {
    case "user_script":
      return "JS";
    case "user_style":
      return "CSS";
    default:
      return "CRX";
  }
}

function kindFullLabel(kind) {
  switch (kind) {
    case "user_script":
      return "Userscript";
    case "user_style":
      return "Userstyle";
    default:
      return tr("add.kind_ext");
  }
}

function renderAddons(items) {
  const list = Array.isArray(items)
    ? items.filter((addon) => addon && typeof addon === "object")
    : [];
  lastAddons = list;
  addonsCountEl.textContent = String(list.length);
  addonsListEl.innerHTML = "";

  if (!list.length) {
    const empty = document.createElement("li");
    empty.className = "empty-state";
    empty.textContent = tr("add.empty");
    addonsListEl.appendChild(empty);
    return;
  }

  for (const addon of list) {
    const row = document.createElement("li");
    row.className = "addon-item";

    const meta = document.createElement("div");
    meta.className = "addon-meta";

    const titleRow = document.createElement("div");
    titleRow.className = "addon-title-row";

    const pill = document.createElement("span");
    pill.className = "kind-pill " + String(addon.kind || "crx");
    pill.textContent = kindShortLabel(addon.kind);

    const name = document.createElement("span");
    name.className = "addon-name";
    name.textContent = addon.name || "Addon";

    titleRow.appendChild(pill);
    titleRow.appendChild(name);

    const sub = document.createElement("span");
    sub.className = "addon-sub";
    const matchInfo = Array.isArray(addon.match_patterns) && addon.match_patterns.length
      ? addon.match_patterns[0]
      : "Local";
    sub.textContent = "v" + (addon.version || "1.0.0") + " · " + matchInfo;

    meta.appendChild(titleRow);
    meta.appendChild(sub);

    const actions = document.createElement("div");
    actions.className = "addon-actions";

    const toggleLabel = document.createElement("label");
    toggleLabel.className = "item-toggle";
    toggleLabel.title = addon.enabled ? tr("add.disable") : tr("add.enable");

    const checkbox = document.createElement("input");
    checkbox.type = "checkbox";
    checkbox.checked = Boolean(addon.enabled);
    checkbox.addEventListener("change", () => {
      sendIpc({ type: "ToggleAddon", id: addon.id, enabled: checkbox.checked });
    });

    const track = document.createElement("span");
    track.className = "switch-track";
    const thumb = document.createElement("span");
    thumb.className = "switch-thumb";
    track.appendChild(thumb);

    toggleLabel.appendChild(checkbox);
    toggleLabel.appendChild(track);

    const delBtn = document.createElement("button");
    delBtn.type = "button";
    delBtn.className = "btn-delete";
    delBtn.title = tr("add.delete");
    delBtn.setAttribute("aria-label", tr("add.delete"));
    delBtn.innerHTML = `<svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><path d="M3 4.5h10M6 4.5V3h4v1.5M5 4.5l.6 8.2a1 1 0 0 0 1 .9h2.8a1 1 0 0 0 1-.9l.6-8.2" /></svg>`;
    delBtn.addEventListener("click", () => {
      sendIpc({ type: "DeleteAddon", id: addon.id });
    });

    actions.appendChild(toggleLabel);
    actions.appendChild(delBtn);

    row.appendChild(meta);
    row.appendChild(actions);
    addonsListEl.appendChild(row);
  }
}

function renderPrompt(addon) {
  if (!addon || typeof addon !== "object") {
    return;
  }
  pendingAddon = addon;
  promptKind.className = "kind-pill " + String(addon.kind || "crx");
  promptKind.textContent = kindFullLabel(addon.kind);
  promptVersion.textContent = "v" + (addon.version || "1.0.0");
  promptName.textContent = addon.name || "Addon";
  promptDesc.textContent = addon.description || tr("add.no_desc");
  promptMatches.innerHTML = "";

  const patterns = Array.isArray(addon.match_patterns) && addon.match_patterns.length
    ? addon.match_patterns
    : ["*://*/*"];
  for (const pattern of patterns) {
    const chip = document.createElement("span");
    chip.className = "match-chip";
    chip.textContent = String(pattern);
    promptMatches.appendChild(chip);
  }

  setMode("prompt");
}

window.__rustyNavReceive = (event) => {
  if (!event || typeof event !== "object") {
    return;
  }
  switch (event.type) {
    case "PanelMode":
      if (
        event.mode === "hub" ||
        event.mode === "prompt" ||
        event.mode === "shield" ||
        event.mode === "downloads" ||
        event.mode === "closed"
      ) {
        setMode(event.mode);
      }
      break;
    case "SettingsUpdated":
      if (event.settings && typeof event.settings === "object") {
        applyPanelTheme(event.settings);
        if (typeof event.settings.language === "string" && window.applyLanguage) {
          window.applyLanguage(event.settings.language);
        }
      }
      updateShieldVisualState(shieldGlobalToggle.checked, shieldSiteToggle.checked);
      if (document.body.dataset.mode === "downloads") {
        renderRecentDownloads();
      } else if (document.body.dataset.mode === "hub") {
        renderAddons(lastAddons);
      }
      break;
    case "DownloadsList":
      recentDownloads = Array.isArray(event.items) ? event.items : [];
      if (document.body.dataset.mode === "downloads") {
        renderRecentDownloads();
      }
      break;
    case "DownloadProgress":
      if (typeof event.id === "number") {
        const idx = recentDownloads.findIndex((item) => item && item.id === event.id);
        if (idx >= 0) {
          const target = recentDownloads[idx];
          target.received_bytes = Number(event.received_bytes || 0);
          if (Number(event.total_bytes || 0) > 0) {
            target.total_bytes = Number(event.total_bytes);
          }
          if (event.state === "Completed") {
            target.status = "completed";
          } else if (event.state === "Interrupted") {
            target.status = "failed";
          } else {
            target.status = "in_progress";
          }
          if (document.body.dataset.mode === "downloads") {
            renderRecentDownloads();
          }
        }
      }
      break;
    case "AdblockStatsUpdated":
      renderShieldStats(event);
      break;
    case "ZapperStatsUpdated":
      renderZapperStats(event);
      break;
    case "AdblockListsUpdated":
      btnUpdateLists.disabled = false;
      btnUpdateLists.textContent = tr("add.update_lists");
      shieldUpdateStatus.classList.remove("hidden", "ok", "error");
      if (event.ok) {
        shieldUpdateStatus.classList.add("ok");
        shieldUpdateStatus.textContent = tr("add.lists_ok", {
          count: Number(event.rules_count || 0).toLocaleString()
        });
      } else {
        shieldUpdateStatus.classList.add("error");
        shieldUpdateStatus.textContent = event.error || tr("add.lists_err");
      }
      break;
    case "AddonsList":
      adblockCheckbox.checked = Boolean(event.adblock_enabled);
      btnStoreEdge.classList.toggle("hidden", !event.is_windows);
      crxForm.classList.toggle("hidden", !event.is_windows);
      renderAddons(event.addons);
      break;
    case "AdblockStateChanged":
      adblockCheckbox.checked = Boolean(event.enabled);
      break;
    case "PromptInstallAddon":
      renderPrompt(event.addon);
      break;
    case "AddonInstalled":
      if (event.addon && event.addon.name) {
        showToast(tr("add.installed_toast", { name: event.addon.name }), false);
      }
      break;
    case "CrxInstalled":
      showToast(tr("add.crx_toast", { id: event.id || "" }), false);
      break;
    case "AddonError":
      showToast(event.error || tr("add.error_toast"), true);
      break;
  }
};

document.querySelectorAll(".store-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    const url = btn.getAttribute("data-url");
    if (url) {
      sendIpc({ type: "NewTab", url });
      sendIpc({ type: "CloseAddonsPanel" });
    }
  });
});

adblockCheckbox.addEventListener("change", () => {
  sendIpc({ type: "ToggleAdblock", enabled: adblockCheckbox.checked });
});

document.getElementById("btn-panel-close").addEventListener("click", () => {
  sendIpc({ type: "CloseAddonsPanel" });
});

document.getElementById("btn-shield-close").addEventListener("click", () => {
  sendIpc({ type: "CloseAddonsPanel" });
});

document.getElementById("btn-dl-close").addEventListener("click", () => {
  sendIpc({ type: "CloseAddonsPanel" });
});

document.getElementById("btn-dl-full-history").addEventListener("click", () => {
  sendIpc({ type: "OpenDownloadsPage" });
});

shieldSiteToggle.addEventListener("change", () => {
  if (!currentShieldDomain) {
    return;
  }
  updateShieldVisualState(shieldGlobalToggle.checked, shieldSiteToggle.checked);
  sendIpc({ type: "ToggleAdblockSite", domain: currentShieldDomain });
});

shieldGlobalToggle.addEventListener("change", () => {
  updateShieldVisualState(shieldGlobalToggle.checked, shieldSiteToggle.checked);
  sendIpc({ type: "ToggleAdblockGlobal" });
});

btnUpdateLists.addEventListener("click", () => {
  btnUpdateLists.disabled = true;
  btnUpdateLists.textContent = tr("add.updating_btn");
  shieldUpdateStatus.classList.remove("hidden", "ok", "error");
  shieldUpdateStatus.textContent = tr("add.updating_status");
  sendIpc({ type: "UpdateAdblockLists" });
});

crxForm.addEventListener("submit", (event) => {
  event.preventDefault();
  const id = crxInput.value.trim();
  if (!id) {
    return;
  }
  sendIpc({ type: "InstallCrx", id });
  crxInput.value = "";
});

if (btnZapperStart) {
  btnZapperStart.addEventListener("click", () => {
    sendIpc({ type: "StartElementZapper" });
  });
}
if (btnZapperUndo) {
  btnZapperUndo.addEventListener("click", () => {
    sendIpc({ type: "UndoLastZappedElement", host: currentShieldDomain || "" });
  });
}
if (btnZapperClear) {
  btnZapperClear.addEventListener("click", () => {
    sendIpc({ type: "ClearZappedElements", host: currentShieldDomain || "" });
  });
}

document.getElementById("btn-prompt-install").addEventListener("click", () => {
  if (pendingAddon) {
    sendIpc({ type: "ConfirmInstallAddon", id: pendingAddon.id });
    pendingAddon = null;
  }
});

document.getElementById("btn-prompt-cancel").addEventListener("click", () => {
  if (pendingAddon) {
    sendIpc({ type: "CancelInstallAddon", id: pendingAddon.id });
    pendingAddon = null;
  }
});

document.addEventListener("click", (event) => {
  if (event.target === document.body || event.target === document.documentElement) {
    if (document.body.dataset.mode !== "prompt") {
      sendIpc({ type: "CloseAddonsPanel" });
    }
  }
});

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    if (document.body.dataset.mode === "prompt" && pendingAddon) {
      sendIpc({ type: "CancelInstallAddon", id: pendingAddon.id });
      pendingAddon = null;
    } else {
      sendIpc({ type: "CloseAddonsPanel" });
    }
  }
});

window.addEventListener("pointerup", () => {
  clearDraggingDownloadFlag();
});

window.addEventListener("pointercancel", () => {
  clearDraggingDownloadFlag();
});

window.addEventListener("focus", () => {
  clearDraggingDownloadFlag();
});

window.addEventListener("blur", () => {
  const mode = document.body.dataset.mode;
  if (
    !isDraggingDownload &&
    (mode === "shield" || mode === "downloads" || mode === "hub") &&
    Date.now() - panelOpenedAt > 180
  ) {
    sendIpc({ type: "CloseAddonsPanel", blur: true });
  }
});

sendIpc({ type: "UiReady", surface: "panel" });
sendIpc({ type: "GetAddons" });
sendIpc({ type: "GetDownloads" });
