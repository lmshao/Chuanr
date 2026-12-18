use std::fs::{create_dir_all, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use gpui::{
    anchored, canvas, deferred, div, img, point, prelude::FluentBuilder as _, px, rgb, App,
    AppContext, Bounds, Context, Corner, Entity, Focusable, Image, ImageFormat, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Pixels, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Task, Timer, Window,
};
use gpui_component::{
    button::{Button, ButtonCustomVariant, ButtonVariants},
    h_flex, input::Input, input::InputEvent, input::InputState, scroll::{Scrollbar, ScrollbarShow, ScrollbarState},
    v_flex, ActiveTheme, Icon, IconName, Sizable, Size,
};

use crate::serial::config::{
    DataBits, FlowControl, Parity, StopBits, SerialConfig, COMMON_BAUD_RATES,
};
use crate::settings::{
    ChuanrSettings, DisplayToml, HighlightSection, LogSection, QuickSendSection, SerialSection,
    SettingsLoad,
    UiSection,
};
use crate::settings::{self, EncodingToml, EolToml};
use crate::serial::worker::{SerialWorker, WorkerEvent};
use crate::util::{
    bytes_to_hex, bytes_to_text, flush_rx_pending, highlight_segments, now_stamp, parse_hex_payload,
    take_complete_lines, text_to_bytes, EolMode, HlColor, HlRule, TextEncoding,
    LOG_FONT_MAX, LOG_FONT_MIN,
};

const C_ACCENT: u32 = 0x0f6cbd;
const C_SOFT: u32 = 0xebf3fc;
const C_CANVAS: u32 = 0xf3f3f3;
const C_HAIR: u32 = 0xe1e1e1;
const C_CTRL: u32 = 0xc8c8c8;
const C_SEC: u32 = 0x605e5c;
const C_OK: u32 = 0x107c10;
const C_ERR: u32 = 0xc50f1f;
const C_PRI: u32 = 0x1f1f1f;
const C_SUB: u32 = 0xf9f9f9;
const C_DIS: u32 = 0xa19f9d;
/// Fixed toolbar width for Connect / Connecting… / Disconnect (scheme B).
const CONN_BTN_WIDTH_PX: f32 = 124.;
/// Send composer (scheme B): compact single-line input and primary Send control.
const SEND_BTN_W_PX: f32 = 72.;
const SEND_BTN_H_PX: f32 = 32.;
pub const APP_WINDOW_TITLE: &str = "Chuanr — Serial Port Tool";
pub const APP_SUBTITLE: &str = "Serial Port Tool";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const BUILD_DATE: &str = env!("CHUANR_BUILD_DATE");
const GITHUB_REPO_URL: &str = "https://github.com/lmshao/Chuanr";

fn about_logo_image() -> Arc<Image> {
    static LOGO: OnceLock<Arc<Image>> = OnceLock::new();
    LOGO.get_or_init(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!("../assets/logo.png").to_vec(),
        ))
    })
    .clone()
}
/// Serial log text only (matches common Windows Terminal Consolas profile).
const LOG_FONT_FAMILY: &str = "Consolas";

fn write_log_to_path(path: &Path, contents: &str) -> Result<(), String> {
    std::fs::write(path, contents).map_err(|e| e.to_string())
}

fn log_port_slug(port_name: &str) -> String {
    let port = port_name.replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_");
    if port.is_empty() {
        "noport".into()
    } else {
        port
    }
}

fn log_timestamp_stamp() -> String {
    chrono::Local::now().format("%Y%m%d_%H%M%S").to_string()
}

fn auto_log_file_path(port_name: &str) -> PathBuf {
    PathBuf::from(format!(
        "./logs/chuanr_{}_{}.log",
        log_port_slug(port_name),
        log_timestamp_stamp()
    ))
}

