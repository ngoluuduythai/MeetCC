const statusEl = document.getElementById("status");
const portEl = document.getElementById("port");

document.getElementById("start").addEventListener("click", async () => {
  const port = Number(portEl.value) || 17890;
  const response = await chrome.runtime.sendMessage({ type: "start", port });
  statusEl.textContent = response?.ok ? "Streaming to MeetCC…" : response?.error || "Failed";
});

document.getElementById("stop").addEventListener("click", async () => {
  const response = await chrome.runtime.sendMessage({ type: "stop" });
  statusEl.textContent = response?.ok ? "Stopped" : response?.error || "Failed";
});

document.getElementById("notes").addEventListener("click", async () => {
  const port = Number(portEl.value) || 17890;
  try {
    const response = await fetch(`http://127.0.0.1:${port}/v1/actions/run`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ action: "meeting_notes" }),
    });
    const body = await response.json();
    statusEl.textContent = body.results?.[0]?.path || "Action finished";
  } catch (err) {
    statusEl.textContent = String(err);
  }
});
