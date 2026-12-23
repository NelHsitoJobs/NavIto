const navButtons = document.querySelectorAll(".nav-item");
const sections = {
  appearance: document.getElementById("sec-appearance"),
  history: document.getElementById("sec-history"),
  passwords: document.getElementById("sec-passwords"),
  security: document.getElementById("sec-security")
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
const languageSelect = document.getElementById("language-select");
const autoCheckUpdatesCheckbox = document.getElementById("auto-check-updates");
const aboutVersionEl = document.getElementById("about-version");
const updateStatusText = document.getElementById("update-status-text");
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
const passwordSearch = document.getElementById("password-search");
const passwordsList = document.getElementById("passwords-list");

const PRESETS = {
  obsidian: { accent: "#8ab4f8", surface: "#14161c", opacity: 0.3, blur: 14 },
  midnight: { accent: "#60a5fa", surface: "#0c1222", opacity: 0.42, blur: 16 },
  emerald: { accent: "#34d399", surface: "#0d1a16", opacity: 0.36, blur: 14 },
  crimson: { accent: "#fb7185", surface: "#1d1014", opacity: 0.38, blur: 14 },
  pure_glass: { accent: "#a5b4fc", surface: "#14161c", opacity: 0.15, blur: 10 }
};

let currentSettings = {
  layout_mode: "top_bar",
  sidebar_collapsed: false,
  accent_color: "#8ab4f8",
  surface_color: "#14161c",
  glass_opacity: 0.3,
  glass_blur_px: 14,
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
  theme_accent: "#6c5ce7",
  startup_mode: "newtab"
};
let currentMcpToken = "";
let currentUpdateState = "idle";
let passwordsState = [];
let revealedSecrets = {};
let copyPendingId = null;
let toastTimer = null;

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

function applyThemeVars(settings) {
  const root = document.documentElement;
  root.style.setProperty("--accent", settings.accent_color || "#8ab4f8");
  root.style.setProperty("--surface", settings.surface_color || "#14161c");
  root.style.setProperty("--glass-opacity", String(settings.glass_opacity ?? 0.3));
  root.style.setProperty("--glass-blur", (settings.glass_blur_px ?? 14) + "px");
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
    previewLabel.textContent = "Color sólido: " + (val || settings.surface_color);
  } else if (type === "gradient") {
    bgPreview.style.background = val || "linear-gradient(135deg, #0f172a, #312e81)";
    previewLabel.textContent = "Gradiente CSS";
  } else if (type === "image") {
    previewImg.src = "/custom-bg?t=" + Date.now();
    previewImg.classList.remove("hidden");
    previewLabel.textContent = val ? "Imagen local cargada" : "Elige una imagen local";
  } else if (type === "video") {
    previewVideo.src = "/custom-bg?t=" + Date.now();
    previewVideo.classList.remove("hidden");
    previewVideo.play().catch(() => {});
    previewLabel.textContent = val ? "Video local en bucle" : "Elige un video .mp4 / .webm";
  } else if (type === "acrylic") {
    previewLabel.textContent = "Acrylic (blur nativo sobre escritorio)";
  } else {
    previewLabel.textContent = "Transparente (Wallpaper Engine / waywe-rs)";
  }
}