fn manual_save_default_filename(port_name: &str) -> String {
    format!(
        "chuanr_{}_{}.txt",
        log_port_slug(port_name),
        log_timestamp_stamp()
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DisplayMode {
    Text,
    Hex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpenDropdown {
    Port,
    Baud,
    DataBits,
    Parity,
    StopBits,
    Flow,
    Eol,
}

impl OpenDropdown {
    const COUNT: usize = 7;

    fn index(self) -> usize {
        match self {
            Self::Port => 0,
            Self::Baud => 1,
            Self::DataBits => 2,
            Self::Parity => 3,
            Self::StopBits => 4,
            Self::Flow => 5,
            Self::Eol => 6,
        }
    }
}

#[derive(Debug, Clone)]
enum LogKind {
    Info(String),
    Rx(Vec<u8>),
    Tx(Vec<u8>),
}

#[derive(Debug, Clone)]
struct LogEntry {
    time: String,
    kind: LogKind,
}

/// Estimated heap for one stored log row (capacity-based; used for memory cap).
fn log_entry_bytes(entry: &LogEntry) -> usize {
    const OVERHEAD: usize = 64;
    OVERHEAD
        + entry.time.capacity()
        + match &entry.kind {
            LogKind::Info(s) => s.capacity(),
            LogKind::Rx(v) | LogKind::Tx(v) => v.capacity(),
        }
}

struct QuickSendItem {
    name_input: Entity<InputState>,
    hex: bool,
    payload_input: Entity<InputState>,
    editing: bool,
}

pub struct ChuanrApp {
    worker: SerialWorker,
    config: SerialConfig,
    ports: Vec<String>,
    connected: bool,
    connecting: bool,
    display_mode: DisplayMode,
    show_ts: bool,
    auto_scroll: bool,
    show_tx: bool,
    log_font_size: u32,
    log_lines: Vec<LogEntry>,
    /// Running estimate of `log_lines` heap (see `log_entry_bytes`).
    log_lines_bytes: usize,
    /// Buffer limits from `chuanr.toml` `[log]` (applied at startup).
    log_limits: LogSection,
    rx_pending: Vec<u8>,
    log_scroll: ScrollHandle,
    log_scrollbar_state: ScrollbarState,
    status_msg: String,
    send_hex: bool,
    eol: EolMode,
    loop_enabled: bool,
    loop_running: bool,
    send_input: Entity<InputState>,
    loop_ms_input: Entity<InputState>,
    baud_input: Entity<InputState>,
    quick_sends: Vec<QuickSendItem>,
    quick_panel_open: bool,
    open_dropdown: Option<OpenDropdown>,
    /// Per-field trigger bounds so switching dropdowns does not briefly reuse
    /// the previous field's anchor position.
    dropdown_bounds: [Bounds<Pixels>; OpenDropdown::COUNT],
    encoding: TextEncoding,
    hl_rules: Vec<HlRule>,
    hl_case_sensitive: bool,
    hl_bar_open: bool,
    hl_input: Entity<InputState>,
    hl_pick_color: HlColor,
    show_about: bool,
    auto_log: bool,
    auto_log_writer: Option<BufWriter<File>>,
    _poll_task: Task<()>,
    _loop_task: Task<()>,
    _settings_save: Task<()>,
}

impl ChuanrApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut worker = SerialWorker::new();
        worker.start();
        let ports = SerialWorker::list_ports();

        let (file_settings, settings_err) = match settings::load() {
            SettingsLoad::Missing => (ChuanrSettings::default(), None),
            SettingsLoad::Loaded(s) => (s, None),
            SettingsLoad::Recovered { settings, notice } => (settings, Some(notice)),
        };
        let mut config = file_settings.serial.to_serial_config();
        if config.port_name.is_empty() {
            if let Some(port) = ports.first() {
                config.port_name = port.clone();
            }
        }
        let ui = &file_settings.ui;
        let display_mode = if matches!(ui.display, DisplayToml::Hex) {
            DisplayMode::Hex
        } else {
            DisplayMode::Text
        };
        let encoding = ui.encoding();
        let eol = ui.eol();
        let hl_rules: Vec<HlRule> = file_settings
            .highlight
            .iter()
            .map(|h| h.to_hl_rule())
            .collect();

        let send_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Type to send… (Enter)")
        });
        let loop_ms_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(ui.loop_interval_ms.to_string(), window, cx);
            s
        });
        let baud_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("Baud");
            s.set_value(config.baud_rate.to_string(), window, cx);
            s
        });
        let hl_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Add keyword…")
        });
        let quick_sends: Vec<QuickSendItem> = file_settings
            .quick_send
            .iter()
            .map(|q| Self::new_quick_item(window, cx, &q.name, q.hex, &q.payload))
            .collect();

        let mut this = Self {
            worker,
            config,
            ports,
            connected: false,
            connecting: false,
            display_mode,
            show_ts: ui.show_timestamp,
            auto_scroll: ui.auto_scroll,
            show_tx: ui.show_tx,
            log_font_size: ui
                .log_font_size
                .clamp(LOG_FONT_MIN, LOG_FONT_MAX),
            log_lines: Vec::new(),
            log_lines_bytes: 0,
            log_limits: file_settings.log,
            rx_pending: Vec::new(),
            log_scroll: ScrollHandle::new(),
            log_scrollbar_state: ScrollbarState::default(),
            status_msg: String::new(),
            send_hex: ui.send_hex,
            loop_enabled: false,
            loop_running: false,
            send_input: send_input.clone(),
            loop_ms_input: loop_ms_input.clone(),
            baud_input: baud_input.clone(),
            quick_sends,
            quick_panel_open: ui.quick_panel_open,
            open_dropdown: None,
            dropdown_bounds: [Bounds::default(); OpenDropdown::COUNT],
            encoding,
            hl_rules,
            hl_case_sensitive: ui.highlight_case_sensitive,
            hl_bar_open: false,
            hl_input: hl_input.clone(),
            hl_pick_color: HlColor::Red,
            show_about: false,
            eol,
            auto_log: ui.auto_log,
            auto_log_writer: None,
            _poll_task: Task::ready(()),
            _loop_task: Task::ready(()),
            _settings_save: Task::ready(()),
        };

        this.refresh_ports_silent();
        if ui.auto_log {
            this.open_auto_log();
        }
        if let Some(msg) = settings_err {
            this.status_msg = msg;
        }
        this.push_info("Ready — select a COM port and click Connect");

        cx.subscribe(&send_input, |this, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.send_draft(cx);
            }
        })
        .detach();

        cx.subscribe(&baud_input, |this, _, event, cx| {
            match event {
                InputEvent::PressEnter { .. } | InputEvent::Blur => {
                    if this.apply_baud_input(cx) {
                        this.request_settings_save(cx);
                    }
                }
                _ => {}
            }
        })
        .detach();

        cx.subscribe(&hl_input, |this, input, event, cx| {
            if let InputEvent::PressEnter { secondary: false, .. } = event {
                let word = input.read(cx).value().trim().to_string();
                if !word.is_empty() {
                    this.hl_rules.push(HlRule {
                        word,
                        color: this.hl_pick_color,
                        enabled: true,
                    });
                    cx.notify();
                    this.request_settings_save(cx);
                }
            }
        })
        .detach();

        cx.subscribe(&loop_ms_input, |this, _, event, cx| {
            if matches!(
                event,
                InputEvent::PressEnter { .. } | InputEvent::Blur
            ) {
                this.request_settings_save(cx);
            }
        })
        .detach();

        this._poll_task = cx.spawn(async move |weak, cx| {
            loop {
                Timer::after(Duration::from_millis(16)).await;
                let _ = weak.update(cx, |this, cx| {
                    this.poll_worker(cx);
                });
            }
        });

        cx.on_app_quit(|this, cx| {
            let _ = this.persist_settings(cx);
            async {}
        })
        .detach();

        this
    }

    fn build_settings(&self, cx: &Context<Self>) -> ChuanrSettings {
        ChuanrSettings {
            serial: SerialSection::from_serial_config(&self.config),
            ui: UiSection {
                encoding: match self.encoding {
                    TextEncoding::Utf8 => EncodingToml::Utf8,
                    TextEncoding::Gbk => EncodingToml::Gbk,
                },
                display: match self.display_mode {
                    DisplayMode::Text => DisplayToml::Text,
                    DisplayMode::Hex => DisplayToml::Hex,
                },
                show_timestamp: self.show_ts,
                show_tx: self.show_tx,
                auto_scroll: self.auto_scroll,
                log_font_size: self.log_font_size,
                quick_panel_open: self.quick_panel_open,
                send_hex: self.send_hex,
                eol: match self.eol {
                    EolMode::None => EolToml::None,
                    EolMode::Lf => EolToml::Lf,
                    EolMode::Cr => EolToml::Cr,
                    EolMode::Crlf => EolToml::Crlf,
                },
                loop_interval_ms: self.loop_interval_ms(cx),
                auto_log: self.auto_log,
                highlight_case_sensitive: self.hl_case_sensitive,
            },
            quick_send: self
                .quick_sends
                .iter()
                .map(|q| QuickSendSection {
                    name: q.name_input.read(cx).value().to_string(),
                    hex: q.hex,
                    payload: q.payload_input.read(cx).value().to_string(),
                })
                .collect(),
            highlight: self
                .hl_rules
                .iter()
                .map(HighlightSection::from_rule)
                .collect(),
            log: self.log_limits.clone(),
        }
    }

    fn persist_settings(&self, cx: &Context<Self>) -> Result<(), String> {
        settings::save(&self.build_settings(cx))
    }

    fn request_settings_save(&mut self, cx: &mut Context<Self>) {
        self._settings_save = cx.spawn(async move |weak, cx| {
            Timer::after(Duration::from_millis(400)).await;
            let _ = weak.update(cx, |app, cx| {
                let _ = app.persist_settings(cx);
            });
        });
    }

    fn new_quick_item(
        window: &mut Window,
        cx: &mut Context<Self>,
        name: &str,
        hex: bool,
        payload: &str,
    ) -> QuickSendItem {
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("Name"));
        name_input.update(cx, |s, cx| s.set_value(name.to_string(), window, cx));
        let payload_input = cx.new(|cx| {
            InputState::new(window, cx)
                .multi_line()
                .rows(2)
                .placeholder("Payload")
        });
        payload_input.update(cx, |s, cx| s.set_value(payload.to_string(), window, cx));
        QuickSendItem {
            name_input,
            hex,
            payload_input,
            editing: false,
        }
    }

    fn hl_active_count(&self) -> usize {
        self.hl_rules.iter().filter(|r| r.enabled).count()
    }

    fn port_status_summary(&self) -> String {
        let frame = if self.config.port_name.is_empty() {
            "No port".to_string()
        } else {
            format!(
                "{} · {} {}{}{}",
                self.config.port_name,
                self.config.baud_rate,
                self.config.data_bits.label(),
                self.config.parity.short(),
                self.config.stop_bits.label(),
            )
        };
        let conn = if self.connecting {
            "Connecting…"
        } else if self.connected {
            "Connected"
        } else {
            "Disconnected"
        };
        format!("{frame} · {conn}")
    }

    fn close_auto_log(&mut self) {
        if let Some(mut writer) = self.auto_log_writer.take() {
            let _ = writer.flush();
        }
    }

    fn open_auto_log(&mut self) {
        self.close_auto_log();
        if !self.auto_log {
            return;
        }
        if create_dir_all("./logs").is_err() {
            self.status_msg = "Failed to create ./logs".into();
            return;
        }
        let path = auto_log_file_path(&self.config.port_name);
        match OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            Ok(file) => {
                self.auto_log_writer = Some(BufWriter::new(file));
                self.status_msg = format!("Auto Log: {}", path.display());
            }
            Err(err) => self.status_msg = format!("Auto Log failed: {err}"),
        }
    }

    fn write_auto_log_line(&mut self, line: &str) {
        if let Some(writer) = &mut self.auto_log_writer {
            let _ = writeln!(writer, "{line}");
            let _ = writer.flush();
        }
    }

    fn maybe_auto_log_entry(&mut self, entry: &LogEntry) {
        if self.auto_log {
            let line = self.format_entry(entry);
            self.write_auto_log_line(&line);
        }
    }

    fn toggle_auto_log(&mut self, cx: &mut Context<Self>) {
        self.auto_log = !self.auto_log;
        if self.auto_log {
            self.open_auto_log();
        } else {
            self.close_auto_log();
            self.status_msg = "Auto Log off".into();
        }
        cx.notify();
        self.request_settings_save(cx);
    }

    fn add_hl_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let word = self.hl_input.read(cx).value().trim().to_string();
        if word.is_empty() {
            return;
        }
        self.hl_rules.push(HlRule {
            word,
            color: self.hl_pick_color,
            enabled: true,
        });
        self.hl_input.update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }

    fn poll_worker(&mut self, cx: &mut Context<Self>) {
        let events = self.worker.poll_events();
        if events.is_empty() {
            return;
        }
        for ev in events {
            match ev {
                WorkerEvent::Opened => {
                    self.connecting = false;
                    self.connected = true;
                    self.status_msg = format!("Connected — {}", self.config.summary());
                    self.push_info("Port opened");
                    if self.auto_log {
                        self.open_auto_log();
                    }
                }
                WorkerEvent::Closed => {
                    self.connecting = false;
                    self.connected = false;
                    self.stop_loop_internal();
                    self.close_auto_log();
                    self.status_msg = "Disconnected".into();
                }
                WorkerEvent::Data(bytes) => self.on_rx_bytes(&bytes),
                WorkerEvent::Written => {}
                WorkerEvent::Error(message) => {
                    self.connecting = false;
                    if message == "Not connected" {
                        self.connected = false;
                    }
                    self.status_msg = message.clone();
                    self.push_info(&message);
                }
            }
        }
        if self.auto_scroll {
            self.log_scroll.scroll_to_bottom();
        }
        cx.notify();
    }

    fn on_rx_bytes(&mut self, bytes: &[u8]) {
        self.rx_pending.extend_from_slice(bytes);
        let lines = take_complete_lines(&mut self.rx_pending);
        for line in lines {
            if !line.is_empty() {
                let entry = LogEntry {
                    time: now_stamp(),
                    kind: LogKind::Rx(line),
                };
                self.append_log_entry(entry);
            }
        }
    }

    fn push_info(&mut self, note: &str) {
        let entry = LogEntry {
            time: now_stamp(),
            kind: LogKind::Info(note.to_string()),
        };
        self.append_log_entry(entry);
    }

    fn append_log_entry(&mut self, entry: LogEntry) {
        self.log_lines_bytes += log_entry_bytes(&entry);
        self.maybe_auto_log_entry(&entry);
        self.log_lines.push(entry);
        self.trim_log_lines();
    }

    /// Drop oldest entries when over line count or memory budget.
    fn trim_log_lines(&mut self) {
        let max_lines = self.log_limits.max_lines;
        let max_memory = self.log_limits.max_memory_bytes();
        let len = self.log_lines.len();
        if len > max_lines {
            let drop_n = len - max_lines;
            self.log_lines_bytes = self
                .log_lines_bytes
                .saturating_sub(
                    self.log_lines[..drop_n]
                        .iter()
                        .map(log_entry_bytes)
                        .sum::<usize>(),
                );
            self.log_lines.drain(0..drop_n);
        }

        if self.log_lines_bytes <= max_memory {
            return;
        }

        let mut drop_n = 0usize;
        let mut mem = self.log_lines_bytes;
        while drop_n < self.log_lines.len() && mem > max_memory {
            mem = mem.saturating_sub(log_entry_bytes(&self.log_lines[drop_n]));
            drop_n += 1;
        }
        if drop_n > 0 {
            self.log_lines.drain(0..drop_n);
            self.log_lines_bytes = mem;
        }
    }

    fn push_tx(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let entry = LogEntry {
            time: now_stamp(),
            kind: LogKind::Tx(bytes.to_vec()),
        };
        if self.show_tx {
            self.append_log_entry(entry);
        } else {
            self.maybe_auto_log_entry(&entry);
        }
    }

    fn format_entry(&self, entry: &LogEntry) -> String {
        let ts = if self.show_ts {
            format!("[{}] ", entry.time)
        } else {
            String::new()
        };
        match &entry.kind {
            LogKind::Info(note) => format!("{ts}— {note} —"),
            LogKind::Rx(bytes) | LogKind::Tx(bytes) => {
                let tag = match entry.kind {
                    LogKind::Rx(_) => "RX",
                    LogKind::Tx(_) => "TX",
                    LogKind::Info(_) => unreachable!(),
                };
                let body = if matches!(self.display_mode, DisplayMode::Hex) {
                    bytes_to_hex(bytes)
                } else {
                    bytes_to_text(bytes, self.encoding)
                };
                format!("{ts}{tag}: {body}")
            }
        }
    }

    fn save_log_text(&self) -> String {
        let mut lines: Vec<String> = self
            .log_lines
            .iter()
            .map(|e| self.format_entry(e))
            .collect();
        if !self.rx_pending.is_empty() {
            let body = if matches!(self.display_mode, DisplayMode::Hex) {
                bytes_to_hex(&self.rx_pending)
            } else {
                bytes_to_text(&self.rx_pending, self.encoding)
            };
            lines.push(format!("RX: {body}"));
        }
        lines.join("\n")
    }

    fn refresh_ports_silent(&mut self) {
        self.ports = SerialWorker::list_ports();
        if self.config.port_name.is_empty() {
            if let Some(p) = self.ports.first() {
                self.config.port_name = p.clone();
            }
        } else if !self.ports.contains(&self.config.port_name) {
            self.config.port_name = self.ports.first().cloned().unwrap_or_default();
        }
    }

    fn refresh_ports(&mut self, cx: &mut Context<Self>) {
        self.refresh_ports_silent();
        self.status_msg = format!("Found {} port(s)", self.ports.len());
        cx.notify();
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        if self.config.port_name.trim().is_empty() {
            self.status_msg = "Select a COM port first".into();
            cx.notify();
            return;
        }
        if !self.apply_baud_input(cx) {
            return;
        }
        self.connecting = true;
        self.status_msg = format!("Opening {}…", self.config.port_name);
        self.worker.open(self.config.clone());
        cx.notify();
    }

    /// Parse the baud combobox input into `config.baud_rate`. Returns false if invalid.
    fn apply_baud_input(&mut self, cx: &mut Context<Self>) -> bool {
        let text = self.baud_input.read(cx).value();
        match text.trim().parse::<u32>() {
            Ok(n) if (1..=12_000_000).contains(&n) => {
                self.config.baud_rate = n;
                self.status_msg = format!("Baud set to {n}");
                cx.notify();
                true
            }
            _ => {
                self.status_msg = "Invalid baud rate (1–12000000)".into();
                cx.notify();
                false
            }
        }
    }

    fn sync_baud_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.config.baud_rate.to_string();
        self.baud_input.update(cx, |s, cx| {
            if s.value().as_ref() != value.as_str() {
                s.set_value(value, window, cx);
            }
        });
    }

    fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.stop_loop_internal();
        self.close_auto_log();
        self.worker.close();
        cx.notify();
    }

    fn loop_interval_ms(&self, cx: &App) -> u64 {
        let text = self.loop_ms_input.read(cx).value();
        let n: u64 = text.trim().parse().unwrap_or(1000);
        n.max(10)
    }

    fn build_send_bytes(&self, payload: &str, hex: bool) -> Result<Vec<u8>, String> {
        let mut data = if hex {
            parse_hex_payload(payload)?
        } else {
            text_to_bytes(payload, self.encoding)
        };
        data.extend_from_slice(self.eol.bytes());
        if data.is_empty() {
            return Err("Nothing to send".into());
        }
        Ok(data)
    }

    fn send_draft(&mut self, cx: &mut Context<Self>) {
        if !self.connected {
            self.status_msg = "Not connected".into();
            cx.notify();
            return;
        }
        let payload = self.send_input.read(cx).value().to_string();
        match self.build_send_bytes(&payload, self.send_hex) {
            Ok(data) => {
                self.push_tx(&data);
                self.worker.write(data);
                if self.auto_scroll {
                    self.log_scroll.scroll_to_bottom();
                }
            }
            Err(err) => self.status_msg = err,
        }
        cx.notify();
    }

    fn send_quick(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.connected {
            self.status_msg = "Not connected".into();
            cx.notify();
            return;
        }
        let Some(item) = self.quick_sends.get(index) else {
            return;
        };
        let payload = item.payload_input.read(cx).value().to_string();
        let hex = item.hex;
        match self.build_send_bytes(&payload, hex) {
            Ok(data) => {
                self.push_tx(&data);
                self.worker.write(data);
                if self.auto_scroll {
                    self.log_scroll.scroll_to_bottom();
                }
            }
            Err(err) => self.status_msg = err,
        }
        cx.notify();
    }

    fn stop_loop_internal(&mut self) {
        self.loop_running = false;
        self._loop_task = Task::ready(());
    }

    fn toggle_loop(&mut self, cx: &mut Context<Self>) {
        if self.loop_running {
            self.stop_loop_internal();
            self.status_msg = "Loop stopped".into();
            cx.notify();
            return;
        }
        if !self.connected || !self.loop_enabled {
            return;
        }
        let ms = self.loop_interval_ms(cx);
        self.loop_running = true;
        self.status_msg = format!("Loop started ({ms} ms)");
        self.send_draft(cx);
        self._loop_task = cx.spawn(async move |weak, cx| {
            loop {
                Timer::after(Duration::from_millis(ms)).await;
                let keep = weak
                    .update(cx, |this, cx| {
                        if !this.loop_running || !this.connected {
                            this.loop_running = false;
                            false
                        } else {
                            this.send_draft(cx);
                            true
                        }
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        });
        cx.notify();
    }

    fn clear_log(&mut self, cx: &mut Context<Self>) {
        self.log_lines.clear();
        self.log_lines_bytes = 0;
        self.rx_pending.clear();
        cx.notify();
    }

    fn save_log(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let contents = self.save_log_text();
        let default_name = manual_save_default_filename(&self.config.port_name);
        let start_dir = Path::new("logs");
        let start_dir = if start_dir.is_dir() {
            start_dir
        } else {
            Path::new(".")
        };
        // GPUI opens IFileSaveDialog on the foreground executor (no App borrow during Show).
        // Blocking rfd/defer inside an update re-enters the Win32 pump and panics on App RefCell.
        let rx = cx.prompt_for_new_path(start_dir, Some(&default_name));
        self.status_msg = "Opening save dialog…".into();
        cx.notify();
        let weak = cx.weak_entity();
        cx.spawn(async move |_, cx| {
            let status_msg = match rx.await {
                Ok(Ok(Some(path))) => match write_log_to_path(&path, &contents) {
                    Ok(()) => format!("Log saved: {}", path.display()),
                    Err(err) => format!("Save failed: {err}"),
                },
                Ok(Ok(None)) => "Save cancelled".into(),
                Ok(Err(err)) => format!("Save failed: {err}"),
                Err(_) => "Save dialog error".into(),
            };
            let _ = weak.update(cx, |app, cx| {
                app.status_msg = status_msg;
                cx.notify();
            });
        })
        .detach();
    }

    fn add_quick_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quick_sends
            .push(Self::new_quick_item(window, cx, "New", false, ""));
        cx.notify();
        self.request_settings_save(cx);
    }

    fn remove_quick_send(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.quick_sends.len() {
            self.quick_sends.remove(index);
            cx.notify();
            self.request_settings_save(cx);
        }
    }

    fn close_dropdown(&mut self) {
        self.open_dropdown = None;
    }

    fn close_dropdown_on_mouse_down(this: Entity<Self>) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static {
        move |_, _, cx| {
            this.update(cx, |app, cx| {
                if app.open_dropdown.is_some() {
                    app.close_dropdown();
                    cx.notify();
                }
            });
        }
    }

    fn stop_dropdown_dismiss_propagation() -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static {
        |_, _, cx| cx.stop_propagation()
    }

    fn toggle_dropdown(&mut self, which: OpenDropdown, cx: &mut Context<Self>) {
        if self.open_dropdown == Some(which) {
            self.open_dropdown = None;
        } else {
            self.open_dropdown = Some(which);
        }
        cx.notify();
    }

    fn params_locked(&self) -> bool {
        self.connected || self.connecting
    }

    /// Fixed trigger width from the longest option label (plus chrome), so the
    /// toolbar does not jump when the selection changes.
    fn dropdown_width_for(options: &[(SharedString, bool)], min_chars: usize) -> gpui::Pixels {
        let max_len = options
            .iter()
            .map(|(label, _)| label.chars().count())
            .max()
            .unwrap_or(min_chars)
            .max(min_chars);
        // text_xs ≈ 12px; average Latin glyph ≈ 0.6em; chrome = pads + gap + chevron
        let text_w = max_len as f32 * 7.2;
        let chrome = 32.;
        px((text_w + chrome).ceil())
    }

    fn trigger_bounds(&self, field: OpenDropdown) -> Bounds<Pixels> {
        self.dropdown_bounds[field.index()]
    }

    fn set_trigger_bounds(&mut self, field: OpenDropdown, bounds: Bounds<Pixels>) -> bool {
        let slot = &mut self.dropdown_bounds[field.index()];
        if *slot != bounds {
            *slot = bounds;
            true
        } else {
            false
        }
    }

    fn render_dropdown_popup(
        &self,
        options: Vec<(SharedString, bool)>,
        field: OpenDropdown,
        menu_w: gpui::Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let this = cx.entity().clone();
        let anchor = self.trigger_bounds(field);
        let menu_w = anchor.size.width.max(menu_w);
        deferred(
            anchored()
                .snap_to_window_with_margin(px(8.))
                .anchor(Corner::TopLeft)
                .position(point(
                    anchor.origin.x,
                    anchor.origin.y + anchor.size.height + px(2.),
                ))
                .child(
                    v_flex()
                        .id(SharedString::from(format!("dropdown-popup-{field:?}")))
                        .occlude()
                        .on_mouse_down_out(Self::close_dropdown_on_mouse_down(this.clone()))
                        .on_mouse_down(
                            MouseButton::Left,
                            Self::stop_dropdown_dismiss_propagation(),
                        )
                        .w(menu_w)
                        .max_h(px(220.))
                        .overflow_scroll()
                        .bg(rgb(0xffffff))
                        .border_1()
                        .border_color(rgb(0x0f6cbd))
                        .rounded_md()
                        .shadow_md()
                        .py_1()
                        .children(options.into_iter().enumerate().map(|(i, (label, selected))| {
                            let this = this.clone();
                            div()
                                .id(SharedString::from(format!("opt-{field:?}-{i}")))
                                .px_2()
                                .py_1()
                                .mx_1()
                                .rounded_sm()
                                .text_xs()
                                .when(selected, |el| {
                                    el.bg(rgb(0xe8f4fc))
                                        .text_color(rgb(0x0f6cbd))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                })
                                .hover(|s| s.bg(rgb(0xe8f4fc)))
                                .cursor_pointer()
                                .child(label)
                                .on_click(move |_, window, cx| {
                                    this.update(cx, |app, cx| {
                                        app.apply_dropdown(field, i, window, cx);
                                        app.close_dropdown();
                                        cx.notify();
                                    });
                                    window.refresh();
                                })
                        })),
                ),
        )
        .with_priority(1)
    }

    fn apply_dropdown(
        &mut self,
        field: OpenDropdown,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match field {
            OpenDropdown::Port => {
                if let Some(p) = self.ports.get(index) {
                    self.config.port_name = p.clone();
                }
            }
            OpenDropdown::Baud => {
                if let Some(&b) = COMMON_BAUD_RATES.get(index) {
                    self.config.baud_rate = b;
                    self.sync_baud_input(window, cx);
                }
            }
            OpenDropdown::DataBits => {
                if let Some(v) = DataBits::ALL.get(index) {
                    self.config.data_bits = *v;
                }
            }
            OpenDropdown::Parity => {
                if let Some(v) = Parity::ALL.get(index) {
                    self.config.parity = *v;
                }
            }
            OpenDropdown::StopBits => {
                if let Some(v) = StopBits::ALL.get(index) {
                    self.config.stop_bits = *v;
                }
            }
            OpenDropdown::Flow => {
                if let Some(v) = FlowControl::ALL.get(index) {
                    self.config.flow_control = *v;
                }
            }
            OpenDropdown::Eol => {
                if let Some(v) = EolMode::ALL.get(index) {
                    self.eol = *v;
                }
            }
        }
        self.request_settings_save(cx);
    }

    fn render_param_dropdown(
        &self,
        id: impl Into<gpui::ElementId>,
        label: &str,
        value: SharedString,
        field: OpenDropdown,
        options: Vec<(SharedString, bool)>,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let open = self.open_dropdown == Some(field);
        let this = cx.entity().clone();
        let field_click = field;
        let field_bounds = field;
        // Port names vary; keep room for at least "COM30" / "Select…"
        let min_chars = match field {
            OpenDropdown::Port => 8,
            OpenDropdown::Baud => 7,
            // "None" needs a little extra room at text_xs (4 glyphs was clipping).
            OpenDropdown::Parity | OpenDropdown::Eol => 5,
            _ => 4,
        };
        let trigger_w = Self::dropdown_width_for(&options, min_chars);
        div()
            .relative()
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(0x605e5c))
                            .whitespace_nowrap()
                            .child(label.to_string()),
                    )
                    .child(
                        div()
                            .relative()
                            .child(
                                canvas(
                                    {
                                        let this = cx.entity().clone();
                                        move |bounds, _, cx| {
                                            this.update(cx, |app, cx| {
                                                // Always track this trigger so the next open
                                                // already has the correct anchor.
                                                if app.set_trigger_bounds(field_bounds, bounds)
                                                    && app.open_dropdown == Some(field_bounds)
                                                {
                                                    cx.notify();
                                                }
                                            });
                                        }
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .size_full(),
                            )
                            .child(
                                h_flex()
                                    .id(id)
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        Self::stop_dropdown_dismiss_propagation(),
                                    )
                                    .items_center()
                                    .justify_between()
                                    .gap_1()
                                    .w(trigger_w)
                                    .h(px(24.))
                                    .px_2()
                                    .rounded_sm()
                                    .border_1()
                                    .bg(if disabled {
                                        rgb(0xf5f5f5)
                                    } else if open {
                                        rgb(0xf0f7fc)
                                    } else {
                                        rgb(0xffffff)
                                    })
                                    .border_color(if open {
                                        rgb(0x0f6cbd)
                                    } else if disabled {
                                        rgb(0xe5e5e5)
                                    } else {
                                        rgb(0xc8c8c8)
                                    })
                                    .when(open, |el| el.shadow_sm())
                                    .when(!disabled, |el| {
                                        el.hover(|s| {
                                            s.border_color(rgb(0x0f6cbd)).bg(rgb(0xf8fbfe))
                                        })
                                        .cursor_pointer()
                                    })
                                    .text_xs()
                                    .text_color(if disabled {
                                        rgb(0xa19f9d)
                                    } else {
                                        rgb(0x1a1a1a)
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .child(value),
                                    )
                                    .child(
                                        Icon::new(if open {
                                            IconName::ChevronUp
                                        } else {
                                            IconName::ChevronDown
                                        })
                                        .with_size(Size::XSmall)
                                        .text_color(if open {
                                            rgb(0x0f6cbd)
                                        } else {
                                            rgb(0x605e5c)
                                        }),
                                    )
                                    .when(!disabled, |el| {
                                        el.on_click(move |_, _, cx| {
                                            this.update(cx, |app, cx| {
                                                if !app.params_locked()
                                                    || field_click == OpenDropdown::Eol
                                                {
                                                    app.toggle_dropdown(field_click, cx);
                                                }
                                            });
                                        })
                                    }),
                            ),
                    ),
            )
            .when(
                open && self.trigger_bounds(field).size.height > px(0.),
                |this| this.child(self.render_dropdown_popup(options, field, trigger_w, cx)),
            )
    }

    /// Editable baud field + preset dropdown (combobox). One value, no duplicate display.
    fn render_baud_combobox(
        &self,
        options: Vec<(SharedString, bool)>,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let field = OpenDropdown::Baud;
        let open = self.open_dropdown == Some(field);
        let this = cx.entity().clone();
        let baud_input = self.baud_input.clone();
        // Sized for typical 6-digit baud (e.g. 115200); longer values still editable.
        let trigger_w = px(78.);
        let menu_w = Self::dropdown_width_for(&options, 6).max(trigger_w);

        div()
            .relative()
            .on_mouse_down_out({
                let baud_input = baud_input.clone();
                move |_, window, cx| {
                    if baud_input.read(cx).focus_handle(cx).is_focused(window) {
                        window.blur();
                    }
                }
            })
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(0x605e5c))
                            .whitespace_nowrap()
                            .child("Baud"),
                    )
                    .child(
                        div()
                            .relative()
                            .child(
                                canvas(
                                    {
                                        let this = cx.entity().clone();
                                        move |bounds, _, cx| {
                                            this.update(cx, |app, cx| {
                                                if app.set_trigger_bounds(field, bounds)
                                                    && app.open_dropdown == Some(field)
                                                {
                                                    cx.notify();
                                                }
                                            });
                                        }
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .size_full(),
                            )
                            .child(
                                h_flex()
                                    .id("dd-baud")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        Self::stop_dropdown_dismiss_propagation(),
                                    )
                                    .items_center()
                                    .w(trigger_w)
                                    .h(px(24.))
                                    .rounded_sm()
                                    .border_1()
                                    .overflow_hidden()
                                    .bg(if disabled {
                                        rgb(0xf5f5f5)
                                    } else if open {
                                        rgb(0xf0f7fc)
                                    } else {
                                        rgb(0xffffff)
                                    })
                                    .border_color(if open {
                                        rgb(0x0f6cbd)
                                    } else if disabled {
                                        rgb(0xe5e5e5)
                                    } else {
                                        rgb(0xc8c8c8)
                                    })
                                    .when(open, |el| el.shadow_sm())
                                    .child(
                                        div().flex_1().min_w_0().h_full().overflow_hidden().child(
                                            Input::new(&self.baud_input)
                                                .w_full()
                                                .h_full()
                                                .with_size(Size::XSmall)
                                                .appearance(false)
                                                .text_xs()
                                                .pl(px(4.))
                                                .pr(px(2.))
                                                .disabled(disabled),
                                        ),
                                    )
                                    .child(
                                        div()
                                            .id("dd-baud-chevron")
                                            .flex_none()
                                            .w(px(18.))
                                            .h_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when(!disabled, |el| {
                                                el.hover(|s| s.bg(rgb(0xe8f4fc)))
                                                    .cursor_pointer()
                                                    .on_click({
                                                        let this = this.clone();
                                                        move |_, _, cx| {
                                                            this.update(cx, |app, cx| {
                                                                if !app.params_locked() {
                                                                    app.toggle_dropdown(
                                                                        OpenDropdown::Baud,
                                                                        cx,
                                                                    );
                                                                }
                                                            });
                                                        }
                                                    })
                                            })
                                            .child(
                                                Icon::new(if open {
                                                    IconName::ChevronUp
                                                } else {
                                                    IconName::ChevronDown
                                                })
                                                .with_size(Size::XSmall)
                                                .text_color(if open {
                                                    rgb(0x0f6cbd)
                                                } else {
                                                    rgb(0x605e5c)
                                                }),
                                            ),
                                    ),
                            ),
                    ),
            )
            .when(
                open && self.trigger_bounds(field).size.height > px(0.),
                |this| this.child(self.render_dropdown_popup(options, field, menu_w, cx)),
            )
    }

    fn quick_preview(payload: &str) -> String {
        let flat: String = payload.lines().collect::<Vec<_>>().join(" ");
        if flat.chars().count() > 48 {
            format!("{}…", flat.chars().take(48).collect::<String>())
        } else {
            flat
        }
    }

    fn render_highlighted_body(&self, text: &str) -> impl IntoElement {
        let segments = highlight_segments(text, &self.hl_rules, self.hl_case_sensitive);
        h_flex().flex_wrap().children(segments.into_iter().map(|(part, color)| {
            if let Some(c) = color {
                div()
                    .rounded_sm()
                    .px(px(3.))
                    .bg(rgb(c.bg()))
                    .text_color(rgb(c.fg()))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(part)
            } else {
                div().child(part)
            }
        }))
    }

    fn render_log_line(&self, entry: &LogEntry) -> impl IntoElement {
        let ts = if self.show_ts {
            format!("[{}]", entry.time)
        } else {
            String::new()
        };
        let (tag, tag_color, body): (SharedString, u32, String) = match &entry.kind {
            LogKind::Info(note) => (
                "SYS".into(),
                C_SEC,
                format!("— {note} —"),
            ),
            LogKind::Rx(bytes) => {
                let body = if matches!(self.display_mode, DisplayMode::Hex) {
                    bytes_to_hex(bytes)
                } else {
                    bytes_to_text(bytes, self.encoding)
                };
                ("RX".into(), C_OK, body)
            }
            LogKind::Tx(bytes) => {
                let body = if matches!(self.display_mode, DisplayMode::Hex) {
                    bytes_to_hex(bytes)
                } else {
                    bytes_to_text(bytes, self.encoding)
                };
                ("TX".into(), C_ACCENT, body)
            }
        };
        let highlight = matches!(self.display_mode, DisplayMode::Text)
            && !matches!(entry.kind, LogKind::Info(_));
        div()
            .w_full()
            .flex()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .flex_wrap()
                    .when(!ts.is_empty(), |row| {
                        row.child(
                            div()
                                .text_color(rgb(C_SEC))
                                .child(ts),
                        )
                    })
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(tag_color))
                            .min_w(px(28.))
                            .child(tag),
                    )
                    .when(highlight, |row| row.child(self.render_highlighted_body(&body)))
                    .when(!highlight, |row| row.child(div().child(body))),
            )
    }
}

