# MeetCC architecture

MeetCC is a Cargo workspace of small crates. Application crates use `anyhow` with `.context()`. Library crates expose typed `thiserror` enums that are `Send + Sync`. Shared Clippy lints follow BeautifulRust (`workspace.lints` + `clippy.toml`).

## Data flow

1. **Detector** polls the OS for a known meeting app that is capturing audio.
2. The **state machine** debounces the hit, optionally emits a consent prompt, then `MeetingEvent::Started`.
3. **Audio** captures the microphone (or a mock/synthetic source), downmixes to mono, resamples to 16 kHz `f32` in `[-1, 1]`, and writes a WAV.
4. Samples are chunked into 320 ms / 5120-sample buffers and pushed to a **Transcriber**.
5. TinyASR runs on a dedicated worker thread (`Session::push`). CPU work is kept off the async runtime; the daemon calls the transcriber from the capture loop / `spawn_blocking` boundary.
6. Caption events (`partial`, `commit`, `eou`) are broadcast to the terminal view, the WebSocket API, and the in-memory transcript.
7. On meeting end, **actions** render `actions.toml` templates and call an **LLM provider**.

## Domain types (`meetcc-core`)

- `SessionId`, `SampleRateHz`, `MeetingAppId`, `Pid`, `DurationMs`, `LanguageCode`
- `TranscriptEvent::{Partial, Commit, EndOfUtterance, Language}`
- `AutoStartMode::{Prompt, Automatic}` — no bool flags for consent

## Meeting detection

The state machine is platform-independent and unit-tested on Linux with `FakeClock`.

| Timer / rule | Default | Purpose |
| --- | --- | --- |
| Poll interval | 1 s | How often backends are sampled |
| Debounce | 1.5 s | Ignore brief audio-session blips |
| Grace | 8 s | Hold the meeting across short dropouts |
| Consecutive misses | 3 | Require repeated negative polls before `Ended` |
| System Settings frontmost | pause | Do not end a meeting while the user is in OS settings |

Known apps: Zoom, Microsoft Teams, Chrome, Brave, Safari, Edge, Firefox, Arc, Webex, Slack, Discord, Skype, FaceTime. `AppCatalog::add_custom_meeting_app` extends the list.

Consent-first: after debounce the machine emits `MeetingEvent::Prompt` unless `auto_start = automatic`.

### Linux

`LinuxProbe` runs `pw-dump` and falls back to `pactl list source-outputs`. Parsers (`parse_pw_dump`, `parse_pactl_source_outputs`) are pure functions with fixture tests.

### macOS

- Unified-log streaming (`log stream`) for `com.apple.coreaudio`, `com.apple.AVFAudio`, `com.apple.coremedia`, and `com.apple.avfoundation` runs on a **background thread**, not the main thread (AppFlowy #8801).
- Log-line regexes live in `macos_parse.rs` and are tested on Linux.
- Frontmost-app fallback uses System Events.
- CoreAudio input activity is an additional signal.

### Windows

WASAPI `IMMDeviceEnumerator` → default capture endpoint → `IAudioSessionManager2` → `IAudioSessionControl2::GetProcessId`, then process image-name lookup. Image-name matching is tested on Linux via `windows_parse`.

## ASR

`Transcriber` is mockable. `MockTranscriber` emits a deterministic partial, commit, and eou after fixed sample counts.

`LiveTinyAsr` loads:

- family model (`en-ru-uk.tzf`, `vi.tzf`, …)
- `silero_vad.onnx`
- `tinylid.bin` for language ID when `auto_language` is set

If those files are missing, the desktop app, daemon, and live caption path download the selected family from HuggingFace before recognition starts.

Streaming uses `Session::push` / `finish`. After recording, `Transcription` can run a second full-context pass.

## LLM and OAuth

ChatGPT:

- PKCE S256, loopback `http://127.0.0.1:<port>/auth/callback`
- First registration: `dynamic_agent_client` + `ext_agent_host_id` + `agent_name_hint`
- Persist issued `oaiapp_...` client id
- Token exchange/refresh at `https://auth.openai.com/api/accounts/oauth/token` with no client secret
- ID token checked against OpenAI JWKS (issuer, audience, nonce, expiry)
- Responses API only; no `backend-api`

Claude: Messages API or local `claude` CLI. No Claude.ai OAuth.

## Local API

`axum` binds loopback. The browser extension and any overlay connect to `/v1/stream`. Binary frames are little-endian `f32` (preferred) or i16 PCM. `POST /v1/actions/run` executes configured actions on a transcript.

## Desktop GUI (`meetcc-gui`)

The native window is a separate binary so the CLI/daemon stays intact. Layout follows a single-window `eframe` app:

- `theme.rs` owns the dark slate palette and 4 px control radius.
- `model.rs` holds UI state, validation, and caption formatting. These functions are unit-tested without a display server.
- `worker.rs` runs detection, recording, TinyASR, the local API, and post-CC actions on a background thread. The UI talks to it over `std::sync::mpsc` channels.
- `main.rs` is the `eframe::App` and never blocks on ASR, OAuth, or LLM calls.

Consent stays first: a detected meeting shows Start / Dismiss. Manual Start / Stop Recording is always available. The worker also serves `ws://127.0.0.1:17890/v1/stream` for the browser extension.

## Testing

- Unit tests live in modules; detector/app integration tests live in `tests/`.
- Clock, audio source, transcriber, command runner, and LLM provider are traits with fakes.
- `meetcc-gui` tests cover `model.rs` state transitions and `worker.rs` event handling with a scripted probe and mock ASR. They do not open a window.
- `meetcc smoke-test` is the end-to-end path used before release.

## macOS packaging

`scripts/package-macos-arm64.sh` builds the GUI and CLI for Apple Silicon, wraps them in `MeetCC.app` (`CFBundleIdentifier=com.github.ngoluuduythai.meetcc`, `CFBundleIconFile=AppIcon`, microphone usage string for local TinyASR captions), ad-hoc signs the bundle, and writes a UDZO `.dmg`. The matching GitHub Actions template is `docs/macos-release-workflow.yml`.
