use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

const CONFIG_MUTEX_NAME: &str = "Local\\WallFlow_ConfigLock_v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum TransitionKind {
    Circle = 0,
    Ripple = 1,
    Wave = 2,
    Diagonal = 3,
    Zoom = 4,
    Burn = 5,
    Expand = 6,
    Random = 99,
}

impl<'de> Deserialize<'de> for TransitionKind {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;
        Ok(match val.as_str() {
            Some("Expand") => Self::Expand,
            Some("Circle") => Self::Circle,
            Some("Ripple") => Self::Ripple,
            Some("Wave") => Self::Wave,
            Some("Diagonal") => Self::Diagonal,
            Some("Zoom") => Self::Zoom,
            Some("Burn") => Self::Burn,
            Some("Random") => Self::Random,
            _ => Self::Expand,
        })
    }
}

impl TransitionKind {
    pub const ALL: &'static [TransitionKind] = &[
        Self::Expand,
        Self::Ripple,
        Self::Circle,
        Self::Wave,
        Self::Diagonal,
        Self::Zoom,
        Self::Burn,
        Self::Random,
    ];

    pub const CONCRETE: &'static [TransitionKind] = &[
        Self::Ripple,
        Self::Circle,
        Self::Wave,
        Self::Diagonal,
        Self::Zoom,
        Self::Burn,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Expand => "Expand",
            Self::Circle => "Circle",
            Self::Ripple => "Ripple",
            Self::Wave => "Wave",
            Self::Diagonal => "Diagonal",
            Self::Zoom => "Zoom",
            Self::Burn => "Burn",
            Self::Random => "Random",
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let idx = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum OriginKind {
    Cursor,
    Center,
    TopLeft,
    BottomRight,
    RandomCorner,
}

impl<'de> Deserialize<'de> for OriginKind {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;
        Ok(match val.as_str() {
            Some("Cursor") => Self::Cursor,
            Some("Center") => Self::Center,
            Some("TopLeft") => Self::TopLeft,
            Some("BottomRight") => Self::BottomRight,
            Some("RandomCorner") => Self::RandomCorner,
            _ => Self::Cursor,
        })
    }
}

impl OriginKind {
    pub const ALL: &'static [OriginKind] = &[
        Self::Cursor,
        Self::Center,
        Self::TopLeft,
        Self::BottomRight,
        Self::RandomCorner,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Cursor => "Cursor",
            Self::Center => "Center",
            Self::TopLeft => "Top-Left",
            Self::BottomRight => "Bottom-Right",
            Self::RandomCorner => "Random Corner",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum PickerStyle {
    Coverflow,
    Cards,
    Orbit,
    Accordion,
    FilmRoll,
    RadialFan,
}

impl<'de> Deserialize<'de> for PickerStyle {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;
        Ok(match val.as_str() {
            Some("Coverflow") => Self::Coverflow,
            Some("Cards") => Self::Cards,
            Some("Orbit") => Self::Orbit,
            Some("Accordion") => Self::Accordion,
            Some("FilmRoll") => Self::FilmRoll,
            Some("RadialFan") => Self::RadialFan,
            _ => Self::Coverflow,
        })
    }
}

impl PickerStyle {
    pub const ALL: &'static [PickerStyle] = &[
        Self::Coverflow,
        Self::Cards,
        Self::Orbit,
        Self::Accordion,
        Self::FilmRoll,
        Self::RadialFan,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Coverflow => "Coverflow",
            Self::Cards => "Cards",
            Self::Orbit => "Orbit",
            Self::Accordion => "Accordion",
            Self::FilmRoll => "Film Roll",
            Self::RadialFan => "Radial Fan",
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&s| s == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let idx = Self::ALL.iter().position(|&s| s == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum CardEdges {
    Clean,
    Framed,
}

impl<'de> Deserialize<'de> for CardEdges {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;
        Ok(match val.as_str() {
            Some("Clean") => Self::Clean,
            Some("Framed") => Self::Framed,
            _ => Self::Clean,
        })
    }
}

impl CardEdges {
    pub const ALL: &'static [CardEdges] = &[Self::Clean, Self::Framed];