impl Render for ChuanrApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().clone();
        let status_msg = self.status_msg.clone();
        let port_summary = self.port_status_summary();
        let params_locked = self.params_locked();
        let connected = self.connected;

        let selected_port = self.config.port_name.clone();
        let ports: Vec<String> = self.ports.clone();
        let selected_baud = self.config.baud_rate;
        let port_options: Vec<(SharedString, bool)> = if ports.is_empty() {
            vec![(SharedString::from("Select…"), true)]
        } else {
            ports
                .iter()
                .map(|p| (SharedString::from(p.clone()), p == &selected_port))
                .collect()
        };
        let baud_options: Vec<(SharedString, bool)> = COMMON_BAUD_RATES
            .iter()
            .map(|b| (SharedString::from(b.to_string()), *b == selected_baud))
            .collect();

        v_flex()
            .id("app-shell")
            .relative()
            .size_full()
            .bg(rgb(C_CANVAS))
            .text_color(cx.theme().foreground)
            .child(self.render_top_bar(
                this.clone(),
                port_options,
                baud_options,
                params_locked,
                cx,
            ))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(10.))
                    .p(px(10.))
                    .pb(px(8.))
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, Self::close_dropdown_on_mouse_down(this.clone()))
                    .child(self.render_log_panel(this.clone(), window, cx))
                    .when(self.quick_panel_open, |row| {
                        row.child(self.render_quick_panel(this.clone(), connected, window, cx))
                    }),
            )
            .child(self.render_send_composer(this.clone(), connected, cx))
            .child(self.render_status_bar(this.clone(), status_msg, port_summary))
            .when(self.show_about, |root| {
                root.child(self.render_about_modal(this.clone(), cx))
            })
    }
}