function applySettingsToUi(settings) {
  currentSettings = { ...currentSettings, ...settings };
  const lang = currentSettings.language === "es" ? "es" : "en";
  if (languageSelect) {
    languageSelect.value = lang;
  }
  if (window.applyLanguage) {
    window.applyLanguage(lang);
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
}

function pushSettingsUpdate(patch) {
  currentSettings = { ...currentSettings, ...patch };
  applySettingsToUi(currentSettings);
  sendIpc({ type: "UpdateSettings", settings: currentSettings });
}

function dateGroupLabel(timestampSec) {
  const date = new Date(timestampSec * 1000);
  const now = new Date();
  const startToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const startTarget = new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
  const diffDays = Math.round((startToday - startTarget) / 86400000);
  if (diffDays <= 0) return "Hoy";
  if (diffDays === 1) return "Ayer";
  return date.toLocaleDateString("es-ES", { day: "numeric", month: "long", year: "numeric" });
}

function renderHistory(items) {
  const list = Array.isArray(items) ? items : [];
  historyGroups.innerHTML = "";
  if (!list.length) {
    const empty = document.createElement("div");
    empty.className = "empty-note";
    empty.textContent = "No hay entradas en el historial.";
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
      del.textContent = "Borrar";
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
    empty.textContent = "No hay contraseñas guardadas.";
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
    revealBtn.textContent = secret ? "Ocultar" : "Mostrar";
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
    copyBtn.textContent = "Copiar";
    copyBtn.addEventListener("click", () => {
      if (revealedSecrets[item.id]) {
        navigator.clipboard && navigator.clipboard.writeText(revealedSecrets[item.id]).catch(() => {});
        showToast("Contraseña copiada");
      } else {
        copyPendingId = item.id;
        sendIpc({ type: "RevealPassword", id: item.id });
      }
    });

    const delBtn = document.createElement("button");
    delBtn.type = "button";
    delBtn.className = "btn small danger";
    delBtn.textContent = "Eliminar";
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
  const list = Array.isArray(items) ? items : [];
  securityExceptionsList.innerHTML = "";
  if (!list.length) {
    const empty = document.createElement("li");
    empty.className = "empty-note";
    empty.textContent = "No hay servidores con excepciones activas";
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
      certBadge.textContent = "Certificado propio";
      badges.appendChild(certBadge);
    }
    main.appendChild(title);
    main.appendChild(badges);

    const revoke = document.createElement("button");
    revoke.type = "button";
    revoke.className = "btn small danger";
    revoke.textContent = "Revocar";
    revoke.addEventListener("click", () => {
      sendIpc({ type: "RevokeSecurityException", host: item.host });
      showToast("Excepción revocada: " + item.host);
    });

    li.appendChild(main);
    li.appendChild(revoke);
    securityExceptionsList.appendChild(li);
  }
}

window.__rustyNavReceive = (event) => {
  switch (event.type) {
    case "SettingsUpdated":
      applySettingsToUi(event.settings);
      break;
    case "HistoryList":
      renderHistory(event.items);
      break;
    case "BrowsingDataCleared":
      showToast(event.ok ? "Datos de navegación eliminados" : (event.error || "Error al limpiar datos"));
      sendIpc({ type: "GetHistory", query: historySearch.value || null, limit: 120 });
      break;
    case "BookmarksImported":
      showToast(event.count > 0 ? event.count + " marcadores importados de Chrome" : "No se encontraron marcadores nuevos de Chrome");
      break;
    case "PasswordsList":
      passwordsState = Array.isArray(event.items) ? event.items : [];
      renderPasswords();
      break;
    case "PasswordRevealed":
      if (copyPendingId === event.id) {
        copyPendingId = null;
        navigator.clipboard && navigator.clipboard.writeText(event.password).catch(() => {});
        showToast("Contraseña copiada al portapapeles");
      } else {
        revealedSecrets[event.id] = event.password;
        renderPasswords();
      }
      break;
    case "PasswordError":
      showToast(event.error || "Error de bóveda");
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
    showToast("Layout actualizado");
  });
});

sidebarCollapsedCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ sidebar_collapsed: sidebarCollapsedCheckbox.checked });
});

enableTabDetachCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ enable_tab_detach: enableTabDetachCheckbox.checked });
  showToast(enableTabDetachCheckbox.checked ? "Separación de pestañas activada" : "Separación de pestañas desactivada");
});

enableTilingCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ enable_tiling: enableTilingCheckbox.checked });
  showToast(enableTilingCheckbox.checked ? "Modo mosaico activado" : "Modo mosaico desactivado");
});

tilingGapInput.addEventListener("input", () => {
  const gap = Math.min(16, Math.max(0, Number(tilingGapInput.value)));
  gapVal.textContent = gap + "px";
  currentSettings = { ...currentSettings, tiling_gap_px: gap };
  sendIpc({ type: "UpdateSettings", settings: currentSettings });
});

blockLocalScanCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ block_local_network_scan: blockLocalScanCheckbox.checked });
  showToast(blockLocalScanCheckbox.checked ? "Anti-Ping LAN activado" : "Anti-Ping LAN desactivado");
});

httpsOnlyCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ https_only_mode: httpsOnlyCheckbox.checked });
  showToast(httpsOnlyCheckbox.checked ? "Modo HTTPS-Only activado" : "Modo HTTPS-Only desactivado");
});

webrtcProtectionCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ webrtc_ip_protection: webrtcProtectionCheckbox.checked });
  showToast("Protección WebRTC actualizada (aplica en nuevas pestañas)");
});

adblockEnabledCheckbox.addEventListener("change", () => {
  const enabled = adblockEnabledCheckbox.checked;
  sendIpc({ type: "ToggleAdblock", enabled });
  showToast(enabled ? "Escudo anti-anuncios activado" : "Escudo anti-anuncios desactivado");
});

document.querySelectorAll(".preset-chip").forEach((chip) => {
  chip.addEventListener("click", () => {
    const preset = PRESETS[chip.dataset.preset];
    if (!preset) return;
    pushSettingsUpdate({
      accent_color: preset.accent,
      surface_color: preset.surface,
      glass_opacity: preset.opacity,
      glass_blur_px: preset.blur
    });
    showToast("Tema aplicado: " + chip.textContent.trim());
  });
});

accentInput.addEventListener("input", () => {
  accentHex.textContent = accentInput.value;
  document.documentElement.style.setProperty("--accent", accentInput.value);
});

surfaceInput.addEventListener("input", () => {
  surfaceHex.textContent = surfaceInput.value;
  document.documentElement.style.setProperty("--surface", surfaceInput.value);
});

