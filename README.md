# Chuanr
A Serial Port Utility
=======
# Chuanr — Windows Serial Port Tool

Native Windows serial utility built with **GPUI** + **gpui-component** and the Rust [`serialport`](https://crates.io/crates/serialport) crate. UI follows the Fluent 2–style layout in `DESIGN.md` and `ux-preview.html`.

## Features

- **Top toolbar:** port, refresh, editable baud presets, data / parity / stop / flow, connect with status dot, collapsible Quick Send, About (ⓘ)
- **Log panel:** Text / HEX, **UTF-8 / GBK**, timestamp, auto-scroll, show TX, keyword highlights (rules, `Aa` case match, colors), font +/−, clear, save, optional **Auto Log** to `./logs/`
- **Quick Send:** view-first rows (Send / edit / remove), expand to edit name and payload, per-item HEX
- **Send composer:** HEX send, EOL, loop interval, multi-line input, Send (`Ctrl+Enter`)
- **Status bar:** connection dot, port summary, status message
- Background serial I/O thread with event polling

## Requirements

- Rust toolchain (stable)
- Windows 10/11 (COM ports)

## Configuration

Settings are stored in **`chuanr.toml`** next to `chuanr.exe` (for `cargo run`, that is `target/debug/` or `target/release/`). If the file is missing, Chuanr **creates it** with defaults on first start. Invalid TOML is replaced; **out-of-range values are clamped or reset** and written back so a hand-edited file cannot crash the app. UI changes are saved on exit; `[log]` limits apply after **restart**.

Log buffer (`[log]` section) defaults: `max_lines = 864000` (24 h @ 10 lines/s), `max_memory_mb = 500`, `max_render_lines = 10000` (UI paint window).

```toml
[log]
max_lines = 864000
max_memory_mb = 500
max_render_lines = 10000
```

## Run

```bash
cargo run
```

Release:

```bash
cargo run --release
```

## Layout

```
src/
  main.rs           # GPUI entry, Fluent theme, window size
  app.rs            # ChuanrApp UI
  util.rs           # Encoding, EOL, hex, highlights
  serial/           # SerialWorker + SerialConfig
DESIGN.md           # Design tokens and IA
ux-preview.html     # Interactive UX reference
```

Legacy Tauri/WebView UI remains under `src-tauri/` and `ui/` for reference; the GPUI app is the primary target.
