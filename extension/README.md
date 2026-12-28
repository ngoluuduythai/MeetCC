# MeetCC browser extension

Manifest V3 extension that captures audio from the active tab, streams 16 kHz mono PCM to the local MeetCC daemon, and draws live captions over `<video>` elements.

## Install (Chrome / Brave / Edge)

1. Start the daemon: `meetcc daemon --mock-asr` (or `meetcc daemon`; missing TinyASR models download automatically).
2. Open `chrome://extensions`.
3. Enable **Developer mode**.
4. **Load unpacked** and select this `extension/` directory.
5. Confirm the MeetCC caption-bubble icon appears on the extensions page and toolbar.
6. Open a tab with a video, click the MeetCC icon, then **Start captions**.

The overlay is injected by `content.js`. Captions arrive on `ws://127.0.0.1:17890/v1/stream`.

## Standalone WASM mode

The extension currently sends PCM to the Rust daemon, which runs TinyASR natively. To run recognition in the browser instead:

1. Build TinyASR's web package from [dkaraush/tinyasr/web](https://github.com/dkaraush/tinyasr/tree/main/web).
2. Copy the generated WASM/JS artifacts into `extension/vendor/tinyasr/`.
3. In `offscreen.js`, replace the WebSocket send path with TinyASR's `Session.push` and forward the resulting `partial` / `commit` / `eou` JSON to `content.js`.

Keep the same event schema so the overlay does not change.