opacityInput.addEventListener("input", () => {
  const val = Number(opacityInput.value) / 100;
  opacityVal.textContent = opacityInput.value + "%";
  document.documentElement.style.setProperty("--glass-opacity", String(val));
});

blurInput.addEventListener("input", () => {
  blurVal.textContent = blurInput.value + "px";
  document.documentElement.style.setProperty("--glass-blur", blurInput.value + "px");
});

document.getElementById("btn-save-settings").addEventListener("click", () => {
  pushSettingsUpdate({
    accent_color: accentInput.value,
    theme_accent: accentInput.value,
    surface_color: surfaceInput.value,
    glass_opacity: Number(opacityInput.value) / 100,
    glass_blur_px: Number(blurInput.value),
    newtab_bg_type: bgTypeSelect.value,
    newtab_bg_value: bgValueInput.value.trim()
  });
  showToast("Configuración guardada");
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
  showToast("Explorador restablecido a detección automática");
});

historySearch.addEventListener("input", () => {
  sendIpc({ type: "GetHistory", query: historySearch.value || null, limit: 120 });
});

document.getElementById("btn-import-chrome").addEventListener("click", () => {
  sendIpc({ type: "ImportChromeBookmarks" });
});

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
  showToast("Contraseña guardada cifrada");
});

function renderDisplayAudit(event) {
  const ok = Boolean(event.passed);
  displayAuditSummary.textContent = (event.summary || "Auditoría completada") + (event.log_path ? " · Log: " + event.log_path : "");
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
  showToast(ok ? "Auditoría multimonitor: OK" : "Se detectaron problemas multimonitor");
}

document.getElementById("btn-run-display-audit").addEventListener("click", () => {
  sendIpc({ type: "RunDisplayAudit" });
});

mcpEnabledCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ mcp_enabled: mcpEnabledCheckbox.checked });
  showToast(mcpEnabledCheckbox.checked ? "Servidor MCP local activado" : "Servidor MCP local desactivado");
});

mcpAllowInteractionsCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ mcp_allow_interactions: mcpAllowInteractionsCheckbox.checked });
  showToast(mcpAllowInteractionsCheckbox.checked ? "Modo interactivo MCP activado" : "MCP en modo solo lectura");
});

mcpPortInput.addEventListener("change", () => {
  const parsed = Math.min(65535, Math.max(1024, Number(mcpPortInput.value) || 47891));
  mcpPortInput.value = String(parsed);
  pushSettingsUpdate({ mcp_port: parsed });
  showToast("Puerto MCP actualizado: " + parsed);
});

document.getElementById("btn-mcp-regenerate-token").addEventListener("click", () => {
  sendIpc({ type: "RegenerateMcpToken" });
  showToast("Token MCP regenerado");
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
  showToast("Configuración MCP (JSON) copiada");
});

function renderUpdateStatus(event) {
  currentUpdateState = event.state || "idle";
  if (event.current_version) {
    aboutVersionEl.textContent = "v" + event.current_version.replace(/^v/i, "");
  }
  const latest = event.latest_version ? event.latest_version : "";
  switch (currentUpdateState) {
    case "checking":
      updateStatusText.textContent = "Buscando actualizaciones...";
      btnCheckUpdates.textContent = "Buscando...";
      btnCheckUpdates.disabled = true;
      break;
    case "downloading":
      updateStatusText.textContent = "Descargando " + latest + " y verificando SHA-256...";
      btnCheckUpdates.textContent = "Descargando...";
      btnCheckUpdates.disabled = true;
      break;
    case "ready":
      updateStatusText.textContent = "Listo para reiniciar y actualizar a " + latest;
      btnCheckUpdates.textContent = "Reiniciar para actualizar";
      btnCheckUpdates.disabled = false;
      break;
    case "up_to_date":
    case "idle":
      updateStatusText.textContent = "NavIto está actualizado";
      btnCheckUpdates.textContent = "Buscar actualizaciones";
      btnCheckUpdates.disabled = false;
      break;
    case "error":
      updateStatusText.textContent = event.error || "Error al comprobar actualizaciones";
      btnCheckUpdates.textContent = "Buscar actualizaciones";
      btnCheckUpdates.disabled = false;
      break;
    default:
      updateStatusText.textContent = "NavIto está actualizado";
      btnCheckUpdates.textContent = "Buscar actualizaciones";
      btnCheckUpdates.disabled = false;
      break;
  }
}

languageSelect.addEventListener("change", () => {
  const next = languageSelect.value === "es" ? "es" : "en";
  if (window.applyLanguage) {
    window.applyLanguage(next);
  }
  pushSettingsUpdate({ language: next });
});

autoCheckUpdatesCheckbox.addEventListener("change", () => {
  pushSettingsUpdate({ auto_check_updates: autoCheckUpdatesCheckbox.checked });
  showToast(autoCheckUpdatesCheckbox.checked ? "Actualizaciones automáticas activadas" : "Actualizaciones automáticas desactivadas");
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
