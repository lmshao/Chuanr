//! `chuanr.toml` beside the executable — load on start, save on changes / quit.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::serial::config::{DataBits, FlowControl, Parity, SerialConfig, StopBits};
use crate::util::{EolMode, HlColor, HlRule, TextEncoding};

pub const FILE_NAME: &str = "chuanr.toml";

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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParityToml {
    #[default]
    None,
    Even,
    Odd,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlowToml {
    #[default]
    None,
    Software,
    Hardware,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EncodingToml {
    #[default]
    Utf8,
    Gbk,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DisplayToml {
    #[default]
    Text,
    Hex,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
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
        }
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
            eol: EolToml::None,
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

pub fn load() -> SettingsLoad {
    let Some(path) = config_path() else {
        return SettingsLoad::Missing;
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return SettingsLoad::Missing;
    };
    match toml::from_str::<ChuanrSettings>(&text) {
        Ok(s) => SettingsLoad::Loaded(s),
        Err(err) => {
            let _ = std::fs::remove_file(&path);
            let defaults = ChuanrSettings::default();
            let notice = match save(&defaults) {
                Ok(()) => format!(
                    "{FILE_NAME} was invalid; deleted and replaced with defaults ({err})"
                ),
                Err(write_err) => format!(
                    "{FILE_NAME} was invalid and removed, but writing defaults failed: {write_err} (using built-in defaults; {err})"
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
    let text = toml::to_string_pretty(settings).map_err(|e| e.to_string())?;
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