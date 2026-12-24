const params = new URLSearchParams(window.location.search);
const reason = (params.get("reason") || "http").toLowerCase();
const targetUrl = params.get("target") || "app://newtab";
const host = params.get("host") || (() => {
  try {
    return new URL(targetUrl).hostname;
  } catch (_) {
    return targetUrl;
  }
})();
const kind = reason === "cert" ? "invalid_cert" : "http";

const titleEl = document.getElementById("warn-title");
const descEl = document.getElementById("warn-desc");
const hostEl = document.getElementById("warn-host");
const urlEl = document.getElementById("warn-url");

function tr(key, vars) {
  if (typeof window.t === "function") {
    return window.t(key, vars);
  }
  return key;
}

function renderWarningText() {
  if (kind === "invalid_cert") {
    titleEl.textContent = tr("warn.cert_title");
    descEl.textContent = tr("warn.cert_desc");
  } else {
    titleEl.textContent = tr("warn.http_title");
    descEl.textContent = tr("warn.http_desc");
  }
}

renderWarningText();

hostEl.textContent = host;
urlEl.textContent = targetUrl;

function sendIpc(payload) {
  if (window.ipc && window.ipc.postMessage) {
    window.ipc.postMessage(JSON.stringify(payload));
  }
}

window.__rustyNavReceive = (event) => {
  if (event && event.type === "SettingsUpdated" && event.settings) {
    const accent = event.settings.accent_color || event.settings.theme_accent;
    if (accent) {
      document.documentElement.style.setProperty("--accent", accent);
      const m = /^#?([0-9a-f]{6})$/i.exec(String(accent).trim());
      if (m) {
        const n = parseInt(m[1], 16);
        document.documentElement.style.setProperty(
          "--accent-rgb",
          ((n >> 16) & 255) + ", " + ((n >> 8) & 255) + ", " + (n & 255)
        );
      }
    }
    document.body.classList.toggle("solid-mode", event.settings.transparent_mode === false);
    if (typeof event.settings.language === "string") {
      if (window.applyLanguage) {
        window.applyLanguage(event.settings.language);
      }
      renderWarningText();
    }
  }
};

document.getElementById("btn-safe").addEventListener("click", () => {
  if (window.history.length > 1) {
    window.history.back();
  } else {
    sendIpc({ type: "Navigate", url: "app://newtab" });
  }
});

document.getElementById("btn-once").addEventListener("click", () => {
  sendIpc({
    type: "AllowUnsafeHost",
    host,
    target_url: targetUrl,
    kind,
    remember: false
  });
});

document.getElementById("btn-trust").addEventListener("click", () => {
  sendIpc({
    type: "AllowUnsafeHost",
    host,
    target_url: targetUrl,
    kind,
    remember: true
  });
});
