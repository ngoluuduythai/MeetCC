const OVERLAY_ID = "meetcc-cc-overlay";

function ensureOverlay() {
  let overlay = document.getElementById(OVERLAY_ID);
  if (overlay) {
    return overlay;
  }
  overlay = document.createElement("div");
  overlay.id = OVERLAY_ID;
  overlay.setAttribute("role", "status");
  overlay.setAttribute("aria-live", "polite");
  const video = document.querySelector("video");
  if (video && video.parentElement) {
    video.parentElement.style.position = video.parentElement.style.position || "relative";
    video.parentElement.appendChild(overlay);
  } else {
    document.documentElement.appendChild(overlay);
  }
  return overlay;
}

chrome.runtime.onMessage.addListener((message) => {
  if (message?.type !== "caption" || !message.payload) {
    return;
  }
  const overlay = ensureOverlay();
  const payload = message.payload;
  if (payload.type === "partial") {
    overlay.dataset.partial = payload.text || "";
  } else if (payload.type === "commit") {
    const previous = overlay.dataset.committed || "";
    overlay.dataset.committed = `${previous} ${payload.text || ""}`.trim();
    overlay.dataset.partial = "";
  } else if (payload.type === "eou") {
    overlay.dataset.partial = "";
  }
  const committed = overlay.dataset.committed || "";
  const partial = overlay.dataset.partial || "";
  overlay.textContent = `${committed} ${partial}`.trim();
});
