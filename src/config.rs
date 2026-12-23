use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransitionKind {
    Circle = 0,
    Ripple = 1,
    Wave = 2,
    Diagonal = 3,
    Wipe = 4,
    Curtain = 5,
    Zoom = 6,
    Blinds = 7,
    Pixel = 8,
    Glitch = 9,
    Swirl = 10,
    Radial = 11,
    Diamond = 12,
    Split = 13,
    Burn = 14,
    Freeze = 15,
    Warp = 16,
    Breathe = 17,
    Random = 99,
}

impl TransitionKind {
    pub const ALL: &'static [TransitionKind] = &[
        Self::Ripple,
        Self::Circle,
        Self::Wave,
        Self::Diagonal,
        Self::Wipe,
        Self::Curtain,
        Self::Zoom,
        Self::Blinds,
        Self::Pixel,
        Self::Glitch,
        Self::Swirl,
        Self::Radial,
        Self::Diamond,
        Self::Split,
        Self::Burn,
        Self::Freeze,
        Self::Warp,
        Self::Breathe,
        Self::Random,
    ];

    pub const CONCRETE: &'static [TransitionKind] = &[
        Self::Ripple,
        Self::Circle,
        Self::Wave,
        Self::Diagonal,
        Self::Wipe,
        Self::Curtain,
        Self::Zoom,
        Self::Blinds,
        Self::Pixel,
        Self::Glitch,
        Self::Swirl,
        Self::Radial,
        Self::Diamond,
        Self::Split,
        Self::Burn,
        Self::Freeze,
        Self::Warp,
        Self::Breathe,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Circle => "Circle",
            Self::Ripple => "Ripple",
            Self::Wave => "Wave",
            Self::Diagonal => "Diagonal",
            Self::Wipe => "Wipe",
            Self::Curtain => "Curtain",
            Self::Zoom => "Zoom",
            Self::Blinds => "Blinds",
            Self::Pixel => "Pixel",
            Self::Glitch => "Glitch",
            Self::Swirl => "Swirl",
            Self::Radial => "Radial",
            Self::Diamond => "Diamond",
            Self::Split => "Split",
            Self::Burn => "Burn",
            Self::Freeze => "Freeze",
            Self::Warp => "Warp",
            Self::Breathe => "Breathe",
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EasingKind {
    SilkOut,
    SmoothInOut,
    SnappyExpo,
    Linear,
}

