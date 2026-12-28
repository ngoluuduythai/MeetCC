# MeetCC

MeetCC is an open-source desktop daemon that detects active meetings, records audio, produces real-time closed captions with [TinyASR](https://github.com/dkaraush/tinyasr), and runs user-defined post-caption LLM actions (summaries, notes, custom tasks). A local WebSocket/HTTP API and a Manifest V3 browser extension overlay live transcripts on any video.

Licensed **GPL-3.0-or-later** so the project stays compatible with TinyASR.

## Architecture

```
                  ┌──────────────┐     ┌─────────────┐
  meeting apps ─► │   detector   │────►│    app      │◄── CLI / terminal CC
  (Zoom, Meet…)   │ state machine│     │ daemon+API  │
                  └──────────────┘     └──────┬──────┘
                                              │
                  ┌──────────────┐     ┌──────▼──────┐     ┌──────────┐
  microphone ───► │    audio     │────►│     asr     │────►│ captions │
                  │ cpal / WAV   │     │ TinyASR/mock│     └────┬─────┘
                  └──────────────┘     └─────────────┘          │
                                                                ▼
                  ┌──────────────┐     ┌─────────────┐     ┌──────────┐
  actions.toml ─► │   actions    │────►│     llm     │     │ notes.md │
                  └──────────────┘     │ ChatGPT/…   │     └──────────┘
                                       └─────────────┘
  browser tab ──► extension/ ── ws://127.0.0.1:17890/v1/stream ──► daemon
```

Workspace crates (BeautifulRust layout):

| Crate | Role |
| --- | --- |
| `meetcc-core` | Newtypes, transcript events, `config.toml` schema |
| `meetcc-detector` | Debounced meeting state machine + Linux/macOS/Windows probes |
| `meetcc-audio` | `cpal` capture, 16 kHz resampler, WAV writer, mock source |
| `meetcc-asr` | `Transcriber` trait, TinyASR streaming, model cache, mock |
| `meetcc-llm` | ChatGPT OAuth, OpenAI, Ollama-compatible, Claude API/CLI, mock |
| `meetcc-actions` | `actions.toml` engine |
| `meetcc` | Daemon, CLI, local API |
| `meetcc-gui` | Native desktop GUI (`eframe` / `egui`) |

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the detection timers, consent flow, and streaming protocol.

## Setup

Requirements: Rust 1.85+, a C toolchain, and (on Linux) ALSA/Pulse development packages. The desktop GUI also needs X11/Wayland, OpenGL, and GTK development packages for native file dialogs.

```bash
# Debian/Ubuntu
sudo apt-get install -y libasound2-dev libpulse-dev pkg-config \
  libxkbcommon-dev libwayland-dev libxcursor-dev libxi-dev libxrandr-dev \
  libgl1-mesa-dev libegl1-mesa-dev libgtk-3-dev

cargo build --release
./target/release/meetcc init
```

The desktop app, daemon, and live caption commands download the configured TinyASR family (`en-ru-uk` by default) on first run when the cache is empty.

`meetcc init` writes:

- `~/.config/meetcc/config.toml` (Linux; platform config dir elsewhere)
- `~/.config/meetcc/actions.toml`

### Model download

TinyASR models live on HuggingFace at [TelegramMessenger/TinyASR](https://huggingface.co/TelegramMessenger/TinyASR). MeetCC downloads the selected family automatically when the app, daemon, or live captions start and the cache is empty. You can still prefetch a family:

```bash
meetcc models download --model en-ru-uk   # models/en-ru-uk.tzf.gz
meetcc models download --model vi         # models/vi.tzf.gz
```

The downloader also fetches `silero_vad.onnx.gz` and `tinylid.bin.gz`, then stores decompressed files in the MeetCC data directory.

## Usage

```bash
meetcc daemon                 # detect meetings, serve the local API
meetcc daemon --mock-asr      # same loop with the deterministic mock recognizer
meetcc live                   # terminal live captions from the microphone
meetcc detect                 # one detector poll
meetcc transcribe meeting.wav
meetcc smoke-test             # synthetic audio → CC → mock LLM → Markdown
cargo run -p meetcc-gui       # native desktop GUI
```

The desktop window shows detector status, a consent-first Start/Dismiss banner, live captions, post-CC actions, and a collapsible Settings panel for providers, TinyASR models, audio devices, and the notes folder. The CLI/daemon binary is unchanged.

Meeting detection is **consent-first**: the daemon prints `Meeting detected — start recording & CC?` and waits. Set `detector.auto_start = "automatic"` in `config.toml` to skip the prompt.

The local API listens on `127.0.0.1:17890` by default:

- `GET /health`
- `WS /v1/stream` — send 16 kHz mono `f32` little-endian frames (or i16 PCM); receive `partial` / `commit` / `eou` JSON
- `POST /v1/actions/run` — `{ "transcript": "...", "action": "summary" }`

## ChatGPT Sign-in (official OSS OAuth)

MeetCC implements [Sign in with ChatGPT for open-source apps](https://developers.openai.com/siwc/token-sharing-open-source/sign-in):

1. `meetcc auth chatgpt` opens the system browser.
2. First sign-in uses `client_id=dynamic_agent_client`, a persisted `ext_agent_host_id`, and `agent_name_hint=MeetCC`.
3. The loopback callback is `http://127.0.0.1:<port>/auth/callback`.
4. The issued `oaiapp_...` client id and tokens are stored under the credentials directory with `0600` permissions.
5. Inference uses `POST https://api.openai.com/v1/responses` with `store: false` and `stream: true`. Models are listed from `GET https://api.openai.com/v1/models`.

MeetCC never calls ChatGPT `backend-api` endpoints.

Set `"provider" = "chatgpt"` in `config.toml` after signing in.

## Claude

Anthropic does not allow third-party apps to offer Claude.ai subscription OAuth. MeetCC therefore supports:

- Official Messages API: export `ANTHROPIC_API_KEY` and set `"provider" = "claude"`.
- Local official CLI: install and sign in to `claude`, then set `"provider" = "claude_cli"`.

## Other LLM backends

- `"provider" = "openai"` with `OPENAI_API_KEY`
- `"provider" = "openai_compat"` for Ollama (`http://127.0.0.1:11434/v1`)
- `"provider" = "mock"` for tests

## `actions.toml`

```toml
[[actions]]
id = "summary"
trigger = "on_meeting_end"   # on_meeting_end | on_manual | on_keyword
prompt = """
Summarize this meeting.
App: {{app}}
Date: {{date}}
Duration: {{duration}}
Language: {{language}}

{{transcript}}
"""
output = "markdown"          # markdown | stdout | webhook
filename = "summary.md"
# provider = "chatgpt"       # optional override
# model = "gpt-4.1"
```

Default actions shipped by `meetcc init`: `summary`, `meeting_notes` (decisions + action items), and `tasks_json`.

```bash
meetcc actions run --action summary --transcript-file notes.txt --mock-llm
```

## Browser extension

1. `meetcc daemon`
2. Open `chrome://extensions`, enable Developer mode, **Load unpacked**, select `extension/`.
3. Open a video tab and click **Start captions**.

The extension captures tab audio, resamples to 16 kHz mono in an AudioWorklet, and streams PCM to `ws://127.0.0.1:17890/v1/stream`. See [extension/README.md](extension/README.md) for optional TinyASR WASM standalone mode (`dkaraush/tinyasr/web/`).

## Development

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo run -p meetcc -- smoke-test --dir /tmp/meetcc-smoke
```

CI uses the mock transcriber and mock LLM so tests do not download models.

## macOS Apple Silicon installer

On an Apple Silicon Mac (macOS 14+):

```bash
scripts/package-macos-arm64.sh          # version from Cargo.toml
scripts/package-macos-arm64.sh 0.1.0    # explicit version
```

The script builds `meetcc-gui` and `meetcc`, creates `dist/MeetCC.app` with `assets/AppIcon.icns`, ad-hoc signs it, and writes `dist/MeetCC-v<version>-macos-arm64.dmg` plus `dist/SHA256SUMS.txt`. Rebuild icons with `python3 scripts/generate-icons.py` after changing the logo renderer.

The GitHub Actions template lives at [docs/macos-release-workflow.yml](docs/macos-release-workflow.yml). Copy it to `.github/workflows/macos-release.yml` after the first push if the token used for that push does not include the `workflow` scope.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE). TinyASR and its models are GPL-3.0-or-later; distributing MeetCC with those models requires providing source under the same license.