    pub fn name(self) -> &'static str {
        match self {
            Self::Clean => "Clean",
            Self::Framed => "Framed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum BackdropMode {
    Dimmed,
}

impl<'de> Deserialize<'de> for BackdropMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let _ = serde_json::Value::deserialize(deserializer)?;
        Ok(Self::Dimmed)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AppLanguage {
    English,
    Arabic,
}

impl AppLanguage {
    pub fn is_arabic(self) -> bool {
        matches!(self, Self::Arabic)
    }
}

impl<'de> Deserialize<'de> for AppLanguage {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;
        Ok(match val.as_str() {
            Some("Arabic") | Some("ar") | Some("AR") => Self::Arabic,
            _ => Self::English,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum SourceMode {
    Local,
    Wallhaven,
    WallpaperEngine,
}

impl SourceMode {
    pub fn next(self) -> Self {
        match self {
            Self::Local => Self::Wallhaven,
            Self::Wallhaven => Self::WallpaperEngine,
            Self::WallpaperEngine => Self::Local,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Local => Self::WallpaperEngine,
            Self::Wallhaven => Self::Local,
            Self::WallpaperEngine => Self::Wallhaven,
        }
    }
}

impl<'de> Deserialize<'de> for SourceMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;
        Ok(match val.as_str() {
            Some("Local") => Self::Local,
            Some("Wallhaven") => Self::Wallhaven,
            Some("WallpaperEngine") => Self::WallpaperEngine,
            _ => Self::Local,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum WeMonitorMode {
    All,
    FollowGlobal,
    ActiveMonitor,
    PrimaryOnly,
}

impl WeMonitorMode {
    pub const ALL: &'static [WeMonitorMode] = &[
        Self::All,
        Self::FollowGlobal,
        Self::ActiveMonitor,
        Self::PrimaryOnly,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::All => "All Displays",
            Self::FollowGlobal => "Match Target",
            Self::ActiveMonitor => "Active Display",
            Self::PrimaryOnly => "Primary Only",
        }
    }
}

impl<'de> Deserialize<'de> for WeMonitorMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;
        Ok(match val.as_str() {
            Some("All") => Self::All,
            Some("FollowGlobal") => Self::FollowGlobal,
            Some("ActiveMonitor") => Self::ActiveMonitor,
            Some("PrimaryOnly") => Self::PrimaryOnly,
            _ => Self::All,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum SettingsTheme {
    Dark,
    OledDark,
    Light,
}

impl SettingsTheme {
    pub const ALL: &'static [SettingsTheme] = &[
        Self::Dark,
        Self::OledDark,
        Self::Light,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::OledDark => "OLED Dark",
            Self::Light => "Light",
        }
    }
}

impl<'de> Deserialize<'de> for SettingsTheme {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;
        Ok(match val.as_str() {
            Some("Dark") => Self::Dark,
            Some("OledDark") => Self::OledDark,
            Some("Light") => Self::Light,
            _ => Self::Dark,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ClockPreset {
    MondClassic,
    Editorial,
    GlassPill,
    StackedBold,
    MinimalLine,
}

impl ClockPreset {
    pub const ALL: &'static [ClockPreset] = &[
        Self::MondClassic,
        Self::Editorial,
        Self::GlassPill,
        Self::StackedBold,
        Self::MinimalLine,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::MondClassic => "Mond Classic",
            Self::Editorial => "Editorial",
            Self::GlassPill => "Soft Pill",
            Self::StackedBold => "Stacked Bold",
            Self::MinimalLine => "Minimal Line",
        }
    }
}

impl<'de> Deserialize<'de> for ClockPreset {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;
        Ok(match val.as_str() {
            Some("MondClassic") => Self::MondClassic,
            Some("Editorial") => Self::Editorial,
            Some("GlassPill") => Self::GlassPill,
            Some("StackedBold") => Self::StackedBold,
            Some("MinimalLine") => Self::MinimalLine,
            _ => Self::MondClassic,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ClockAlign {
    Left,
    Center,
    Right,
}

impl ClockAlign {
    pub const ALL: &'static [ClockAlign] = &[Self::Left, Self::Center, Self::Right];

    pub fn name(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Center => "Center",
            Self::Right => "Right",
        }
    }
}

impl<'de> Deserialize<'de> for ClockAlign {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;
        Ok(match val.as_str() {
            Some("Left") => Self::Left,
            Some("Right") => Self::Right,
            _ => Self::Center,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ClockMonitorMode {
    All,
    Primary,
    Specific,
}

impl ClockMonitorMode {
    pub const ALL: &'static [ClockMonitorMode] = &[Self::All, Self::Primary, Self::Specific];

    pub fn name(self) -> &'static str {
        match self {
            Self::All => "All Displays",
            Self::Primary => "Primary Only",
            Self::Specific => "Specific Display",
        }
    }
}

impl<'de> Deserialize<'de> for ClockMonitorMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;
        Ok(match val.as_str() {
            Some("Primary") => Self::Primary,
            Some("Specific") => Self::Specific,
            _ => Self::All,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ClockColorMode {
    AdaptiveAccent,
    PureWhite,
    WarmIvory,
    Custom,
}

impl ClockColorMode {
    pub const ALL: &'static [ClockColorMode] = &[
        Self::AdaptiveAccent,
        Self::PureWhite,
        Self::WarmIvory,
        Self::Custom,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::AdaptiveAccent => "Adaptive Accent",
            Self::PureWhite => "Pure White",
            Self::WarmIvory => "Warm Ivory",
            Self::Custom => "Custom Hex",
        }
    }
}

impl<'de> Deserialize<'de> for ClockColorMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;
        Ok(match val.as_str() {
            Some("PureWhite") => Self::PureWhite,
            Some("WarmIvory") => Self::WarmIvory,
            Some("Custom") => Self::Custom,
            _ => Self::AdaptiveAccent,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ClockLanguage {
    FollowApp,
    English,
    Arabic,
}

impl ClockLanguage {
    pub const ALL: &'static [ClockLanguage] = &[Self::FollowApp, Self::English, Self::Arabic];

    pub fn name(self) -> &'static str {
        match self {
            Self::FollowApp => "Follow App",
            Self::English => "English",
            Self::Arabic => "Arabic",
        }
    }

    pub fn resolve(self, app_lang: AppLanguage) -> AppLanguage {
        match self {
            Self::FollowApp => app_lang,
            Self::English => AppLanguage::English,
            Self::Arabic => AppLanguage::Arabic,
        }
    }
}

impl<'de> Deserialize<'de> for ClockLanguage {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;
        Ok(match val.as_str() {
            Some("English") => Self::English,
            Some("Arabic") => Self::Arabic,
            _ => Self::FollowApp,
        })
    }
}

/// Optional ultra-lightweight Adaptive Desktop Clock widget (0 MB / 0% CPU when disabled).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopClockConfig {
    pub enabled: bool,
    pub preset: ClockPreset,
    pub alignment: ClockAlign,
    pub monitor_mode: ClockMonitorMode,
    pub monitor_index: usize,
    pub sync_positions: bool,
    pub locked: bool,
    /// Shared position offset in DIPs from monitor center.
    pub offset_x: i32,
    pub offset_y: i32,
    /// Per-monitor offsets in DIPs keyed by stable monitor key (`"left,top"`).
    pub per_monitor_offsets: BTreeMap<String, [i32; 2]>,
    pub show_weekday: bool,
    pub show_date: bool,
    pub show_time: bool,
    pub time_24h: bool,
    pub show_seconds: bool,
    pub clock_lang: ClockLanguage,
    /// `"Auto"` picks the preset's curated typeface (e.g. Anurati / Segoe UI Light), or any installed font name.
    pub font_family: String,
    pub scale: f32,
    pub letter_spacing: f32,
    pub opacity: f32,
    pub shadow_strength: f32,
    pub color_mode: ClockColorMode,
    pub custom_color_hex: String,
    /// Signature Mond-inspired accent highlight on the first letter of the weekday.
    pub accent_first_letter: bool,
}

impl Default for DesktopClockConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: ClockPreset::MondClassic,
            alignment: ClockAlign::Center,
            monitor_mode: ClockMonitorMode::All,
            monitor_index: 0,
            sync_positions: true,
            locked: false,
            offset_x: 0,
            offset_y: -140,
            per_monitor_offsets: BTreeMap::new(),
            show_weekday: true,
            show_date: true,
            show_time: true,
            time_24h: false,
            show_seconds: false,
            clock_lang: ClockLanguage::FollowApp,
            font_family: "Auto".into(),
            scale: 1.0,
            letter_spacing: 1.0,
            opacity: 0.94,
            shadow_strength: 0.65,
            color_mode: ClockColorMode::AdaptiveAccent,
            custom_color_hex: "#FFFFFF".into(),
            accent_first_letter: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AccentPreset {
    SpectralIndigo,
    AuroraTeal,
    VioletPrism,
    RoseSunset,
    EmeraldGlow,
}

impl AccentPreset {
    pub const ALL: &'static [AccentPreset] = &[
        Self::SpectralIndigo,
        Self::AuroraTeal,
        Self::VioletPrism,
        Self::RoseSunset,
        Self::EmeraldGlow,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::SpectralIndigo => "Spectral Indigo",
            Self::AuroraTeal => "Aurora Teal",
            Self::VioletPrism => "Violet Prism",
            Self::RoseSunset => "Rose Sunset",
            Self::EmeraldGlow => "Emerald Glow",
        }
    }

    /// Returns `(primary_rgb, secondary_gradient_rgb)` tuned for dark surfaces.
    pub fn rgb_pair(self) -> ([u8; 3], [u8; 3]) {
        match self {
            Self::SpectralIndigo => ([122, 162, 247], [167, 139, 250]),
            Self::AuroraTeal => ([56, 189, 248], [45, 212, 191]),
            Self::VioletPrism => ([167, 139, 250], [244, 114, 182]),
            Self::RoseSunset => ([251, 113, 133], [245, 158, 11]),
            Self::EmeraldGlow => ([52, 211, 153], [56, 189, 248]),
        }
    }

    /// Returns `(primary_rgb, secondary_gradient_rgb)` darkened slightly for WCAG AA contrast on Light theme.
    pub fn rgb_pair_light(self) -> ([u8; 3], [u8; 3]) {
        match self {
            Self::SpectralIndigo => ([59, 108, 245], [116, 86, 232]),
            Self::AuroraTeal => ([14, 134, 196], [13, 148, 136]),
            Self::VioletPrism => ([124, 77, 232], [209, 63, 142]),
            Self::RoseSunset => ([218, 62, 92], [217, 119, 6]),
            Self::EmeraldGlow => ([16, 152, 104], [14, 134, 196]),
        }
    }

    /// Normalized `[r, g, b, 1.0]` accent for Direct3D / Direct2D Picker fallback accent.
    pub fn picker_rgba_f32(self) -> [f32; 4] {
        let ([r, g, b], _) = self.rgb_pair();
        [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
    }
}

impl<'de> Deserialize<'de> for AccentPreset {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;
        Ok(match val.as_str() {
            Some("SpectralIndigo") => Self::SpectralIndigo,
            Some("AuroraTeal") => Self::AuroraTeal,
            Some("VioletPrism") => Self::VioletPrism,
            Some("RoseSunset") => Self::RoseSunset,
            Some("EmeraldGlow") => Self::EmeraldGlow,
            _ => Self::SpectralIndigo,
        })
    }
}

/// Shareable look & motion preset (never contains API keys or personal folder paths).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallFlowPreset {
    pub settings_theme: SettingsTheme,
    pub accent_preset: AccentPreset,
    pub picker_style: PickerStyle,
    pub card_edges: CardEdges,
    pub backdrop_mode: BackdropMode,
    pub dynamic_accent: bool,
    pub subtle_card_polish: bool,
    pub show_picker_hints: bool,
    pub transition: TransitionKind,
    pub duration_secs: f32,
    pub origin: OriginKind,
    pub reduce_motion: bool,
    pub ui_sounds: bool,
}

impl Default for WallFlowPreset {
    fn default() -> Self {
        Self::from_config(&AppConfig::default())
    }
}

impl WallFlowPreset {
    pub fn from_config(cfg: &AppConfig) -> Self {
        Self {
            settings_theme: cfg.settings_theme,
            accent_preset: cfg.accent_preset,
            picker_style: cfg.picker_style,
            card_edges: cfg.card_edges,
            backdrop_mode: cfg.backdrop_mode,
            dynamic_accent: cfg.dynamic_accent,
            subtle_card_polish: cfg.subtle_card_polish,
            show_picker_hints: cfg.show_picker_hints,
            transition: cfg.transition,
            duration_secs: cfg.duration_secs,
            origin: cfg.origin,
            reduce_motion: cfg.reduce_motion,
            ui_sounds: cfg.ui_sounds,
        }
    }

    pub fn apply_to(&self, cfg: &mut AppConfig) {
        cfg.settings_theme = self.settings_theme;
        cfg.accent_preset = self.accent_preset;
        cfg.picker_style = self.picker_style;
        cfg.card_edges = self.card_edges;
        cfg.backdrop_mode = self.backdrop_mode;
        cfg.dynamic_accent = self.dynamic_accent;
        cfg.subtle_card_polish = self.subtle_card_polish;
        cfg.show_picker_hints = self.show_picker_hints;
        cfg.transition = self.transition;
        cfg.duration_secs = self.duration_secs.clamp(0.25, 2.0);
        cfg.origin = self.origin;
        cfg.reduce_motion = self.reduce_motion;
        cfg.ui_sounds = self.ui_sounds;
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedWindowsAccent {
    pub dwm_accent_color: Option<u32>,
    pub dwm_colorization_color: Option<u32>,
    pub dwm_colorization_afterglow: Option<u32>,
    pub explorer_accent_color_menu: Option<u32>,
    pub explorer_start_color_menu: Option<u32>,
    pub explorer_accent_palette: Option<Vec<u8>>,
}

/// Named workspace profile bundling a wallpaper folder, transition effect, and spectral accent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallpaperProfile {
    pub name: String,
    pub folder: String,
    pub transition: TransitionKind,
    pub accent_preset: AccentPreset,
}

impl Default for WallpaperProfile {
    fn default() -> Self {
        Self {
            name: String::new(),
            folder: String::new(),
            transition: TransitionKind::Expand,
            accent_preset: AccentPreset::SpectralIndigo,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub language: AppLanguage,
    pub settings_theme: SettingsTheme,
    pub accent_preset: AccentPreset,
    pub clock: DesktopClockConfig,
    pub wallpaper_folder: String,
    pub saved_folders: Vec<String>,
    pub source_mode: SourceMode,

    // Wallpaper Engine integration (0 RAM / 0 CPU when unused!)
    pub we_exe_path: String,
    pub we_monitor_mode: WeMonitorMode,
    pub we_include_defaults: bool,
    /// When switching back to a static Local/Wallhaven wallpaper across all monitors,
    /// completely exit Wallpaper Engine so it uses 0 MB RAM and 0% CPU/GPU.
    pub we_quit_on_static: bool,
    pub we_reveal_delay_ms: u32,
    pub we_custom_thumbs: BTreeMap<String, String>,

    // Wallhaven API (encrypted at rest via Windows DPAPI in `wallhaven_api_key_enc`)
    pub wallhaven_api_key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub wallhaven_api_key_enc: String,
    pub wallhaven_download_folder: String,
    pub wallhaven_sorting: String,
    pub wallhaven_categories: String,
    pub wallhaven_purity: String,
    pub wallhaven_query: String,

    // Transitions
    pub transition: TransitionKind,
    pub duration_secs: f32,
    pub origin: OriginKind,
    pub target_monitor: i32,

    // Picker
    pub picker_style: PickerStyle,
    pub card_edges: CardEdges,
    pub backdrop_mode: BackdropMode,
    pub dynamic_accent: bool,
    /// Subtle 3D tilt & soft mouse-follow light on the selected card (off under Reduce motion).
    pub subtle_card_polish: bool,
    /// Show bottom keyboard hint keycaps inside the picker (toggleable with `?`).
    pub show_picker_hints: bool,
    /// Optional whisper-quiet procedural UI sounds (off by default, 0 cost when off).
    pub ui_sounds: bool,
    /// Marks whether the 3-step bilingual (EN/AR) first-run guide has been dismissed.
    pub intro_seen: bool,
    /// Custom global hotkeys (e.g. "Alt+W", "Alt+Shift+W").
    pub hotkey_picker: String,
    pub hotkey_random: String,
    pub dim_opacity: f32,

    // Smart Automation
    pub auto_switch_minutes: u32,
    pub pause_when_fullscreen: bool,
    pub pause_on_battery: bool,
    pub pause_effects_in_game_battery: bool,
    pub use_day_night_folders: bool,
    pub day_start_hour: u8,
    pub night_start_hour: u8,
    pub day_folder: String,
    pub night_folder: String,

    // Performance & Motion
    pub instant_mode: bool,
    pub reduce_motion: bool,

    // Creative Features (each toggleable in Settings)
    pub feature_peek: bool,
    pub feature_undo: bool,
    pub feature_monitor_throw: bool,
    pub feature_color_mood: bool,
    pub feature_color_search: bool,
    pub feature_surprise_me: bool,
    pub feature_collections: bool,
    pub feature_history: bool,
    pub feature_drag_drop: bool,
    /// Opt-in: extract a color palette from the active wallpaper & export as JSON or Windows Terminal scheme.
    pub feature_palette_export: bool,
    /// Opt-in: Enter opens a full-screen preview before applying; press Enter again to apply or Esc to restore.
    pub feature_full_preview: bool,
    /// Opt-in: Ctrl+K / Ctrl+P opens a searchable command palette inside the picker.
    pub feature_command_palette: bool,
    /// Opt-in: enable custom global hotkey editing with live conflict detection.
    pub feature_custom_hotkeys: bool,
    /// Opt-in: named profiles bundling folder, transition effect, and accent preset.
    pub feature_profiles: bool,
    /// Opt-in: match the Windows accent color to each applied wallpaper (restorable).
    pub feature_accent_sync: bool,
    /// Exact original Windows accent registry values, captured once before the first sync.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_windows_accent: Option<SavedWindowsAccent>,

    // State
    pub favorites: Vec<String>,
    pub collections: Vec<String>,
    pub wallpaper_tags: BTreeMap<String, Vec<String>>,
    pub wallpaper_history: Vec<String>,
    pub profiles: Vec<WallpaperProfile>,
    pub active_profile: String,
    pub last_wallpaper: String,
    pub previous_wallpaper: String,
    pub last_we_wallpaper: String,
    /// Original source wallpaper path keyed by monitor top-left `"left,top"` so Alt+W open sync
    /// stays accurate per monitor even when Windows points to a transcoded `WallpaperCache` JPEG.
    pub last_wallpapers_by_monitor: BTreeMap<String, String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        let user_profile = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Users\\Public".into());
        let pics = PathBuf::from(&user_profile).join("Pictures");
        let wp = pics.join("Wallpapers");
        let default_local = if wp.exists() {
            wp
        } else if pics.exists() {
            pics.clone()
        } else {
            PathBuf::from("C:\\Windows\\Web\\Wallpaper")
        };
        let default_dl = pics.join("Tayf");

        Self {
            language: AppLanguage::English,
            settings_theme: SettingsTheme::Dark,
            accent_preset: AccentPreset::SpectralIndigo,
            clock: DesktopClockConfig::default(),
            wallpaper_folder: default_local.to_string_lossy().into_owned(),
            saved_folders: vec![default_local.to_string_lossy().into_owned()],
            source_mode: SourceMode::Local,
            we_exe_path: String::new(),
            we_monitor_mode: WeMonitorMode::All,
            we_include_defaults: false,
            we_quit_on_static: true,
            we_reveal_delay_ms: 350,
            we_custom_thumbs: BTreeMap::new(),
            wallhaven_api_key: String::new(),
            wallhaven_api_key_enc: String::new(),
            wallhaven_download_folder: default_dl.to_string_lossy().into_owned(),
            wallhaven_sorting: "toplist".into(),
            wallhaven_categories: "111".into(),
            wallhaven_purity: "100".into(),
            wallhaven_query: String::new(),
            transition: TransitionKind::Expand,
            duration_secs: 0.65,
            origin: OriginKind::Cursor,
            target_monitor: -1,
            picker_style: PickerStyle::Coverflow,
            card_edges: CardEdges::Clean,
            backdrop_mode: BackdropMode::Dimmed,
            dynamic_accent: true,
            subtle_card_polish: true,
            show_picker_hints: true,
            ui_sounds: false,
            intro_seen: false,
            hotkey_picker: "Alt+W".into(),
            hotkey_random: "Alt+Shift+W".into(),
            dim_opacity: 0.28,
            auto_switch_minutes: 0,
            pause_when_fullscreen: true,
            pause_on_battery: false,
            pause_effects_in_game_battery: false,
            use_day_night_folders: false,
            day_start_hour: 6,
            night_start_hour: 18,
            day_folder: String::new(),
            night_folder: String::new(),
            instant_mode: true,
            reduce_motion: false,
            feature_peek: true,
            feature_undo: true,
            feature_monitor_throw: true,
            feature_color_mood: true,
            feature_color_search: false,
            feature_surprise_me: true,
            feature_collections: false,
            feature_history: false,
            feature_drag_drop: false,
            feature_palette_export: false,
            feature_full_preview: false,
            feature_command_palette: false,
            feature_custom_hotkeys: false,
            feature_profiles: false,
            feature_accent_sync: false,
            saved_windows_accent: None,
            favorites: Vec::new(),
            collections: Vec::new(),
            wallpaper_tags: BTreeMap::new(),
            wallpaper_history: Vec::new(),
            profiles: Vec::new(),
            active_profile: String::new(),
            last_wallpaper: String::new(),
            previous_wallpaper: String::new(),
            last_we_wallpaper: String::new(),
            last_wallpapers_by_monitor: BTreeMap::new(),
        }
    }
}

struct ConfigLockGuard(Option<HANDLE>);

impl ConfigLockGuard {
    fn acquire() -> Self {
        let name = crate::win_util::to_wide_null(CONFIG_MUTEX_NAME);
        unsafe {
            if let Ok(h) = CreateMutexW(None, false, PCWSTR(name.as_ptr())) {
                let _ = WaitForSingleObject(h, 3000);
                return Self(Some(h));
            }
        }
        Self(None)
    }
}

impl Drop for ConfigLockGuard {
    fn drop(&mut self) {
        if let Some(h) = self.0.take() {
            unsafe {
                let _ = ReleaseMutex(h);
                let _ = CloseHandle(h);
            }
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        let appdata = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
        let tayf_path = PathBuf::from(&appdata).join("Tayf").join("config.json");
        // Seamless one-time migration from legacy WallFlow config if present (never deletes legacy).
        if !tayf_path.exists() {
            let legacy = PathBuf::from(&appdata).join("WallFlow").join("config.json");
            if legacy.is_file() {
                if let Some(parent) = tayf_path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = fs::copy(&legacy, &tayf_path);
            }
        }
        tayf_path
    }

    pub fn cache_dir() -> PathBuf {
        let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
        PathBuf::from(local).join("Tayf")
    }

    pub fn load() -> Self {
        Self::load_from_path(&Self::config_path())
    }

    /// Loads config from `path`. If the file exists but cannot be read or parsed as JSON,
    /// backs it up to `<path>.bak` before returning defaults so user data is never silently lost.
    pub fn load_from_path(path: &Path) -> Self {
        let _guard = ConfigLockGuard::acquire();
        Self::load_unlocked(path)
    }

    fn load_unlocked(path: &Path) -> Self {
        if !path.exists() {
            return Self::default();
        }
        match fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str::<Self>(text.trim_start_matches('\u{FEFF}')) {
                Ok(mut cfg) => {
                    if cfg.wallhaven_api_key.is_empty() && !cfg.wallhaven_api_key_enc.is_empty() {
                        if let Some(plain) =
                            crate::win_util::dpapi_decrypt_secret(&cfg.wallhaven_api_key_enc)
                        {
                            cfg.wallhaven_api_key = plain;
                        }
                    }
                    cfg
                }
                Err(_) => {
                    backup_corrupt_config(path);
                    Self::default()
                }
            },
            Err(_) => {
                backup_corrupt_config(path);
                Self::default()
            }
        }
    }

    /// Reloads the current disk config under a cross-process lock, merges ONLY the fields that
    /// changed relative to `baseline`, atomically writes via temp file + sync + rename, and
    /// advances `baseline` to the new saved snapshot.
    pub fn save_diff(&mut self, baseline: &mut AppConfig) {
        self.save_diff_to_path(&Self::config_path(), baseline);
    }

    pub fn save_diff_to_path(&mut self, path: &Path, baseline: &mut AppConfig) {
        let _guard = ConfigLockGuard::acquire();
        let disk = Self::load_unlocked(path);

        let Ok(serde_json::Value::Object(mut disk_map)) = serde_json::to_value(&disk) else {
            return;
        };
        let Ok(serde_json::Value::Object(base_map)) = serde_json::to_value(&*baseline) else {
            return;
        };
        let Ok(serde_json::Value::Object(cur_map)) = serde_json::to_value(&*self) else {
            return;
        };

        for (k, new_val) in &cur_map {
            if k == "wallhaven_api_key_enc" {
                continue;
            }
            if base_map.get(k) != Some(new_val) {
                disk_map.insert(k.clone(), new_val.clone());
            }
        }

        let mut merged: AppConfig = serde_json::from_value(serde_json::Value::Object(disk_map))
            .unwrap_or_else(|_| self.clone());
        // Always re-encrypt on disk write; keep decrypted key in memory for active session.
        merged.wallhaven_api_key_enc.clear();

        if write_json_atomic(path, &merged).is_ok() {
            *self = merged.clone();
            *baseline = merged;
        }
    }

    /// Convenience helper for updating a single field (e.g. `last_wallpaper`) without touching
    /// any other field on disk.
    pub fn update_on_disk<F: FnOnce(&mut AppConfig)>(f: F) -> AppConfig {
        Self::update_on_disk_at(&Self::config_path(), f)
    }

    pub fn update_on_disk_at<F: FnOnce(&mut AppConfig)>(path: &Path, f: F) -> AppConfig {
        let _guard = ConfigLockGuard::acquire();
        let mut disk = Self::load_unlocked(path);
        f(&mut disk);
        let _ = write_json_atomic(path, &disk);
        disk
    }

    pub fn is_favorite(&self, path: &str) -> bool {
        self.favorites.iter().any(|f| f.eq_ignore_ascii_case(path))
    }

    pub fn toggle_favorite_in_memory(&mut self, path: &str) -> bool {
        if let Some(idx) = self.favorites.iter().position(|f| f.eq_ignore_ascii_case(path)) {
            self.favorites.remove(idx);
            false
        } else {
            self.favorites.push(path.to_string());
            true
        }
    }

    pub fn add_collection(&mut self, raw_name: &str) -> bool {
        let name = raw_name.trim().trim_start_matches('#').trim();
        if name.is_empty() || name.len() > 32 {
            return false;
        }
        if self.collections.iter().any(|c| c.eq_ignore_ascii_case(name)) {
            return false;
        }
        if self.collections.len() >= 24 {
            return false;
        }
        self.collections.push(name.to_string());
        true
    }

    pub fn remove_collection(&mut self, name: &str) {
        self.collections.retain(|c| !c.eq_ignore_ascii_case(name));
        for tags in self.wallpaper_tags.values_mut() {
            tags.retain(|t| !t.eq_ignore_ascii_case(name));
        }
        self.wallpaper_tags.retain(|_, tags| !tags.is_empty());
    }

    fn tag_key(path: &str) -> String {
        path.trim().replace('/', "\\").to_ascii_lowercase()
    }

    pub fn tags_for_wallpaper(&self, path: &str) -> Vec<String> {
        self.wallpaper_tags
            .get(&Self::tag_key(path))
            .cloned()
            .unwrap_or_default()
    }

    pub fn wallpaper_has_tag(&self, path: &str, tag: &str) -> bool {
        self.wallpaper_tags
            .get(&Self::tag_key(path))
            .is_some_and(|tags| tags.iter().any(|t| t.eq_ignore_ascii_case(tag)))
    }

    pub fn toggle_wallpaper_tag(&mut self, path: &str, raw_tag: &str) -> bool {
        let tag = raw_tag.trim().trim_start_matches('#').trim();
        if tag.is_empty() {
            return false;
        }
        let key = Self::tag_key(path);
        let entry = self.wallpaper_tags.entry(key.clone()).or_default();
        if let Some(pos) = entry.iter().position(|t| t.eq_ignore_ascii_case(tag)) {
            entry.remove(pos);
            if entry.is_empty() {
                self.wallpaper_tags.remove(&key);
            }
            false
        } else {
            entry.push(tag.to_string());
            true
        }
    }

    pub fn collection_item_count(&self, name: &str) -> usize {
        self.wallpaper_tags
            .values()
            .filter(|tags| tags.iter().any(|t| t.eq_ignore_ascii_case(name)))
            .count()
    }

    /// Prepends `path` to recent wallpaper history (deduplicated case-insensitively, max 40 entries).
    /// No-op unless `feature_history` is enabled.
    pub fn record_wallpaper_history(&mut self, path: &str) {
        if !self.feature_history {
            return;
        }
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return;
        }
        self.wallpaper_history
            .retain(|p| !p.eq_ignore_ascii_case(trimmed));
        self.wallpaper_history.insert(0, trimmed.to_string());
        if self.wallpaper_history.len() > 40 {
            self.wallpaper_history.truncate(40);
        }
    }

    /// Remembers a wallpaper folder in `saved_folders` (capped at 9, case-insensitive deduplicated).
    pub fn remember_folder(&mut self, folder: &str) {
        let trimmed = folder.trim();
        if trimmed.is_empty() {
            return;
        }
        if !self
            .saved_folders
            .iter()
            .any(|f| f.eq_ignore_ascii_case(trimmed))
        {
            self.saved_folders.push(trimmed.to_string());
            if self.saved_folders.len() > 9 {
                self.saved_folders.remove(0);
            }
        }
    }

    pub fn remove_saved_folder(&mut self, folder: &str) {
        self.saved_folders
            .retain(|f| !f.eq_ignore_ascii_case(folder));
    }

    /// Saves or updates a named profile from the current `(wallpaper_folder, transition, accent_preset)`.
    pub fn upsert_profile_from_current(&mut self, raw_name: &str) -> bool {
        let name = raw_name.trim();
        if name.is_empty() || name.chars().count() > 32 {
            return false;
        }
        let prof = WallpaperProfile {
            name: name.to_string(),
            folder: self.wallpaper_folder.clone(),
            transition: self.transition,
            accent_preset: self.accent_preset,
        };
        if let Some(existing) = self
            .profiles
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(name))
        {
            *existing = prof;
        } else {
            if self.profiles.len() >= 12 {
                return false;
            }
            self.profiles.push(prof);
        }
        self.active_profile = name.to_string();
        true
    }

    /// Applies a saved profile (folder + transition + spectral accent) atomically.
    pub fn apply_profile(&mut self, name: &str) -> bool {
        let Some(prof) = self
            .profiles
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .cloned()
        else {
            return false;
        };
        if !prof.folder.trim().is_empty() {
            self.wallpaper_folder = prof.folder.clone();
            self.remember_folder(&prof.folder);
        }
        self.source_mode = SourceMode::Local;
        self.transition = prof.transition;
        self.accent_preset = prof.accent_preset;
        self.active_profile = prof.name;
        true
    }

    pub fn remove_profile(&mut self, name: &str) -> bool {
        let before = self.profiles.len();
        self.profiles.retain(|p| !p.name.eq_ignore_ascii_case(name));
        if self.active_profile.eq_ignore_ascii_case(name) {
            self.active_profile.clear();
        }
        self.profiles.len() != before
    }

    /// Cycles to the next saved profile and applies it, returning its name.
    pub fn cycle_next_profile(&mut self) -> Option<String> {
        if self.profiles.is_empty() {
            return None;
        }
        let next_idx = self
            .profiles
            .iter()
            .position(|p| p.name.eq_ignore_ascii_case(&self.active_profile))
            .map(|i| (i + 1) % self.profiles.len())
            .unwrap_or(0);
        let name = self.profiles[next_idx].name.clone();
        self.apply_profile(&name).then_some(name)
    }

    /// Exports full user settings as formatted JSON with ALL secrets (`wallhaven_api_key`,
    /// `wallhaven_api_key_enc`), machine-specific Windows accent snapshots, and transient
    /// wallpaper history strictly stripped.
    pub fn export_sanitized_json(&self) -> Result<String, String> {
        let mut clean = self.clone();
        clean.wallhaven_api_key.clear();
        clean.wallhaven_api_key_enc.clear();
        clean.saved_windows_accent = None;
        clean.last_wallpaper.clear();
        clean.previous_wallpaper.clear();
        clean.last_we_wallpaper.clear();
        clean.last_wallpapers_by_monitor.clear();
        clean.wallpaper_history.clear();

        let mut val = serde_json::to_value(&clean).map_err(|e| e.to_string())?;
        if let Some(obj) = val.as_object_mut() {
            obj.insert(
                "export_format".into(),
                serde_json::Value::String("tayf-settings-v1".into()),
            );
            obj.remove("wallhaven_api_key");
            obj.remove("wallhaven_api_key_enc");
            obj.remove("saved_windows_accent");
        }
        serde_json::to_string_pretty(&val).map_err(|e| e.to_string())
    }

    /// Imports either a full `tayf-settings-v1` settings export or a legacy `WallFlowPreset` JSON.
    /// Always preserves the local user's existing API keys and saved Windows accent backup.
    pub fn import_sanitized_json(&mut self, text: &str) -> Result<bool, String> {
        let val: serde_json::Value =
            serde_json::from_str(text.trim_start_matches('\u{FEFF}')).map_err(|e| e.to_string())?;
        let is_full = val
            .get("export_format")
            .and_then(|v| v.as_str())
            .is_some_and(|s| s == "tayf-settings-v1")
            || val.get("clock").is_some()
            || val.get("hotkey_picker").is_some();

        if is_full {
            let mut imported: AppConfig =
                serde_json::from_value(val).map_err(|e| e.to_string())?;
            // Preserve local secrets and machine-specific runtime state!
            imported.wallhaven_api_key = self.wallhaven_api_key.clone();
            imported.wallhaven_api_key_enc = self.wallhaven_api_key_enc.clone();
            imported.saved_windows_accent = self.saved_windows_accent.clone();
            imported.last_wallpaper = self.last_wallpaper.clone();
            imported.previous_wallpaper = self.previous_wallpaper.clone();
            imported.last_we_wallpaper = self.last_we_wallpaper.clone();
            imported.last_wallpapers_by_monitor = self.last_wallpapers_by_monitor.clone();
            imported.wallpaper_history = self.wallpaper_history.clone();
            imported.duration_secs = imported.duration_secs.clamp(0.25, 2.0);
            imported.day_start_hour %= 24;
            imported.night_start_hour %= 24;
            *self = imported;
            Ok(true)
        } else {
            let preset: WallFlowPreset =
                serde_json::from_value(val).map_err(|e| e.to_string())?;
            preset.apply_to(self);
            Ok(false)
        }
    }

    /// Returns `true` when `hour` (0..=23) falls inside the configured `[day_start_hour, night_start_hour)` window.
    pub fn is_daytime_hour(&self, hour: u8) -> bool {
        let d = self.day_start_hour % 24;
        let n = self.night_start_hour % 24;
        let h = hour % 24;
        if d == n {
            true
        } else if d < n {
            h >= d && h < n
        } else {
            h >= d || h < n
        }
    }
}

fn backup_corrupt_config(path: &Path) {
    let bak = path.with_extension("json.bak");
    let _ = fs::copy(path, &bak);
}

fn write_json_atomic(path: &Path, cfg: &AppConfig) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut disk_cfg = cfg.clone();
    if !disk_cfg.wallhaven_api_key.is_empty() {
        if let Some(enc) = crate::win_util::dpapi_encrypt_secret(&disk_cfg.wallhaven_api_key) {
            disk_cfg.wallhaven_api_key_enc = enc;
            disk_cfg.wallhaven_api_key.clear();
        }
    } else {
        disk_cfg.wallhaven_api_key_enc.clear();
    }
    let json = serde_json::to_string_pretty(&disk_cfg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let pid = std::process::id();
    let tmp = path.with_extension(format!("json.{pid}.tmp"));
    {
        let mut f = File::create(&tmp)?;
        f.write_all(json.as_bytes())?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Self-test verifying atomic writes, field-only diff merging, and corrupt config backup
/// in an isolated temporary folder (never touches the user's real config.json).
pub fn self_test_config_persistence() -> Result<(), String> {
    let dir = AppConfig::cache_dir().join("selftest_cfg_tmp");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| format!("mkdir: {e}"))?;
    let cfg_path = dir.join("config.json");

    // 1. Corrupt config must be backed up to config.json.bak before falling back to defaults.
    fs::write(&cfg_path, "{ broken json !!!").map_err(|e| format!("write corrupt: {e}"))?;
    let loaded = AppConfig::load_from_path(&cfg_path);
    let bak_path = cfg_path.with_extension("json.bak");
    if !bak_path.exists() {
        let _ = fs::remove_dir_all(&dir);
        return Err("Corrupt config.json was not backed up to config.json.bak".into());
    }
    if loaded.transition != TransitionKind::Expand {
        let _ = fs::remove_dir_all(&dir);
        return Err("Corrupt config did not fall back to default".into());
    }

    // 2. Two concurrent logical processes editing different fields must BOTH survive merge.
    let mut base_a = AppConfig::default();
    let mut proc_a = base_a.clone();
    proc_a.save_diff_to_path(&cfg_path, &mut base_a);

    let mut base_b = AppConfig::load_from_path(&cfg_path);
    let mut proc_b = base_b.clone();

    proc_a.wallpaper_folder = "C:\\Wallpapers\\FolderA".into();
    proc_a.save_diff_to_path(&cfg_path, &mut base_a);

    proc_b.favorites.push("C:\\Wallpapers\\fav1.jpg".into());
    proc_b.save_diff_to_path(&cfg_path, &mut base_b);

    let final_cfg = AppConfig::load_from_path(&cfg_path);

    if final_cfg.wallpaper_folder != "C:\\Wallpapers\\FolderA" {
        let _ = fs::remove_dir_all(&dir);
        return Err(format!("Process A edit was clobbered: {}", final_cfg.wallpaper_folder));
    }
    if !final_cfg.is_favorite("C:\\Wallpapers\\fav1.jpg") {
        let _ = fs::remove_dir_all(&dir);
        return Err("Process B edit was clobbered".into());
    }

    // 3. Old config containing removed picker style / transition variants must load cleanly
    //    with defaults for removed fields while preserving existing user settings.
    let legacy_path = dir.join("legacy.json");
    let legacy_json = r#"{
        "wallpaper_folder": "D:\\LegacyWallpapers",
        "wallhaven_api_key": "keep-this-key",
        "picker_style": "Radial",
        "transition": "Glitch",
        "removed_old_flag": true
    }"#;
    fs::write(&legacy_path, legacy_json).map_err(|e| format!("write legacy: {e}"))?;
    let legacy_cfg = AppConfig::load_from_path(&legacy_path);
    let legacy_bak_exists = legacy_path.with_extension("json.bak").exists();
    // 4. Verify DPAPI encryption at rest: saved config.json must NOT contain plaintext API key,
    //    and reloading must recover the exact original key transparently.
    let sec_path = dir.join("secret.json");
    let mut sec_base = AppConfig::default();
    let mut sec_cfg = sec_base.clone();
    sec_cfg.wallhaven_api_key = "test-secret-api-key-987654".into();
    sec_cfg.save_diff_to_path(&sec_path, &mut sec_base);
    let raw_disk = fs::read_to_string(&sec_path).unwrap_or_default();
    let reloaded_sec = AppConfig::load_from_path(&sec_path);
    let _ = fs::remove_dir_all(&dir);

    if raw_disk.contains("test-secret-api-key-987654") {
        return Err("Plaintext wallhaven_api_key leaked onto disk instead of DPAPI ciphertext".into());
    }
    if !raw_disk.contains("dpapi:") {
        return Err("DPAPI ciphertext prefix missing from saved config.json".into());
    }
    if reloaded_sec.wallhaven_api_key != "test-secret-api-key-987654" {
        return Err("DPAPI decryption failed to recover original API key".into());
    }

    if legacy_bak_exists {
        return Err("Valid legacy config with removed enum variants was wrongly treated as corrupt".into());
    }
    if legacy_cfg.picker_style != PickerStyle::Coverflow || legacy_cfg.transition != TransitionKind::Expand {
        return Err("Removed enum variants did not fall back to Coverflow / Expand defaults".into());
    }
    if legacy_cfg.wallpaper_folder != "D:\\LegacyWallpapers" || legacy_cfg.wallhaven_api_key != "keep-this-key" {
        return Err("Legacy config lost preserved user fields".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_roundtrip_strips_secrets_and_paths() {
        let src = AppConfig {
            wallpaper_folder: "D:\\Private\\SecretWallpapers".into(),
            wallhaven_api_key: "SUPER_SECRET_KEY_12345".into(),
            wallhaven_api_key_enc: "dpapi:AAAA".into(),
            picker_style: PickerStyle::Accordion,
            transition: TransitionKind::Ripple,
            card_edges: CardEdges::Framed,
            backdrop_mode: BackdropMode::Dimmed,
            ui_sounds: true,
            duration_secs: 0.4,
            ..AppConfig::default()
        };

        let preset = WallFlowPreset::from_config(&src);
        let json = serde_json::to_string_pretty(&preset).expect("serialize preset");
        assert!(!json.contains("SUPER_SECRET_KEY_12345"), "preset leaked API key");
        assert!(!json.contains("dpapi:"), "preset leaked encrypted API key");
        assert!(!json.contains("SecretWallpapers"), "preset leaked local folder");

        let parsed: WallFlowPreset = serde_json::from_str(&json).expect("deserialize preset");
        assert_eq!(parsed, preset);

        let mut dst = AppConfig {
            wallpaper_folder: "C:\\User\\KeepThis".into(),
            wallhaven_api_key: "KEEP_USER_KEY".into(),
            ..AppConfig::default()
        };
        parsed.apply_to(&mut dst);

        assert_eq!(dst.picker_style, PickerStyle::Accordion);
        assert_eq!(dst.transition, TransitionKind::Ripple);
        assert_eq!(dst.card_edges, CardEdges::Framed);
        assert_eq!(dst.backdrop_mode, BackdropMode::Dimmed);
        assert!(dst.ui_sounds);
        assert_eq!(dst.wallpaper_folder, "C:\\User\\KeepThis");
        assert_eq!(dst.wallhaven_api_key, "KEEP_USER_KEY");
    }

    #[test]
    fn day_night_schedule_handles_normal_and_wraparound_hours() {
        let mut cfg = AppConfig::default();
        assert_eq!((cfg.day_start_hour, cfg.night_start_hour), (6, 18));
        assert!(cfg.is_daytime_hour(6));
        assert!(cfg.is_daytime_hour(12));
        assert!(!cfg.is_daytime_hour(18));
        assert!(!cfg.is_daytime_hour(2));

        cfg.day_start_hour = 7;
        cfg.night_start_hour = 20;
        assert!(!cfg.is_daytime_hour(6));
        assert!(cfg.is_daytime_hour(19));
        assert!(!cfg.is_daytime_hour(20));

        // Wraparound (e.g. night-shift user: "day" 20:00..05:00)
        cfg.day_start_hour = 20;
        cfg.night_start_hour = 5;
        assert!(cfg.is_daytime_hour(22));
        assert!(cfg.is_daytime_hour(3));
        assert!(!cfg.is_daytime_hour(12));
    }

    #[test]
    fn collections_and_tags_add_toggle_and_remove_cleanly() {
        let mut cfg = AppConfig::default();
        assert!(!cfg.feature_collections, "new feature must be OFF by default");
        assert!(cfg.add_collection("Minimal"));
        assert!(!cfg.add_collection("minimal"), "duplicate case-insensitive rejected");
        assert!(cfg.add_collection("#Nature"));
        assert_eq!(cfg.collections, vec!["Minimal", "Nature"]);

        let wp = r"C:\Walls\Peak.jpg";
        assert!(cfg.toggle_wallpaper_tag(wp, "Minimal"));
        assert!(cfg.wallpaper_has_tag(r"c:/walls/peak.jpg", "minimal"));
        assert_eq!(cfg.collection_item_count("Minimal"), 1);

        cfg.remove_collection("Minimal");
        assert!(!cfg.wallpaper_has_tag(wp, "Minimal"));
        assert!(cfg.wallpaper_tags.is_empty());
    }

    #[test]
    fn wallpaper_history_is_opt_in_deduplicated_and_capped() {
        let mut cfg = AppConfig::default();
        assert!(!cfg.feature_history, "history must be OFF by default");
        cfg.record_wallpaper_history(r"C:\Walls\a.jpg");
        assert!(cfg.wallpaper_history.is_empty());

        cfg.feature_history = true;
        for i in 0..45 {
            cfg.record_wallpaper_history(&format!(r"C:\Walls\w{i}.jpg"));
        }
        assert_eq!(cfg.wallpaper_history.len(), 40);
        assert_eq!(cfg.wallpaper_history[0], r"C:\Walls\w44.jpg");
        cfg.record_wallpaper_history(r"c:\walls\w40.jpg");
        assert_eq!(cfg.wallpaper_history[0], r"c:\walls\w40.jpg");
        assert_eq!(cfg.wallpaper_history.len(), 40);
    }

    #[test]
    fn full_settings_export_import_strips_api_keys_and_preserves_local_secrets() {
        let mut src = AppConfig {
            language: AppLanguage::Arabic,
            settings_theme: SettingsTheme::OledDark,
            picker_style: PickerStyle::FilmRoll,
            transition: TransitionKind::Wave,
            hotkey_picker: "Ctrl+Alt+P".into(),
            day_start_hour: 7,
            night_start_hour: 19,
            feature_collections: true,
            wallhaven_api_key: "TOP_SECRET_API_KEY_XYZ".into(),
            wallhaven_api_key_enc: "dpapi:ENCRYPTED_SECRET".into(),
            ..AppConfig::default()
        };
        src.add_collection("Nature");

        let json = src.export_sanitized_json().expect("export settings");
        assert!(!json.contains("TOP_SECRET_API_KEY_XYZ"), "plaintext key leaked");
        assert!(!json.contains("dpapi:ENCRYPTED_SECRET"), "encrypted key leaked");
        assert!(json.contains("tayf-settings-v1"));

        let mut dst = AppConfig {
            wallhaven_api_key: "KEEP_DEST_SECRET".into(),
            wallhaven_api_key_enc: "dpapi:KEEP_DEST".into(),
            ..AppConfig::default()
        };
        let was_full = dst.import_sanitized_json(&json).expect("import full settings");
        assert!(was_full);
        assert_eq!(dst.language, AppLanguage::Arabic);
        assert_eq!(dst.settings_theme, SettingsTheme::OledDark);
        assert_eq!(dst.hotkey_picker, "Ctrl+Alt+P");
        assert_eq!(dst.day_start_hour, 7);
        assert_eq!(dst.night_start_hour, 19);
        assert_eq!(dst.collections, vec!["Nature"]);
        assert_eq!(dst.wallhaven_api_key, "KEEP_DEST_SECRET");
        assert_eq!(dst.wallhaven_api_key_enc, "dpapi:KEEP_DEST");

        // Legacy WallFlowPreset JSON must still import cleanly
        let legacy_preset_json = serde_json::to_string(&WallFlowPreset::from_config(&src)).unwrap();
        let mut dst2 = AppConfig::default();
        let was_full_2 = dst2
            .import_sanitized_json(&legacy_preset_json)
            .expect("import legacy preset");
        assert!(!was_full_2);
        assert_eq!(dst2.picker_style, PickerStyle::FilmRoll);
    }

    #[test]
    fn legacy_hyperglass_config_loads_cleanly_as_dark() {
        let old_json = r#"{
            "settings_theme": "Hyperglass",
            "hyperglass_material": "MicaAlt",
            "hyperglass_opacity": 0.24,
            "hyperglass_refraction": 0.68,
            "picker_hyperglass": true,
            "backdrop_mode": "Transparent",
            "transition": "Ripple"
        }"#;
        let cfg: AppConfig = serde_json::from_str(old_json).expect("old config must deserialize");
        assert_eq!(cfg.settings_theme, SettingsTheme::Dark);
        assert_eq!(cfg.backdrop_mode, BackdropMode::Dimmed);
        assert_eq!(cfg.transition, TransitionKind::Ripple);
    }

    #[test]
    fn profiles_save_apply_cycle_and_remove_cleanly() {
        let mut cfg = AppConfig::default();
        assert!(!cfg.feature_profiles, "profiles must be OFF by default");

        cfg.wallpaper_folder = r"C:\Walls\Work".into();
        cfg.transition = TransitionKind::Expand;
        cfg.accent_preset = AccentPreset::SpectralIndigo;
        assert!(cfg.upsert_profile_from_current("Work"));

        cfg.wallpaper_folder = r"C:\Walls\Gaming".into();
        cfg.transition = TransitionKind::Ripple;
        cfg.accent_preset = AccentPreset::RoseSunset;
        assert!(cfg.upsert_profile_from_current("Gaming"));
        assert_eq!(cfg.profiles.len(), 2);

        // Apply Work profile -> restores folder, transition, and accent
        assert!(cfg.apply_profile("work"));
        assert_eq!(cfg.wallpaper_folder, r"C:\Walls\Work");
        assert_eq!(cfg.transition, TransitionKind::Expand);
        assert_eq!(cfg.accent_preset, AccentPreset::SpectralIndigo);
        assert_eq!(cfg.active_profile, "Work");

        // Cycle advances to Gaming
        assert_eq!(cfg.cycle_next_profile().as_deref(), Some("Gaming"));
        assert_eq!(cfg.transition, TransitionKind::Ripple);
        assert_eq!(cfg.accent_preset, AccentPreset::RoseSunset);

        // Remove active profile clears active_profile cleanly
        assert!(cfg.remove_profile("Gaming"));
        assert!(cfg.active_profile.is_empty());
        assert_eq!(cfg.profiles.len(), 1);
    }
}
