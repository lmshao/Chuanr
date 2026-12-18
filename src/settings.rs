//! `chuanr.toml` beside the executable — load on start, save on changes / quit.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::serial::config::{DataBits, FlowControl, Parity, SerialConfig, StopBits};
use crate::util::{EolMode, HlColor, HlRule, TextEncoding};

pub const FILE_NAME: &str = "chuanr.toml";

const MAX_QUICK_SEND_ITEMS: usize = 64;
const MAX_HIGHLIGHT_ITEMS: usize = 128;
const MAX_QUICK_NAME_LEN: usize = 64;
const MAX_QUICK_PAYLOAD_LEN: usize = 8192;
const MAX_HIGHLIGHT_WORD_LEN: usize = 256;
const MAX_PORT_NAME_LEN: usize = 64;
const MIN_BAUD: u32 = 300;
const MAX_BAUD: u32 = 4_000_000;
const MIN_LOOP_MS: u64 = 50;
const MAX_LOOP_MS: u64 = 3_600_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChuanrSettings {
    #[serde(default)]
    pub serial: SerialSection,
    #[serde(default)]
    pub ui: UiSection,
    #[serde(default)]
    pub quick_send: Vec<QuickSendSection>,
    #[serde(default)]
    pub highlight: Vec<HighlightSection>,
    #[serde(default)]
    pub log: LogSection,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerialSection {
    #[serde(default)]
    pub port: String,
    #[serde(default = "default_baud")]
    pub baud: u32,
    #[serde(default = "default_data_bits")]
    pub data_bits: u8,
    #[serde(default)]
    pub parity: ParityToml,
    #[serde(default = "default_stop_bits")]
    pub stop_bits: u8,
    #[serde(default)]
    pub flow_control: FlowToml,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiSection {
    #[serde(default)]
    pub encoding: EncodingToml,
    #[serde(default)]
    pub display: DisplayToml,
    #[serde(default = "default_true")]
    pub show_timestamp: bool,
    #[serde(default = "default_true")]
    pub show_tx: bool,
    #[serde(default = "default_true")]
    pub auto_scroll: bool,
    #[serde(default = "default_log_font")]
    pub log_font_size: u32,
    #[serde(default = "default_true")]
    pub quick_panel_open: bool,
    #[serde(default)]
    pub send_hex: bool,
    #[serde(default)]
    pub eol: EolToml,
    #[serde(default = "default_loop_ms")]
    pub loop_interval_ms: u64,
    #[serde(default)]
    pub auto_log: bool,
    #[serde(default)]
    pub highlight_case_sensitive: bool,
}

/// In-memory receive log buffer limits (loaded at startup; edit `chuanr.toml` and restart).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogSection {
    /// Max stored log entries (oldest dropped). Default: 24 h @ 10 lines/s.
    #[serde(default = "default_log_max_lines")]
    pub max_lines: usize,
    /// Approximate heap budget for stored entries (mebibytes).
    #[serde(default = "default_log_max_memory_mb")]
    pub max_memory_mb: usize,
    /// Lines painted in the scroll view (full buffer kept for Save / Auto Log).
    #[serde(default = "default_log_max_render_lines")]
    pub max_render_lines: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickSendSection {
    pub name: String,
    #[serde(default)]
    pub hex: bool,
    pub payload: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HighlightSection {
    pub word: String,
    #[serde(default)]
    pub color: HlColorToml,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParityToml {
    #[default]
    None,
    Even,
    Odd,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlowToml {
    #[default]
    None,
    Software,
    Hardware,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EncodingToml {
    #[default]
    Utf8,
    Gbk,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DisplayToml {
    #[default]
    Text,
    Hex,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EolToml {
    #[default]
    None,
    Lf,
    Cr,
    Crlf,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HlColorToml {
    #[default]
    Red,
    Amber,
    Green,
    Blue,
    Purple,
}

fn default_baud() -> u32 {
    115_200
}

fn default_data_bits() -> u8 {
    8
}

fn default_stop_bits() -> u8 {
    1
}

fn default_true() -> bool {
    true
}

fn default_log_font() -> u32 {
    crate::util::LOG_FONT_DEFAULT
}

fn default_loop_ms() -> u64 {
    1000
}

fn default_log_max_lines() -> usize {
    crate::util::MAX_LOG_LINES
}

fn default_log_max_memory_mb() -> usize {
    crate::util::MAX_LOG_MEMORY_MB
}

fn default_log_max_render_lines() -> usize {
    crate::util::MAX_LOG_RENDER_LINES
}

impl Default for ChuanrSettings {
    fn default() -> Self {
        Self {
            serial: SerialSection::default(),
            ui: UiSection::default(),
            quick_send: vec![
                QuickSendSection {
                    name: "AT Check".into(),
                    hex: false,
                    payload: "AT+GMR".into(),
                },
                QuickSendSection {
                    name: "Ping Frame".into(),
                    hex: true,
                    payload: "AA 55 01 00 0D 0A".into(),
                },
                QuickSendSection {
                    name: "Reset MCU".into(),
                    hex: false,
                    payload: "AT+RST".into(),
                },
            ],
            highlight: vec![
                HighlightSection {
                    word: "ERROR".into(),
                    color: HlColorToml::Red,
                    enabled: true,
                },
                HighlightSection {
                    word: "WARN".into(),
                    color: HlColorToml::Amber,
                    enabled: true,
                },
                HighlightSection {
                    word: "OK".into(),
                    color: HlColorToml::Green,
                    enabled: true,
                },
            ],
            log: LogSection::default(),
        }
    }
}

impl Default for LogSection {
    fn default() -> Self {
        Self {
            max_lines: default_log_max_lines(),
            max_memory_mb: default_log_max_memory_mb(),
            max_render_lines: default_log_max_render_lines(),
        }
    }
}

impl LogSection {
    /// Sanitize user/TOML values before applying at runtime.
    pub fn clamped(self) -> Self {
        let max_lines = self.max_lines.clamp(1, 10_000_000);
        let max_memory_mb = self.max_memory_mb.clamp(1, 16_384);
        let max_render_lines = self
            .max_render_lines
            .clamp(100, 100_000)
            .min(max_lines);
        Self {
            max_lines,
            max_memory_mb,
            max_render_lines,
        }
    }

    pub fn normalized(self) -> (Self, bool) {
        let original = self.clone();
        let fixed = self.clamped();
        let changed = fixed != original;
        (fixed, changed)
    }

    pub fn max_memory_bytes(&self) -> usize {
        self.max_memory_mb.saturating_mul(1024 * 1024)
    }
}

impl SerialSection {
    pub fn normalized(mut self) -> (Self, bool) {
        let mut changed = false;
        let baud = self.baud.clamp(MIN_BAUD, MAX_BAUD);
        if self.baud != baud {
            self.baud = baud;
            changed = true;
        }
        if !matches!(self.data_bits, 5 | 6 | 7 | 8) {
            self.data_bits = default_data_bits();
            changed = true;
        }
        if self.stop_bits != 1 && self.stop_bits != 2 {
            self.stop_bits = default_stop_bits();
            changed = true;
        }
        let port = sanitize_port_name(&self.port);
        if port != self.port {
            self.port = port;
            changed = true;
        }
        (self, changed)
    }
}

impl UiSection {
    pub fn normalized(mut self) -> (Self, bool) {
        let mut changed = false;
        let font = self
            .log_font_size
            .clamp(crate::util::LOG_FONT_MIN, crate::util::LOG_FONT_MAX);
        if self.log_font_size != font {
            self.log_font_size = font;
            changed = true;
        }
        let loop_ms = self.loop_interval_ms.clamp(MIN_LOOP_MS, MAX_LOOP_MS);
        if self.loop_interval_ms != loop_ms {
            self.loop_interval_ms = loop_ms;
            changed = true;
        }
        (self, changed)
    }
}

impl ChuanrSettings {
    /// Clamp risky values so bad `chuanr.toml` edits cannot crash or exhaust memory.
    pub fn normalized(mut self) -> (Self, bool) {
        let mut changed = false;
        let (serial, c) = self.serial.normalized();
        self.serial = serial;
        changed |= c;
        let (ui, c) = self.ui.normalized();
        self.ui = ui;
        changed |= c;
        let (log, c) = self.log.normalized();
        self.log = log;
        changed |= c;

        if self.quick_send.len() > MAX_QUICK_SEND_ITEMS {
            self.quick_send.truncate(MAX_QUICK_SEND_ITEMS);
            changed = true;
        }
        for item in &mut self.quick_send {
            truncate_if_longer(&mut item.name, MAX_QUICK_NAME_LEN, &mut changed);
            truncate_if_longer(&mut item.payload, MAX_QUICK_PAYLOAD_LEN, &mut changed);
        }

        if self.highlight.len() > MAX_HIGHLIGHT_ITEMS {
            self.highlight.truncate(MAX_HIGHLIGHT_ITEMS);
            changed = true;
        }
        for rule in &mut self.highlight {
            truncate_if_longer(&mut rule.word, MAX_HIGHLIGHT_WORD_LEN, &mut changed);
        }

        (self, changed)
    }
}

fn sanitize_port_name(port: &str) -> String {
    let trimmed: String = port
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_PORT_NAME_LEN)
        .collect();
    trimmed
}

fn truncate_if_longer(field: &mut String, max_len: usize, changed: &mut bool) {
    if field.len() > max_len {
        field.truncate(max_len);
        *changed = true;
    }
}

impl Default for SerialSection {
    fn default() -> Self {
        Self {
            port: String::new(),
            baud: default_baud(),
            data_bits: default_data_bits(),
            parity: ParityToml::None,
            stop_bits: default_stop_bits(),
            flow_control: FlowToml::None,
        }
    }
}

impl Default for UiSection {
    fn default() -> Self {
        Self {
            encoding: EncodingToml::Utf8,
            display: DisplayToml::Text,
            show_timestamp: true,
            show_tx: true,
            auto_scroll: true,
            log_font_size: default_log_font(),
            quick_panel_open: true,
            send_hex: false,
            eol: EolToml::Crlf,
            loop_interval_ms: default_loop_ms(),
            auto_log: false,
            highlight_case_sensitive: false,
        }
    }
}

pub fn config_path() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(FILE_NAME)))
}

pub enum SettingsLoad {
    /// No config file next to the executable.
    Missing,
    Loaded(ChuanrSettings),
    /// Corrupt file removed and replaced with defaults.
    Recovered {
        settings: ChuanrSettings,
        notice: String,
    },
}

fn finalize_loaded(settings: ChuanrSettings, disk_notice: Option<String>) -> SettingsLoad {
    let (settings, corrected) = settings.normalized();
    if corrected {
        let notice = match save(&settings) {
            Ok(()) => format!(
                "{FILE_NAME}: out-of-range values were reset to safe defaults"
            ),
            Err(e) => format!(
                "{FILE_NAME}: values reset in memory only (could not save: {e})"
            ),
        };
        return SettingsLoad::Recovered {
            settings,
            notice: merge_notices(disk_notice, notice),
        };
    }
    if let Some(notice) = disk_notice {
        SettingsLoad::Recovered { settings, notice }
    } else {
        SettingsLoad::Loaded(settings)
    }
}

fn merge_notices(a: Option<String>, b: String) -> String {
    match a {
        Some(prev) => format!("{prev}; {b}"),
        None => b,
    }
}

pub fn load() -> SettingsLoad {
    let Some(path) = config_path() else {
        return SettingsLoad::Missing;
    };
    if !path.is_file() {
        let defaults = ChuanrSettings::default().normalized().0;
        let notice = match save(&defaults) {
            Ok(()) => format!("Created {FILE_NAME} with default settings"),
            Err(e) => format!(
                "Using default settings ({FILE_NAME} missing; could not create file: {e})"
            ),
        };
        return finalize_loaded(defaults, Some(notice));
    }
    let Ok(text) = std::fs::read_to_string(&path) else {
        let defaults = ChuanrSettings::default().normalized().0;
        return finalize_loaded(
            defaults,
            Some(format!("Could not read {FILE_NAME}; using defaults")),
        );
    };
    match toml::from_str::<ChuanrSettings>(&text) {
        Ok(s) => finalize_loaded(s, None),
        Err(err) => {
            let _ = std::fs::remove_file(&path);
            let defaults = ChuanrSettings::default().normalized().0;
            let notice = match save(&defaults) {
                Ok(()) => format!(
                    "{FILE_NAME} was invalid; replaced with defaults ({err})"
                ),
                Err(write_err) => format!(
                    "{FILE_NAME} was invalid; defaults in memory only (save failed: {write_err}; parse: {err})"
                ),
            };
            SettingsLoad::Recovered {
                settings: defaults,
                notice,
            }
        }
    }
}

pub fn save(settings: &ChuanrSettings) -> Result<(), String> {
    let path = config_path().ok_or("cannot resolve executable directory")?;
    let (settings, _) = settings.clone().normalized();
    let text = toml::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

impl SerialSection {
    pub fn to_serial_config(&self) -> SerialConfig {
        SerialConfig {
            port_name: self.port.clone(),
            baud_rate: self.baud,
            data_bits: data_bits_from_u8(self.data_bits),
            parity: match self.parity {
                ParityToml::None => Parity::None,
                ParityToml::Even => Parity::Even,
                ParityToml::Odd => Parity::Odd,
            },
            stop_bits: if self.stop_bits == 2 {
                StopBits::Two
            } else {
                StopBits::One
            },
            flow_control: match self.flow_control {
                FlowToml::None => FlowControl::None,
                FlowToml::Software => FlowControl::Software,
                FlowToml::Hardware => FlowControl::Hardware,
            },
        }
    }

    pub fn from_serial_config(config: &SerialConfig) -> Self {
        Self {
            port: config.port_name.clone(),
            baud: config.baud_rate,
            data_bits: match config.data_bits {
                DataBits::Five => 5,
                DataBits::Six => 6,
                DataBits::Seven => 7,
                DataBits::Eight => 8,
            },
            parity: match config.parity {
                Parity::None => ParityToml::None,
                Parity::Even => ParityToml::Even,
                Parity::Odd => ParityToml::Odd,
            },
            stop_bits: match config.stop_bits {
                StopBits::One => 1,
                StopBits::Two => 2,
            },
            flow_control: match config.flow_control {
                FlowControl::None => FlowToml::None,
                FlowControl::Software => FlowToml::Software,
                FlowControl::Hardware => FlowToml::Hardware,
            },
        }
    }
}

fn data_bits_from_u8(v: u8) -> DataBits {
    match v {
        5 => DataBits::Five,
        6 => DataBits::Six,
        7 => DataBits::Seven,
        _ => DataBits::Eight,
    }
}

impl UiSection {
    pub fn encoding(&self) -> TextEncoding {
        match self.encoding {
            EncodingToml::Utf8 => TextEncoding::Utf8,
            EncodingToml::Gbk => TextEncoding::Gbk,
        }
    }

    pub fn eol(&self) -> EolMode {
        match self.eol {
            EolToml::None => EolMode::None,
            EolToml::Lf => EolMode::Lf,
            EolToml::Cr => EolMode::Cr,
            EolToml::Crlf => EolMode::Crlf,
        }
    }
}

impl HighlightSection {
    pub fn to_hl_rule(&self) -> HlRule {
        HlRule {
            word: self.word.clone(),
            color: self.color.into(),
            enabled: self.enabled,
        }
    }

    pub fn from_rule(rule: &HlRule) -> Self {
        Self {
            word: rule.word.clone(),
            color: rule.color.into(),
            enabled: rule.enabled,
        }
    }
}

impl From<HlColorToml> for HlColor {
    fn from(value: HlColorToml) -> Self {
        match value {
            HlColorToml::Red => HlColor::Red,
            HlColorToml::Amber => HlColor::Amber,
            HlColorToml::Green => HlColor::Green,
            HlColorToml::Blue => HlColor::Blue,
            HlColorToml::Purple => HlColor::Purple,
        }
    }
}

impl From<HlColor> for HlColorToml {
    fn from(value: HlColor) -> Self {
        match value {
            HlColor::Red => HlColorToml::Red,
            HlColor::Amber => HlColorToml::Amber,
            HlColor::Green => HlColorToml::Green,
            HlColor::Blue => HlColorToml::Blue,
            HlColor::Purple => HlColorToml::Purple,
        }
    }
}