const DEFAULT_PORT = 17890;

chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (message?.type === "start") {
    startCapture(message.port || DEFAULT_PORT)
      .then(() => sendResponse({ ok: true }))
      .catch((err) => sendResponse({ ok: false, error: String(err) }));
    return true;
  }
  if (message?.type === "stop") {
    stopCapture()
      .then(() => sendResponse({ ok: true }))
      .catch((err) => sendResponse({ ok: false, error: String(err) }));
    return true;
  }
  return false;
});

async function startCapture(port) {
  await chrome.storage.local.set({ meetccPort: port, meetccActive: true });
  const existing = await chrome.offscreen.hasDocument?.();
  if (!existing) {
    await chrome.offscreen.createDocument({
      url: "offscreen.html",
      reasons: ["USER_MEDIA"],
      justification: "Capture tab audio and stream 16 kHz PCM to the local MeetCC daemon.",
    });
  }
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  if (!tab?.id) {
    throw new Error("No active tab");
  }
  const streamId = await chrome.tabCapture.getMediaStreamId({ targetTabId: tab.id });
  await chrome.runtime.sendMessage({
    type: "offscreen-start",
    streamId,
    port,
    tabId: tab.id,
  });
}

async function stopCapture() {
  await chrome.storage.local.set({ meetccActive: false });
  try {
    await chrome.runtime.sendMessage({ type: "offscreen-stop" });
  } catch (_err) {
    // Offscreen document may already be gone.
  }
  try {
    await chrome.offscreen.closeDocument();
  } catch (_err) {
    // Already closed.
  }
}

chrome.runtime.onMessage.addListener((message) => {
  if (message?.type === "caption" && message.tabId) {
    chrome.tabs.sendMessage(message.tabId, message).catch(() => {});
  }
});
