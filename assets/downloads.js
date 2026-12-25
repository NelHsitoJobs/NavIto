const searchInput = document.getElementById("dl-search");
const listEl = document.getElementById("dl-list");

let allDownloads = [];

function attachDownloadDrag(card, downloadId) {
  card.classList.add("draggable");
  card.setAttribute("draggable", "false");
  card.title = tr("dl.drag_hint");
  card.addEventListener("pointerdown", (event) => {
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
        sendIpc({ type: "StartDownloadDrag", download_id: downloadId });
      }
    };

    const onEnd = () => {
      cleanup();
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

function formatTime(unixSec) {
  const num = Number(unixSec || 0);
  if (!num) {
    return "";
  }
  const lang = typeof window.getNavitoLang === "function" ? window.getNavitoLang() : "en";
  return new Date(num * 1000).toLocaleString(lang === "es" ? "es-ES" : "en-US");
}

function renderList() {
  const needle = searchInput.value.trim().toLowerCase();
  const filtered = allDownloads.filter((item) => {
    if (!needle) {
      return true;
    }
    return (
      String(item.name || "").toLowerCase().includes(needle) ||
      String(item.url || "").toLowerCase().includes(needle)
    );
  });

  listEl.innerHTML = "";
  if (!filtered.length) {
    const empty = document.createElement("div");
    empty.className = "empty";
    const strong = document.createElement("strong");
    strong.textContent = allDownloads.length ? tr("dl.no_matches") : tr("dl.empty_title");
    empty.appendChild(strong);
    if (!allDownloads.length) {
      const sub = document.createElement("span");
      sub.textContent = tr("dl.empty_sub");
      empty.appendChild(sub);
    }
    listEl.appendChild(empty);
    return;
  }

  for (const item of filtered) {
    const card = document.createElement("div");
    card.className = "dl-card";
    if (item.status === "completed") {
      attachDownloadDrag(card, item.id);
    }

    const icon = document.createElement("span");
    icon.className = "dl-icon " + item.status;
    icon.innerHTML = `<svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M11.5 2.5H5.5a1.5 1.5 0 0 0-1.5 1.5v12A1.5 1.5 0 0 0 5.5 17.5h9a1.5 1.5 0 0 0 1.5-1.5V7z"/><path d="M11.5 2.5V7H16"/></svg>`;

    const meta = document.createElement("div");
    meta.className = "dl-meta";

    const name = document.createElement("span");
    name.className = "dl-name";
    name.textContent = item.name || "file";

    const url = document.createElement("span");
    url.className = "dl-url";
    url.textContent = item.url || item.path || "";

    const status = document.createElement("span");
    status.className = "dl-status " + item.status;
    const received = Number(item.received_bytes || 0);
    const total = item.total_bytes ? Number(item.total_bytes) : 0;
    const when = formatTime(item.started_at);

    if (item.status === "in_progress") {
      if (total > 0) {
        const pct = Math.max(0, Math.min(100, Math.round((received / total) * 100)));
        status.textContent = pct + "% · " + formatBytes(received) + " / " + formatBytes(total);
      } else {
        status.textContent = tr("dl.in_progress") + (received > 0 ? " · " + formatBytes(received) : "");
      }
    } else if (item.status === "completed") {
      const size = formatBytes(total > 0 ? total : received);
      const parts = [tr("dl.completed")];
      if (size !== tr("dl.unknown_size")) {
        parts.push(size);
      }
      if (when) {
        parts.push(when);
      }
      status.textContent = parts.join(" · ");
    } else {
      status.textContent = when ? tr("dl.failed") + " · " + when : tr("dl.failed");
    }

    meta.appendChild(name);
    meta.appendChild(url);
    if (item.status === "in_progress") {
      const track = document.createElement("div");
      track.className = "progress-track";
      const fill = document.createElement("div");
      if (total > 0) {
        const pct = Math.max(2, Math.min(100, Math.round((received / total) * 100)));
        fill.className = "progress-fill";
        fill.style.width = pct + "%";
      } else {
        fill.className = "progress-fill indeterminate";
      }
      track.appendChild(fill);
      meta.appendChild(track);
    }
    meta.appendChild(status);

    const actions = document.createElement("div");
    actions.className = "dl-actions";
    if (item.status === "completed") {
      const openBtn = document.createElement("button");
      openBtn.type = "button";
      openBtn.className = "btn secondary";
      openBtn.textContent = tr("dl.open");
      openBtn.addEventListener("click", () => sendIpc({ type: "OpenDownloadedFile", id: item.id }));
      actions.appendChild(openBtn);
    }
    const folderBtn = document.createElement("button");
    folderBtn.type = "button";
    folderBtn.className = "btn secondary";
    folderBtn.textContent = tr("dl.show_folder");
    folderBtn.addEventListener("click", () => sendIpc({ type: "ShowDownloadInFolder", id: item.id }));
    actions.appendChild(folderBtn);

    card.appendChild(icon);
    card.appendChild(meta);
    card.appendChild(actions);
    listEl.appendChild(card);
  }
}

window.__rustyNavReceive = (event) => {
  if (!event || typeof event !== "object") {
    return;
  }
  if (event.type === "SettingsUpdated" && event.settings) {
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
    if (typeof event.settings.language === "string" && window.applyLanguage) {
      window.applyLanguage(event.settings.language);
      document.title = tr("dl.page_title");
    }
    renderList();
  } else if (event.type === "DownloadsList") {
    allDownloads = Array.isArray(event.items) ? event.items : [];
    renderList();
  }
};

searchInput.addEventListener("input", renderList);
document.getElementById("btn-open-folder").addEventListener("click", () => {
  sendIpc({ type: "OpenDownloadsFolder" });
});
document.getElementById("btn-clear-list").addEventListener("click", () => {
  sendIpc({ type: "ClearDownloads" });
});

sendIpc({ type: "GetSettings" });
sendIpc({ type: "UiReady", surface: "downloads" });
sendIpc({ type: "GetDownloads" });
