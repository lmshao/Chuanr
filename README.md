<p align="center">
  <img src="assets/logo.png" alt="Chuanr" width="96" height="96">
</p>

<p align="center">
  <strong>Chuanr | 串儿</strong>
</p>

<p align="center">
  A lightweight serial port utility for Windows<br/>
  <sub>Open a COM port, watch the stream, and send commands — everything stays on your machine</sub>
</p>
<p align="center">
  <img src="assets/main.png" alt="Chuanr main window" width="720">
</p>


<p align="center">
  <a href="https://github.com/lmshao/Chuanr">GitHub</a>
</p>

## Features

- **Connection bar** — port list with refresh, editable baud rate, data / parity / stop / flow, connect with status dot, Quick Send panel, About
- **Serial log** — Text or HEX view, UTF-8 or GBK, timestamps, auto-scroll, show TX, keyword highlights, font size, clear, save, optional **Auto Log** to `./logs/`
- **Quick Send** — saved payloads with one-click send and in-panel edit
- **Send composer** — HEX mode, EOL presets, timed loop, multi-line input, **Ctrl+Enter** to send
- **Buffered logging** — large in-memory capture with a capped on-screen render window; limits configurable in `chuanr.toml`
- **Native UI** — Rust + [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui) / [gpui-component](https://github.com/longbridge/gpui-component); serial I/O on a background thread

## Download

Get pre-built builds from **[Releases](https://github.com/lmshao/Chuanr/releases)**:

| Channel | |
|---|---|
| **Portable** (recommended) | `Chuanr-*-x64.zip` — unzip and run `chuanr.exe` |

> Builds are not code-signed, so the first run may trigger SmartScreen (“More info” → “Run anyway”).

Prefer to compile yourself? See [Build from source](#build-from-source).

## Requirements

Windows 10 or later (x64), a COM port or USB-serial adapter, and [Rust](https://rustup.rs/) (stable) if you build yourself.

## Build from source

```powershell
cargo run
cargo run --release
```

The executable and its settings file land under `target\debug\` or `target\release\`.

## Where files live

| What | Where |
|---|---|
| Settings (`chuanr.toml`) | Next to `chuanr.exe` (created with defaults on first run) |
| Auto Log files | `./logs/` relative to the working directory when **Auto Log** is on |

If `chuanr.toml` is missing, corrupt, or out of range, Chuanr recreates or normalizes it so a bad edit cannot crash startup. UI changes are saved when you exit.

Example serial settings (also persisted in `chuanr.toml`):

```toml
[serial]
port = "COM3"
baud = 115200
data_bits = 8
parity = "none"
stop_bits = 1
flow_control = "none"
```

`parity` is `none`, `even`, or `odd`; `flow_control` is `none`, `software`, or `hardware`. You can also change these from the toolbar without editing the file.

## License

[MIT](LICENSE) © 2026 SHAO Liming