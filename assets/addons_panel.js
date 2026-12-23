const hubView = document.getElementById("hub-view");
const promptView = document.getElementById("prompt-view");
const shieldView = document.getElementById("shield-view");
const shieldHeadIcon = document.getElementById("shield-head-icon");
const shieldDomainEl = document.getElementById("shield-domain");
const shieldCountEl = document.getElementById("shield-count");
const shieldSiteToggle = document.getElementById("shield-site-toggle");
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

function sendIpc(payload) {
  window.ipc.postMessage(JSON.stringify(payload));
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
}

function updateShieldVisualState(globalEnabled, siteEnabled) {
  const active = Boolean(globalEnabled && siteEnabled);
  shieldHeadIcon.classList.toggle("active", active);
  shieldView.classList.toggle("paused", !active);
  if (!currentShieldDomain) {
    shieldSiteState.textContent = window.t("add.internal");
  } else if (!globalEnabled) {
    shieldSiteState.textContent = window.t("add.paused_global");
  } else {
    shieldSiteState.textContent = siteEnabled ? window.t("add.active") : window.t("add.paused_site");
  }
}

function renderShieldStats(event) {
  currentShieldDomain = event.domain || "";
  shieldDomainEl.textContent = currentShieldDomain || "Página interna";
  shieldCountEl.textContent = String(event.blocked_count || 0);
  shieldGlobalToggle.checked = Boolean(event.global_enabled);
  shieldSiteToggle.checked = Boolean(event.site_enabled);
  shieldSiteToggle.disabled = !currentShieldDomain;
  updateShieldVisualState(event.global_enabled, event.site_enabled);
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
      return "Extensión CRX";
  }
}

function renderAddons(items) {
  const list = Array.isArray(items) ? items : [];
  addonsCountEl.textContent = String(list.length);
  addonsListEl.innerHTML = "";

  if (!list.length) {
    const empty = document.createElement("li");
    empty.className = "empty-state";
    empty.textContent = "No hay scripts, estilos ni extensiones instaladas. Explora las tiendas compatibles arriba.";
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
    pill.className = "kind-pill " + addon.kind;
    pill.textContent = kindShortLabel(addon.kind);

    const name = document.createElement("span");
    name.className = "addon-name";
    name.textContent = addon.name;

    titleRow.appendChild(pill);
    titleRow.appendChild(name);

    const sub = document.createElement("span");
    sub.className = "addon-sub";
    const matchInfo = addon.match_patterns && addon.match_patterns.length ? addon.match_patterns[0] : "Local";
    sub.textContent = "v" + addon.version + " · " + matchInfo;

    meta.appendChild(titleRow);
    meta.appendChild(sub);

    const actions = document.createElement("div");
    actions.className = "addon-actions";

    const toggleLabel = document.createElement("label");
    toggleLabel.className = "item-toggle";
    toggleLabel.title = addon.enabled ? "Desactivar" : "Activar";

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
    delBtn.title = "Eliminar";
    delBtn.setAttribute("aria-label", "Eliminar");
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
  pendingAddon = addon;
  promptKind.className = "kind-pill " + addon.kind;
  promptKind.textContent = kindFullLabel(addon.kind);
  promptVersion.textContent = "v" + (addon.version || "1.0.0");
  promptName.textContent = addon.name || "Addon";
  promptDesc.textContent = addon.description || "Sin descripción proporcionada.";
  promptMatches.innerHTML = "";

  const patterns = Array.isArray(addon.match_patterns) && addon.match_patterns.length ? addon.match_patterns : ["*://*/*"];
  for (const pattern of patterns) {
    const chip = document.createElement("span");
    chip.className = "match-chip";
    chip.textContent = pattern;
    promptMatches.appendChild(chip);
  }

  setMode("prompt");
}

window.__rustyNavReceive = (event) => {
  switch (event.type) {
    case "PanelMode":
      if (event.mode === "hub" || event.mode === "prompt" || event.mode === "shield") {
        setMode(event.mode);
      }
      break;
    case "SettingsUpdated":
      if (event.settings && typeof event.settings.language === "string" && window.applyLanguage) {
        window.applyLanguage(event.settings.language);
      }
      break;
    case "AdblockStatsUpdated":
      renderShieldStats(event);
      break;
    case "AdblockListsUpdated":
      btnUpdateLists.disabled = false;
      btnUpdateLists.textContent = "Actualizar listas";
      shieldUpdateStatus.classList.remove("hidden", "ok", "error");
      if (event.ok) {
        shieldUpdateStatus.classList.add("ok");
        shieldUpdateStatus.textContent = "Listas al día (" + Number(event.rules_count || 0).toLocaleString() + " reglas)";
      } else {
        shieldUpdateStatus.classList.add("error");
        shieldUpdateStatus.textContent = event.error || "Error al actualizar listas";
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
      showToast("Instalado: " + event.addon.name, false);
      break;
    case "CrxInstalled":
      showToast("CRX desempaquetada: " + event.id, false);
      break;
    case "AddonError":
      showToast(event.error || "Error procesando addon", true);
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
  btnUpdateLists.textContent = "Actualizando...";
  shieldUpdateStatus.classList.remove("hidden", "ok", "error");
  shieldUpdateStatus.textContent = "Descargando EasyList, EasyPrivacy y uBlock...";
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

window.addEventListener("blur", () => {
  if (document.body.dataset.mode === "shield" && Date.now() - panelOpenedAt > 180) {
    sendIpc({ type: "CloseAddonsPanel" });
  }
});

sendIpc({ type: "GetAddons" });