impl ChuanrApp {
    fn render_top_bar(
        &self,
        this: Entity<Self>,
        port_options: Vec<(SharedString, bool)>,
        baud_options: Vec<(SharedString, bool)>,
        params_locked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let connected = self.connected;
        let connecting = self.connecting;
        h_flex()
            .w_full()
            .h(px(42.))
            .items_center()
            .gap_2()
            .px_3()
            .bg(rgb(C_CANVAS))
            .border_b_1()
            .border_color(rgb(C_HAIR))
            .on_mouse_down(MouseButton::Left, Self::close_dropdown_on_mouse_down(this.clone()))
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .flex_1()
                    .overflow_hidden()
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(C_ACCENT))
                            .mr_1()
                            .child("Chuanr"),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .child(self.render_param_dropdown(
                                "dd-port",
                                "Port",
                                SharedString::from(if self.config.port_name.is_empty() {
                                    "Select…".into()
                                } else {
                                    self.config.port_name.clone()
                                }),
                                OpenDropdown::Port,
                                port_options,
                                params_locked,
                                cx,
                            ))
                            .child(
                                div()
                                    .id("refresh-ports")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .w(px(26.))
                                    .h(px(26.))
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(rgb(C_CTRL))
                                    .bg(rgb(0xffffff))
                                    .text_xs()
                                    .when(!params_locked, |el| {
                                        el.hover(|s| {
                                            s.bg(rgb(0xf0f0f0)).border_color(rgb(C_ACCENT))
                                        })
                                        .cursor_pointer()
                                        .on_click({
                                            let this = this.clone();
                                            move |_, _, cx| {
                                                this.update(cx, |app, cx| app.refresh_ports(cx));
                                            }
                                        })
                                    })
                                    .when(params_locked, |el| {
                                        el.bg(rgb(C_SUB))
                                            .text_color(rgb(C_DIS))
                                            .cursor_default()
                                    })
                                    .child("↻"),
                            ),
                    )
                    .child(self.render_baud_combobox(baud_options, params_locked, cx))
                    .child(
                        div()
                            .w(px(1.))
                            .h(px(18.))
                            .mx_1()
                            .bg(rgb(C_HAIR)),
                    )
                    .child(self.render_param_dropdown(
                        "dd-data",
                        "Data",
                        SharedString::from(self.config.data_bits.label()),
                        OpenDropdown::DataBits,
                        DataBits::ALL
                            .iter()
                            .map(|v| (SharedString::from(v.label()), *v == self.config.data_bits))
                            .collect(),
                        params_locked,
                        cx,
                    ))
                    .child(self.render_param_dropdown(
                        "dd-parity",
                        "Parity",
                        SharedString::from(self.config.parity.label()),
                        OpenDropdown::Parity,
                        Parity::ALL
                            .iter()
                            .map(|v| (SharedString::from(v.label()), *v == self.config.parity))
                            .collect(),
                        params_locked,
                        cx,
                    ))
                    .child(self.render_param_dropdown(
                        "dd-stop",
                        "Stop",
                        SharedString::from(self.config.stop_bits.label()),
                        OpenDropdown::StopBits,
                        StopBits::ALL
                            .iter()
                            .map(|v| (SharedString::from(v.label()), *v == self.config.stop_bits))
                            .collect(),
                        params_locked,
                        cx,
                    ))
                    .child(self.render_param_dropdown(
                        "dd-flow",
                        "Flow",
                        SharedString::from(self.config.flow_control.label()),
                        OpenDropdown::Flow,
                        FlowControl::ALL
                            .iter()
                            .map(|v| (SharedString::from(v.label()), *v == self.config.flow_control))
                            .collect(),
                        params_locked,
                        cx,
                    )),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .flex_none()
                    .child(
                        div()
                            .id("conn-btn")
                            .h(px(26.))
                            .w(px(CONN_BTN_WIDTH_PX))
                            .flex_none()
                            .rounded_sm()
                            .border_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .text_size(px(12.))
                            .when(connecting, |el| {
                                el.bg(rgb(0xffffff))
                                    .border_color(rgb(0xbc4b09))
                                    .text_color(rgb(0xbc4b09))
                            })
                            .when(!connecting && connected, |el| {
                                el.bg(rgb(0xffffff))
                                    .border_color(rgb(C_OK))
                                    .text_color(rgb(C_OK))
                                    .hover(|s| {
                                        s.border_color(rgb(C_ERR)).text_color(rgb(C_ERR))
                                    })
                            })
                            .when(!connecting && !connected, |el| {
                                el.bg(rgb(C_ACCENT))
                                    .border_color(rgb(C_ACCENT))
                                    .text_color(rgb(0xffffff))
                                    .hover(|s| s.bg(rgb(0x115ea3)))
                            })
                            .on_click({
                                let this = this.clone();
                                move |_, _, cx| {
                                    this.update(cx, |app, cx| {
                                        if app.connected {
                                            app.disconnect(cx);
                                        } else if !app.connecting {
                                            app.connect(cx);
                                        }
                                    });
                                }
                            })
                            .child(
                                h_flex()
                                    .items_center()
                                    .justify_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .w(px(7.))
                                            .h(px(7.))
                                            .flex_none()
                                            .rounded_full()
                                            .bg(if connected {
                                                rgb(C_OK)
                                            } else if connecting {
                                                rgb(0xbc4b09)
                                            } else {
                                                rgb(C_DIS)
                                            }),
                                    )
                                    .child(if connecting {
                                        "Connecting…"
                                    } else if connected {
                                        "Disconnect"
                                    } else {
                                        "Connect"
                                    }),
                            )
                    )
                    .child(
                        div()
                            .id("quick-panel-toggle")
                            .h(px(26.))
                            .px_3()
                            .rounded_sm()
                            .border_1()
                            .border_color(if self.quick_panel_open {
                                rgb(0xcfe4fa)
                            } else {
                                rgb(C_CTRL)
                            })
                            .bg(if self.quick_panel_open {
                                rgb(C_SOFT)
                            } else {
                                rgb(0xffffff)
                            })
                            .text_xs()
                            .text_color(if self.quick_panel_open {
                                rgb(C_ACCENT)
                            } else {
                                rgb(C_PRI)
                            })
                            .hover(|s| s.bg(rgb(0xf0f0f0)))
                            .cursor_pointer()
                            .child("Quick Send")
                            .on_click({
                                let this = this.clone();
                                move |_, _, cx| {
                                    this.update(cx, |app, cx| {
                                        app.quick_panel_open = !app.quick_panel_open;
                                        cx.notify();
                                        app.request_settings_save(cx);
                                    });
                                }
                            }),
                    )
                    .child(
                        div()
                            .id("about-btn")
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(26.))
                            .h(px(26.))
                            .rounded_sm()
                            .border_1()
                            .border_color(rgb(C_CTRL))
                            .bg(rgb(0xffffff))
                            .hover(|s| s.bg(rgb(0xf0f0f0)).border_color(rgb(C_ACCENT)))
                            .cursor_pointer()
                            .child(
                                Icon::new(IconName::Info)
                                    .with_size(Size::XSmall)
                                    .text_color(rgb(C_SEC)),
                            )
                            .on_click({
                                let this = this.clone();
                                move |_, _, cx| {
                                    this.update(cx, |app, cx| {
                                        app.show_about = true;
                                        cx.notify();
                                    });
                                }
                            }),
                    ),
            )
    }

    fn render_log_panel(
        &self,
        this: Entity<Self>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let log_font_size = self.log_font_size;
        let render_start = self
            .log_lines
            .len()
            .saturating_sub(self.log_limits.max_render_lines);
        let lines: Vec<&LogEntry> = self.log_lines[render_start..].iter().collect();
        v_flex()
            .id("log-panel")
            .flex_1()
            .h_full()
            .min_h_0()
            .min_w_0()
            .bg(rgb(0xffffff))
            .border_1()
            .border_color(rgb(C_HAIR))
            .rounded_md()
            .overflow_hidden()
            .child(self.render_log_strip(this.clone(), window, cx))
            .when(self.hl_bar_open, |panel| panel.child(self.render_hl_bar(this.clone(), window, cx)))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(
                        div()
                            .id("log-scroll")
                            .absolute()
                            .size_full()
                            .track_scroll(&self.log_scroll)
                            .overflow_scroll()
                            .p(px(10.))
                            .pr(px(14.))
                            .text_size(px(log_font_size as f32))
                            .font_family(LOG_FONT_FAMILY)
                            .line_height(px((log_font_size as f32 * 1.45).round()))
                            .text_color(rgb(C_PRI))
                            .when(lines.is_empty() && self.rx_pending.is_empty(), |col| {
                                col.child(
                                    div()
                                        .text_color(rgb(C_SEC))
                                        .child("Ready — select a COM port and click Connect"),
                                )
                            })
                            .children(lines.iter().map(|e| self.render_log_line(e)))
                            .when(!self.rx_pending.is_empty(), |col| {
                                let body = if matches!(self.display_mode, DisplayMode::Hex) {
                                    bytes_to_hex(&self.rx_pending)
                                } else {
                                    bytes_to_text(&self.rx_pending, self.encoding)
                                };
                                col.child(
                                    h_flex()
                                        .gap_2()
                                        .flex_wrap()
                                        .child(
                                            div()
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(rgb(C_OK))
                                                .min_w(px(28.))
                                                .child("RX"),
                                        )
                                        .when(
                                            matches!(self.display_mode, DisplayMode::Text),
                                            |r| r.child(self.render_highlighted_body(&body)),
                                        )
                                        .when(
                                            matches!(self.display_mode, DisplayMode::Hex),
                                            |r| r.child(div().child(body)),
                                        ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .child(
                                Scrollbar::vertical(
                                    &self.log_scrollbar_state,
                                    &self.log_scroll,
                                )
                                .scrollbar_show(ScrollbarShow::Always),
                            ),
                    ),
            )
    }

    fn render_log_strip(
        &self,
        this: Entity<Self>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let text_mode = matches!(self.display_mode, DisplayMode::Text);
        let hl_label = format!("Highlights ({})", self.hl_active_count());
        let enc_label = self.encoding.label();
        h_flex()
            .w_full()
            .h(px(34.))
            .flex_none()
            .items_center()
            .justify_between()
            .px(px(10.))
            .bg(rgb(C_SUB))
            .border_b_1()
            .border_color(rgb(C_HAIR))
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .p(px(2.))
                            .rounded_sm()
                            .bg(rgb(0xececec))
                            .gap(px(2.))
                            .child(self.seg_btn("mode-text", "Text", text_mode, {
                                let this = this.clone();
                                move |_, _, cx| {
                                    this.update(cx, |app, cx| {
                                        app.display_mode = DisplayMode::Text;
                                        cx.notify();
                                        app.request_settings_save(cx);
                                    });
                                }
                            }))
                            .child(self.seg_btn("mode-hex", "HEX", !text_mode, {
                                let this = this.clone();
                                move |_, _, cx| {
                                    this.update(cx, |app, cx| {
                                        if app.display_mode != DisplayMode::Hex {
                                            if let Some(bytes) = flush_rx_pending(&mut app.rx_pending)
                                            {
                                                let entry = LogEntry {
                                                    time: now_stamp(),
                                                    kind: LogKind::Rx(bytes),
                                                };
                                                app.append_log_entry(entry);
                                            }
                                            app.display_mode = DisplayMode::Hex;
                                            cx.notify();
                                            app.request_settings_save(cx);
                                        }
                                    });
                                }
                            })),
                    )
                    .child(self.enc_btn(
                        enc_label,
                        self.encoding == TextEncoding::Gbk,
                        this.clone(),
                    ))
                    .child(self.chip_btn("ts", "Timestamp", self.show_ts, {
                        let this = this.clone();
                        move |_, _, cx| {
                            this.update(cx, |app, cx| {
                                app.show_ts = !app.show_ts;
                                cx.notify();
                                app.request_settings_save(cx);
                            });
                        }
                    }))
                    .child(self.chip_btn("autoscroll", "Auto-scroll", self.auto_scroll, {
                        let this = this.clone();
                        move |_, _, cx| {
                            this.update(cx, |app, cx| {
                                app.auto_scroll = !app.auto_scroll;
                                cx.notify();
                                app.request_settings_save(cx);
                            });
                        }
                    }))
                    .child(self.chip_btn("showtx", "Show TX", self.show_tx, {
                        let this = this.clone();
                        move |_, _, cx| {
                            this.update(cx, |app, cx| {
                                app.show_tx = !app.show_tx;
                                cx.notify();
                                app.request_settings_save(cx);
                            });
                        }
                    }))
                    .child(self.chip_btn("hl-toggle", hl_label, self.hl_bar_open, {
                        let this = this.clone();
                        move |_, _, cx| {
                            this.update(cx, |app, cx| {
                                app.hl_bar_open = !app.hl_bar_open;
                                cx.notify();
                            });
                        }
                    })),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(self.mini_btn("font-dec", "A-", {
                        let this = this.clone();
                        move |_, _, cx| {
                            this.update(cx, |app, cx| {
                                app.log_font_size =
                                    app.log_font_size.saturating_sub(1).max(LOG_FONT_MIN);
                                cx.notify();
                                app.request_settings_save(cx);
                            });
                        }
                    }))
                    .child(self.mini_btn("font-inc", "A+", {
                        let this = this.clone();
                        move |_, _, cx| {
                            this.update(cx, |app, cx| {
                                app.log_font_size = (app.log_font_size + 1).min(LOG_FONT_MAX);
                                cx.notify();
                                app.request_settings_save(cx);
                            });
                        }
                    }))
                    .child(self.mini_btn("clear-log", "Clear", {
                        let this = this.clone();
                        move |_, _, cx| {
                            this.update(cx, |app, cx| app.clear_log(cx));
                        }
                    }))
                    .child(self.mini_btn("save-log", "Save", {
                        let this = this.clone();
                        move |_, window, cx| {
                            this.update(cx, |app, cx| app.save_log(window, cx));
                        }
                    }))
                    .child(self.auto_log_btn(this.clone())),
            )
    }

    fn seg_btn(
        &self,
        id: impl Into<gpui::ElementId>,
        label: &'static str,
        active: bool,
        on_click: impl Fn(
            &gpui::ClickEvent,
            &mut Window,
            &mut App,
        ) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .px(px(10.))
            .py(px(2.))
            .rounded_xs()
            .text_xs()
            .cursor_pointer()
            .when(active, |el| {
                el.bg(rgb(0xffffff))
                    .text_color(rgb(C_PRI))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .shadow_sm()
            })
            .when(!active, |el| el.text_color(rgb(C_SEC)))
            .child(label)
            .on_mouse_down(MouseButton::Left, Self::stop_dropdown_dismiss_propagation())
            .on_click(on_click)
    }

    fn chip_btn(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        active: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .h(px(22.))
            .px_2()
            .rounded_sm()
            .border_1()
            .flex()
            .items_center()
            .text_xs()
            .cursor_pointer()
            .when(active, |el| {
                el.bg(rgb(C_SOFT))
                    .text_color(rgb(C_ACCENT))
                    .border_color(rgb(0xcfe4fa))
                    .font_weight(gpui::FontWeight::MEDIUM)
            })
            .when(!active, |el| {
                el.bg(rgb(0xffffff))
                    .border_color(rgb(C_HAIR))
                    .text_color(rgb(C_SEC))
                    .hover(|s| s.bg(rgb(0xf0f0f0)).text_color(rgb(C_PRI)))
            })
            .child(label.into())
            .on_mouse_down(MouseButton::Left, Self::stop_dropdown_dismiss_propagation())
            .on_click(on_click)
    }

    fn enc_btn(
        &self,
        label: &'static str,
        gbk_active: bool,
        this: Entity<Self>,
    ) -> impl IntoElement {
        div()
            .id("enc-toggle")
            .h(px(22.))
            .px(px(7.))
            .rounded_sm()
            .border_1()
            .text_xs()
            .flex()
            .items_center()
            .cursor_pointer()
            .when(gbk_active, |el| {
                el.bg(rgb(C_SOFT))
                    .border_color(rgb(0xb4d6fa))
                    .text_color(rgb(C_ACCENT))
                    .font_weight(gpui::FontWeight::MEDIUM)
            })
            .when(!gbk_active, |el| {
                el.bg(rgb(0xffffff))
                    .border_color(rgb(C_HAIR))
                    .text_color(rgb(C_PRI))
                    .hover(|s| s.bg(rgb(0xf0f0f0)).border_color(rgb(C_CTRL)))
            })
            .child(label)
            .on_click({
                move |_, _, cx| {
                    this.update(cx, |app, cx| {
                        app.encoding = app.encoding.toggle();
                        app.status_msg = format!("Text encoding: {}", app.encoding.label());
                        cx.notify();
                        app.request_settings_save(cx);
                    });
                }
            })
    }

    fn mini_btn(
        &self,
        id: impl Into<gpui::ElementId>,
        label: &'static str,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .h(px(22.))
            .px(px(7.))
            .rounded_sm()
            .border_1()
            .border_color(rgb(C_HAIR))
            .bg(rgb(0xffffff))
            .text_xs()
            .text_color(rgb(C_PRI))
            .flex()
            .items_center()
            .cursor_pointer()
            .hover(|s| s.bg(rgb(0xf0f0f0)).border_color(rgb(C_CTRL)))
            .child(label)
            .on_mouse_down(MouseButton::Left, Self::stop_dropdown_dismiss_propagation())
            .on_click(on_click)
    }

    fn auto_log_btn(&self, this: Entity<Self>) -> impl IntoElement {
        let recording = self.auto_log;
        div()
            .id("auto-log")
            .h(px(22.))
            .px(px(7.))
            .rounded_sm()
            .border_1()
            .flex()
            .items_center()
            .gap_1()
            .text_xs()
            .cursor_pointer()
            .when(recording, |el| {
                el.bg(rgb(0xfde7e9))
                    .border_color(rgb(0xf1b0b7))
                    .text_color(rgb(0xa4262c))
                    .font_weight(gpui::FontWeight::MEDIUM)
            })
            .when(!recording, |el| {
                el.bg(rgb(0xffffff))
                    .border_color(rgb(C_HAIR))
                    .text_color(rgb(C_PRI))
                    .hover(|s| s.bg(rgb(0xf0f0f0)))
            })
            .child(
                div()
                    .w(px(6.))
                    .h(px(6.))
                    .rounded_full()
                    .bg(if recording {
                        rgb(C_ERR)
                    } else {
                        rgb(C_DIS)
                    }),
            )
            .child("Auto Log")
            .on_click({
                move |_, _, cx| {
                    this.update(cx, |app, cx| app.toggle_auto_log(cx));
                }
            })
    }

    fn render_hl_bar(
        &self,
        this: Entity<Self>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let rules = self.hl_rules.clone();
        h_flex()
            .w_full()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap_1()
            .px(px(10.))
            .py(px(6.))
            .bg(rgb(0xfafafa))
            .border_b_1()
            .border_color(rgb(C_HAIR))
            .children(rules.iter().enumerate().map(|(idx, rule)| {
                let this = this.clone();
                let word = rule.word.clone();
                let enabled = rule.enabled;
                let color = rule.color;
                let chip_bg = if enabled {
                    rgb(color.bg())
                } else {
                    rgb(C_SUB)
                };
                let chip_fg = if enabled {
                    rgb(color.fg())
                } else {
                    rgb(C_SEC)
                };
                let chip_border = if enabled {
                    rgb(color.border())
                } else {
                    rgb(C_HAIR)
                };
                h_flex()
                    .id(("hl-chip", idx))
                    .h(px(22.))
                    .px(px(7.))
                    .rounded_sm()
                    .border_1()
                    .items_center()
                    .gap_1()
                    .text_xs()
                    .opacity(if enabled { 1.0 } else { 0.48 })
                    .bg(chip_bg)
                    .text_color(chip_fg)
                    .border_color(chip_border)
                    .child(
                        div()
                            .id(("hl-chip-main", idx))
                            .flex()
                            .items_center()
                            .gap_1()
                            .cursor_pointer()
                            .on_click({
                                let this = this.clone();
                                move |_, _, cx| {
                                    this.update(cx, |app, cx| {
                                        if let Some(r) = app.hl_rules.get_mut(idx) {
                                            r.enabled = !r.enabled;
                                            cx.notify();
                                            app.request_settings_save(cx);
                                        }
                                    });
                                }
                            })
                            .child(
                                div()
                                    .w(px(7.))
                                    .h(px(7.))
                                    .rounded_full()
                                    .bg(rgb(color.dot())),
                            )
                            .child(word.clone()),
                    )
                    .child(self.mini_btn(("hl-del", idx), "×", {
                        let this = this.clone();
                        move |_, _, cx| {
                            this.update(cx, |app, cx| {
                                if idx < app.hl_rules.len() {
                                    app.hl_rules.remove(idx);
                                    cx.notify();
                                    app.request_settings_save(cx);
                                }
                            });
                        }
                    }))
            }))
            .child(
                h_flex()
                    .ml_auto()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id("hl-case")
                            .h(px(22.))
                            .px(px(5.))
                            .rounded_sm()
                            .border_1()
                            .text_xs()
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .when(self.hl_case_sensitive, |el| {
                                el.bg(rgb(C_SOFT))
                                    .border_color(rgb(0xb4d6fa))
                                    .text_color(rgb(C_ACCENT))
                            })
                            .when(!self.hl_case_sensitive, |el| {
                                el.border_color(rgb(C_HAIR)).bg(rgb(0xffffff))
                            })
                            .child("Aa")
                            .on_click({
                                let this = this.clone();
                                move |_, _, cx| {
                                    this.update(cx, |app, cx| {
                                        app.hl_case_sensitive = !app.hl_case_sensitive;
                                        cx.notify();
                                        app.request_settings_save(cx);
                                    });
                                }
                            }),
                    )
                    .child(
                        div()
                            .w(px(110.))
                            .child(Input::new(&self.hl_input).w_full().with_size(Size::XSmall)),
                    )
                    .children(HlColor::ALL.iter().enumerate().map(|(si, c)| {
                        let this = this.clone();
                        let picked = *c == self.hl_pick_color;
                        let color = *c;
                        div()
                            .id(("hl-swatch", si))
                            .w(px(14.))
                            .h(px(14.))
                            .rounded_full()
                            .bg(rgb(color.dot()))
                            .border_2()
                            .border_color(if picked {
                                rgb(C_PRI)
                            } else {
                                rgb(color.dot())
                            })
                            .cursor_pointer()
                            .on_click({
                                move |_, _, cx| {
                                    this.update(cx, |app, cx| {
                                        app.hl_pick_color = color;
                                        cx.notify();
                                    });
                                }
                            })
                    }))
                    .child(self.mini_btn("hl-add", "+ Add", {
                        let this = this.clone();
                        move |_, window, cx| {
                            this.update(cx, |app, cx| app.add_hl_rule(window, cx));
                        }
                    })),
            )
    }

    fn render_quick_panel(
        &self,
        this: Entity<Self>,
        _connected: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        v_flex()
            .id("quick-panel")
            .w(px(248.))
            .h_full()
            .flex_none()
            .bg(rgb(0xffffff))
            .border_1()
            .border_color(rgb(C_HAIR))
            .rounded_md()
            .overflow_hidden()
            .child(
                h_flex()
                    .w_full()
                    .h(px(34.))
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .px(px(10.))
                    .bg(rgb(C_SUB))
                    .border_b_1()
                    .border_color(rgb(C_HAIR))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Quick Send"),
                    )
                    .child(self.mini_btn("add-quick", "+ Add", {
                        let this = this.clone();
                        move |_, window, cx| {
                            this.update(cx, |app, cx| {
                                app.add_quick_send(window, cx);
                                if let Some(q) = app.quick_sends.last_mut() {
                                    q.editing = true;
                                }
                            });
                        }
                    })),
            )
            .child(
                div()
                    .id("quick-list")
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .overflow_scroll()
                    .p_2()
                    .child(
                        v_flex()
                            .w_full()
                            .gap_1()
                            .children(self.quick_sends.iter().enumerate().map(|(idx, item)| {
                        let this = this.clone();
                        let name = item.name_input.read(cx).value().to_string();
                        let preview =
                            Self::quick_preview(&item.payload_input.read(cx).value());
                        let editing = item.editing;
                        let hex = item.hex;
                        v_flex()
                            .id(("quick-row", idx))
                            .w_full()
                            .flex_none()
                            .p_2()
                            .gap_1()
                            .rounded_sm()
                            .border_1()
                            .border_color(rgb(C_HAIR))
                            .when(!editing, |row| {
                                row.child(
                                    h_flex()
                                        .items_start()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            v_flex()
                                                .gap(px(2.))
                                                .child(
                                                    h_flex()
                                                        .gap_1()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                                .child(name),
                                                        )
                                                        .when(hex, |n| {
                                                            n.child(
                                                                div()
                                                                    .px_1()
                                                                    .rounded_xs()
                                                                    .bg(rgb(C_SOFT))
                                                                    .text_size(px(10.))
                                                                    .text_color(rgb(C_ACCENT))
                                                                    .child("HEX"),
                                                            )
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(10.))
                                                        .text_color(rgb(C_SEC))
                                                        .child(preview),
                                                ),
                                        )
                                        .child(
                                            h_flex()
                                                .gap_1()
                                                .child(self.mini_btn(("q-send", idx), "Send", {
                                                    let this = this.clone();
                                                    move |_, _, cx| {
                                                        this.update(cx, |app, cx| {
                                                            app.send_quick(idx, cx);
                                                        });
                                                    }
                                                }))
                                                .child(self.mini_btn(("q-edit", idx), "✎", {
                                                    let this = this.clone();
                                                    move |_, _, cx| {
                                                        this.update(cx, |app, cx| {
                                                            if let Some(q) = app.quick_sends.get_mut(idx) {
                                                                q.editing = true;
                                                                cx.notify();
                                                            }
                                                        });
                                                    }
                                                })),
                                        ),
                                )
                            })
                            .when(editing, |row| {
                                row.child(
                                    v_flex()
                                        .gap_1()
                                        .child(Input::new(&item.name_input).w_full().with_size(Size::XSmall))
                                        .child(Input::new(&item.payload_input).w_full().with_size(Size::XSmall))
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .justify_between()
                                                .child(self.chip_btn(
                                                    ("q-hex", idx),
                                                    "HEX",
                                                    hex,
                                                    {
                                                        let this = this.clone();
                                                        move |_, _, cx| {
                                                            this.update(cx, |app, cx| {
                                                                if let Some(q) =
                                                                    app.quick_sends.get_mut(idx)
                                                                {
                                                                    q.hex = !q.hex;
                                                                    cx.notify();
                                                                    app.request_settings_save(cx);
                                                                }
                                                            });
                                                        }
                                                    },
                                                ))
                                                .child(
                                                    h_flex()
                                                        .gap_1()
                                                        .child(self.mini_btn(("q-done", idx), "Done", {
                                                            let this = this.clone();
                                                            move |_, _, cx| {
                                                                this.update(cx, |app, cx| {
                                                                    if let Some(q) =
                                                                        app.quick_sends.get_mut(idx)
                                                                    {
                                                                        q.editing = false;
                                                                        cx.notify();
                                                                        app.request_settings_save(cx);
                                                                    }
                                                                });
                                                            }
                                                        }))
                                                        .child(self.mini_btn(("q-rm", idx), "Remove", {
                                                            let this = this.clone();
                                                            move |_, _, cx| {
                                                                this.update(cx, |app, cx| {
                                                                    app.remove_quick_send(idx, cx);
                                                                });
                                                            }
                                                        })),
                                                ),
                                        ),
                                )
                            })
                    })),
                    ),
            )
    }

    fn render_send_composer(
        &self,
        this: Entity<Self>,
        connected: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let send_input = self.send_input.clone();
        v_flex()
            .id("send-composer")
            .w_full()
            .flex_none()
            .px(px(10.))
            .pb(px(6.))
            .on_mouse_down(MouseButton::Left, Self::close_dropdown_on_mouse_down(this.clone()))
            .child(
                v_flex()
                    .w_full()
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(rgb(C_HAIR))
                    .rounded_md()
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .px(px(8.))
                            .py(px(4.))
                            .border_b_1()
                            .border_color(rgb(C_HAIR))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(self.chip_btn("send-hex", "HEX Send", self.send_hex, {
                                        let this = this.clone();
                                        move |_, _, cx| {
                                            this.update(cx, |app, cx| {
                                                app.send_hex = !app.send_hex;
                                                cx.notify();
                                                app.request_settings_save(cx);
                                            });
                                        }
                                    }))
                                    .child(self.render_param_dropdown(
                                        "dd-eol",
                                        "EOL",
                                        SharedString::from(self.eol.label()),
                                        OpenDropdown::Eol,
                                        EolMode::ALL
                                            .iter()
                                            .map(|v| {
                                                (SharedString::from(v.label()), *v == self.eol)
                                            })
                                            .collect(),
                                        false,
                                        cx,
                                    )),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(self.chip_btn("loop-en", "Loop", self.loop_enabled, {
                                        let this = this.clone();
                                        move |_, _, cx| {
                                            this.update(cx, |app, cx| {
                                                if app.loop_enabled {
                                                    app.loop_enabled = false;
                                                    app.stop_loop_internal();
                                                    app.status_msg = "Loop stopped".into();
                                                } else {
                                                    app.loop_enabled = true;
                                                    if app.connected && !app.loop_running {
                                                        app.toggle_loop(cx);
                                                        return;
                                                    }
                                                }
                                                cx.notify();
                                            });
                                        }
                                    }))
                                    .child(
                                        div()
                                            .w(px(56.))
                                            .child(
                                                Input::new(&self.loop_ms_input)
                                                    .w_full()
                                                    .with_size(Size::XSmall)
                                                    .disabled(!self.loop_enabled),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(C_SEC))
                                            .child("ms"),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .px(px(8.))
                            .pt(px(4.))
                            .pb(px(6.))
                            .child(
                                div()
                                    .id("send-input-wrap")
                                    .flex_1()
                                    .min_w_0()
                                    .min_h(px(SEND_BTN_H_PX))
                                    .flex()
                                    .items_center()
                                    .on_mouse_down(MouseButton::Left, {
                                        let send_input = send_input.clone();
                                        move |_, window, cx| {
                                            send_input.update(cx, |state, cx| {
                                                state.focus(window, cx);
                                            });
                                        }
                                    })
                                    .child(
                                        Input::new(&self.send_input)
                                            .w_full()
                                            .with_size(Size::Small),
                                    ),
                            )
                            .child(
                                div()
                                    .id("send-main")
                                    .flex_none()
                                    .w(px(SEND_BTN_W_PX))
                                    .h(px(SEND_BTN_H_PX))
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(rgb(C_ACCENT))
                                    .bg(rgb(C_ACCENT))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(12.))
                                    .text_color(rgb(0xffffff))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .when(connected, |el| {
                                        el.cursor_pointer()
                                            .hover(|s| s.bg(rgb(0x115ea3)))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                Self::stop_dropdown_dismiss_propagation(),
                                            )
                                            .on_click({
                                                let this = this.clone();
                                                move |_, _, cx| {
                                                    this.update(cx, |app, cx| app.send_draft(cx));
                                                }
                                            })
                                    })
                                    .when(!connected, |el| {
                                        el.opacity(0.5).cursor_default()
                                    })
                                    .child("Send"),
                            ),
                    ),
            )
    }

    fn render_about_modal(&self, this: Entity<Self>, cx: &mut Context<Self>) -> impl IntoElement {
        let close_btn_style = ButtonCustomVariant::new(cx)
            .color(rgb(C_SOFT).into())
            .foreground(rgb(C_ACCENT).into())
            .border(rgb(C_HAIR).into())
            .hover(rgb(0xe8f4fc).into())
            .active(rgb(0xd6ebfa).into());
        let logo = about_logo_image();

        deferred(
            div()
                .id("about-backdrop")
                .occlude()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::hsla(0., 0., 0., 0.24))
                .on_click({
                    let this = this.clone();
                    move |_, _, cx| {
                        this.update(cx, |app, cx| {
                            app.show_about = false;
                            cx.notify();
                        });
                    }
                })
                .child(
                    v_flex()
                        .id("about-dialog")
                        .w(px(336.))
                        .bg(rgb(0xffffff))
                        .border_1()
                        .border_color(rgb(C_HAIR))
                        .rounded_lg()
                        .shadow_lg()
                        .p_4()
                        .gap_3()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            h_flex()
                                .w_full()
                                .justify_center()
                                .items_center()
                                .gap_3()
                                .py_1()
                                .child(
                                    img(logo)
                                        .id("about-logo")
                                        .flex_none()
                                        .w(px(56.))
                                        .h(px(56.))
                                        .rounded_md()
                                        .overflow_hidden(),
                                )
                                .child(
                                    v_flex()
                                        .flex_none()
                                        .justify_center()
                                        .gap_1()
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap(px(6.))
                                                .child(
                                                    div()
                                                        .text_size(px(15.))
                                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                                        .text_color(rgb(C_PRI))
                                                        .child("Chuanr"),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(15.))
                                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                                        .text_color(rgb(C_DIS))
                                                        .child("串儿"),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(C_SEC))
                                                .whitespace_nowrap()
                                                .child(APP_SUBTITLE),
                                        ),
                                ),
                        )
                        .child(
                            v_flex()
                                .py_2()
                                .border_t_1()
                                .border_b_1()
                                .border_color(rgb(C_HAIR))
                                .gap_2()
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .child(
                                            div().text_xs().text_color(rgb(C_SEC)).child("Version"),
                                        )
                                        .child(div().text_xs().child(APP_VERSION)),
                                )
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .child(
                                            div().text_xs().text_color(rgb(C_SEC)).child("Built"),
                                        )
                                        .child(div().text_xs().child(BUILD_DATE)),
                                )
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .child(
                                            div().text_xs().text_color(rgb(C_SEC)).child("Author"),
                                        )
                                        .child(div().text_xs().child("SHAO Liming")),
                                )
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .child(
                                            div().text_xs().text_color(rgb(C_SEC)).child("Email"),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(C_ACCENT))
                                                .child("lmshao@163.com"),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .child(
                                            div().text_xs().text_color(rgb(C_SEC)).child("GitHub"),
                                        )
                                        .child(
                                            div()
                                                .id("about-github-link")
                                                .text_xs()
                                                .text_color(rgb(C_ACCENT))
                                                .cursor_pointer()
                                                .hover(|s| s.text_color(rgb(0x115ea3)))
                                                .child("github.com/lmshao/Chuanr")
                                                .on_click(|_, _, cx| {
                                                    cx.open_url(GITHUB_REPO_URL);
                                                }),
                                        ),
                                ),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .justify_end()
                                .child(
                                    Button::new("about-close")
                                        .custom(close_btn_style)
                                        .label("Close")
                                        .on_click({
                                            let this = this.clone();
                                            move |_, _, cx| {
                                                this.update(cx, |app, cx| {
                                                    app.show_about = false;
                                                    cx.notify();
                                                });
                                            }
                                        }),
                                ),
                        ),
                ),
        )
        .with_priority(2)
    }

    fn render_status_bar(
        &self,
        this: Entity<Self>,
        status_msg: String,
        port_summary: String,
    ) -> impl IntoElement {
        h_flex()
            .id("status-bar")
            .w_full()
            .h(px(26.))
            .flex_none()
            .items_center()
            .justify_between()
            .px_3()
            .on_mouse_down(MouseButton::Left, Self::close_dropdown_on_mouse_down(this))
            .bg(rgb(C_CANVAS))
            .border_t_1()
            .border_color(rgb(C_HAIR))
            .text_xs()
            .text_color(rgb(C_SEC))
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(7.))
                            .h(px(7.))
                            .rounded_full()
                            .bg(if self.connected {
                                rgb(C_OK)
                            } else {
                                rgb(C_DIS)
                            }),
                    )
                    .child(port_summary),
            )
            .child(status_msg)
    }
}