impl EasingKind {
    pub const ALL: &'static [EasingKind] = &[
        Self::SilkOut,
        Self::SmoothInOut,
        Self::SnappyExpo,
        Self::Linear,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::SilkOut => "Silk Out",
            Self::SmoothInOut => "In-Out",
            Self::SnappyExpo => "Snappy",
            Self::Linear => "Linear",
        }
    }

    pub fn evaluate(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::SmoothInOut => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
            Self::SnappyExpo => {
                if t >= 1.0 {
                    1.0
                } else {
                    1.0 - 2.0f32.powf(-9.5 * t)
                }
            }
            Self::SilkOut => 1.0 - (1.0 - t).powf(3.5),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OriginKind {
    Cursor,
    Center,
    TopLeft,
    BottomRight,
    RandomCorner,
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
            Self::RandomCorner => "Rand Corner",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PickerStyle {
    Orbit,
    Slant,
    Cards,
    Coverflow,
    Fan,
    Strip,
    Deck,
    Flow,
    Liquid,
    Cascade,
    Hexagons,
    Spiral,
    Fisheye,
    Tunnel,
    Radial,
}

impl PickerStyle {
    pub const NORMAL: &'static [PickerStyle] = &[
        Self::Orbit,
        Self::Cards,
        Self::Slant,
        Self::Coverflow,
        Self::Liquid,
        Self::Fan,
        Self::Strip,
        Self::Deck,
        Self::Flow,
        Self::Cascade,
    ];

    pub const FULLSCREEN: &'static [PickerStyle] = &[
        Self::Radial,
        Self::Tunnel,
        Self::Hexagons,
        Self::Spiral,
        Self::Fisheye,
    ];

    pub fn is_fullscreen(self) -> bool {
        Self::FULLSCREEN.contains(&self)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Orbit => "Orbit",
            Self::Slant => "Slant",
            Self::Cards => "Cards",
            Self::Coverflow => "Coverflow",
            Self::Fan => "Fan",
            Self::Strip => "Strip",
            Self::Deck => "Deck",
            Self::Flow => "Flow",
            Self::Liquid => "Liquid",
            Self::Cascade => "Cascade",
            Self::Hexagons => "Hexagons",
            Self::Spiral => "Spiral",
            Self::Fisheye => "Fisheye",
            Self::Tunnel => "Tunnel",
            Self::Radial => "Radial Fan",
        }
    }

    pub fn next_normal(self) -> Self {
        if let Some(idx) = Self::NORMAL.iter().position(|&s| s == self) {
            Self::NORMAL[(idx + 1) % Self::NORMAL.len()]
        } else {
            Self::NORMAL[0]
        }
    }

    pub fn prev_normal(self) -> Self {
        if let Some(idx) = Self::NORMAL.iter().position(|&s| s == self) {
            Self::NORMAL[(idx + Self::NORMAL.len() - 1) % Self::NORMAL.len()]
        } else {
            Self::NORMAL[0]
        }
    }

    pub fn next_fullscreen(self) -> Self {
        if let Some(idx) = Self::FULLSCREEN.iter().position(|&s| s == self) {
            Self::FULLSCREEN[(idx + 1) % Self::FULLSCREEN.len()]
        } else {
            Self::FULLSCREEN[0]
        }
    }

    pub fn prev_fullscreen(self) -> Self {
        if let Some(idx) = Self::FULLSCREEN.iter().position(|&s| s == self) {
            Self::FULLSCREEN[(idx + Self::FULLSCREEN.len() - 1) % Self::FULLSCREEN.len()]
        } else {
            Self::FULLSCREEN[0]
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceMode {
    Local,
    Wallhaven,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub wallpaper_folder: String,
    pub source_mode: SourceMode,

    // Wallhaven API
    pub wallhaven_api_key: String,
    pub wallhaven_download_folder: String,
    pub wallhaven_sorting: String,
    pub wallhaven_categories: String,
    pub wallhaven_purity: String,
    pub wallhaven_query: String,

    // GPU Shader Transitions
    pub transition: TransitionKind,
    pub duration_secs: f32,
    pub easing: EasingKind,
    pub origin: OriginKind,
    pub feather: f32,
    pub intensity: f32,
    pub flash_hold_ms: u32,
    pub target_monitor: i32, // -1 = All, 0 = M1, 1 = M2...

    // Floating Picker
    pub picker_style: PickerStyle,
    pub dynamic_accent: bool,
    pub dim_opacity: f32,

    // Smart Automation
    pub auto_switch_minutes: u32,
    pub pause_when_fullscreen: bool,
    pub use_day_night_folders: bool,
    pub day_folder: String,
    pub night_folder: String,

    // State
    pub favorites: Vec<String>,
    pub last_wallpaper: String,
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
        let default_dl = pics.join("WallFlow");

        Self {
            wallpaper_folder: default_local.to_string_lossy().into_owned(),
            source_mode: SourceMode::Local,
            wallhaven_api_key: String::new(),
            wallhaven_download_folder: default_dl.to_string_lossy().into_owned(),
            wallhaven_sorting: "toplist".into(),
            wallhaven_categories: "111".into(),
            wallhaven_purity: "100".into(),
            wallhaven_query: String::new(),
            transition: TransitionKind::Ripple,
            duration_secs: 0.65,
            easing: EasingKind::SilkOut,
            origin: OriginKind::Cursor,
            feather: 0.055,
            intensity: 1.0,
            flash_hold_ms: 420,
            target_monitor: -1,
            picker_style: PickerStyle::Orbit,
            dynamic_accent: true,
            dim_opacity: 0.36,
            auto_switch_minutes: 0,
            pause_when_fullscreen: true,
            use_day_night_folders: false,
            day_folder: String::new(),
            night_folder: String::new(),
            favorites: Vec::new(),
            last_wallpaper: String::new(),
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        let appdata = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
        PathBuf::from(appdata).join("WallFlow").join("config.json")
    }

    pub fn cache_dir() -> PathBuf {
        let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
        PathBuf::from(local).join("WallFlow")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<Self>(&text) {
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    pub fn is_favorite(&self, path: &str) -> bool {
        self.favorites.iter().any(|f| f.eq_ignore_ascii_case(path))
    }

    pub fn toggle_favorite(&mut self, path: &str) -> bool {
        if let Some(idx) = self.favorites.iter().position(|f| f.eq_ignore_ascii_case(path)) {
            self.favorites.remove(idx);
            self.save();
            false
        } else {
            self.favorites.push(path.to_string());
            self.save();
            true
        }
    }
}
