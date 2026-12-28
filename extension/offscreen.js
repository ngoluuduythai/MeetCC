let socket = null;
let audioContext = null;
let workletNode = null;
let mediaStream = null;
let tabId = null;

chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (message?.type === "offscreen-start") {
    start(message)
      .then(() => sendResponse({ ok: true }))
      .catch((err) => sendResponse({ ok: false, error: String(err) }));
    return true;
  }
  if (message?.type === "offscreen-stop") {
    stop();
    sendResponse({ ok: true });
    return false;
  }
  return false;
});

async function start({ streamId, port, tabId: nextTabId }) {
  stop();
  tabId = nextTabId;
  mediaStream = await navigator.mediaDevices.getUserMedia({
    audio: {
      mandatory: {
        chromeMediaSource: "tab",
        chromeMediaSourceId: streamId,
      },
    },
    video: false,
  });

  audioContext = new AudioContext();
  await audioContext.audioWorklet.addModule("audio-worklet.js");
  const source = audioContext.createMediaStreamSource(mediaStream);
  workletNode = new AudioWorkletNode(audioContext, "meetcc-pcm");
  source.connect(workletNode);
  workletNode.connect(audioContext.destination);

  socket = new WebSocket(`ws://127.0.0.1:${port}/v1/stream`);
  socket.binaryType = "arraybuffer";
  socket.addEventListener("message", (event) => {
    chrome.runtime.sendMessage({
      type: "caption",
      tabId,
      payload: JSON.parse(event.data),
    });
  });

  workletNode.port.onmessage = (event) => {
    if (socket && socket.readyState === WebSocket.OPEN) {
      socket.send(event.data);
    }
  };
}

function stop() {
  if (workletNode) {
    workletNode.port.postMessage({ type: "stop" });
    workletNode.disconnect();
    workletNode = null;
  }
  if (mediaStream) {
    mediaStream.getTracks().forEach((track) => track.stop());
    mediaStream = null;
  }
  if (audioContext) {
    audioContext.close();
    audioContext = null;
  }
  if (socket) {
    if (socket.readyState === WebSocket.OPEN) {
      socket.send(JSON.stringify({ type: "finish" }));
    }
    socket.close();
    socket = null;
  }
}
