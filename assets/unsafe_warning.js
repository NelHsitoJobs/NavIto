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

if (kind === "invalid_cert") {
  titleEl.textContent = "Certificado no verificado";
  descEl.textContent = "El certificado TLS de este servidor es autofirmado, caducado o no coincide con el dominio. Continúa solo si confías en este equipo.";
} else {
  titleEl.textContent = "Conexión no segura (HTTP)";
  descEl.textContent = "El servidor no respondió por HTTPS y esta página viajaría sin cifrar. Puedes volver o permitir este host bajo tu criterio.";
}

hostEl.textContent = host;
urlEl.textContent = targetUrl;

function sendIpc(payload) {
  if (window.ipc && window.ipc.postMessage) {
    window.ipc.postMessage(JSON.stringify(payload));
  }
}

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
