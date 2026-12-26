use crate::brand_icon::generate_brand_icon_rgba;
use crate::config::{
    AccentPreset, AppConfig, AppLanguage, BackdropMode, CardEdges, OriginKind, PickerStyle,
    SettingsTheme, TransitionKind, WallFlowPreset, WeMonitorMode,
};
use crate::daemon::{notify_daemon_reload_hotkeys, spawn_self};
use crate::i18n::{
    accent_preset_label, backdrop_label, card_edges_label, origin_label, settings_theme_label,
    shape_ar_for_egui, style_label, transition_label, ui_tr, ui_tr_wrap, we_monitor_mode_label,
    wh_sort_label,
};
use crate::motion::ease_out_cubic;
use crate::updater::{check_github_update, UpdateCheckResult, APP_VERSION};
use crate::wallhaven::search_wallhaven;
use crate::win_util::{
    apply_settings_window_dwm_theme, enum_monitors, is_startup_enabled, set_startup_enabled,
};
use eframe::egui;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Instant;

const CARD_RADIUS: f32 = 16.0;
const CONTROL_RADIUS: f32 = 10.0;
const BTN_MIN_H: f32 = 44.0;
const PAGE_TRANSITION_SECS: f32 = 0.14;

/// Semantic design tokens for the 4 Settings Studio themes (`Dark`, `OLED Dark`, `Light`, `Hyperglass`)
/// paired dynamically with the user's chosen `AccentPreset`.
#[derive(Clone, Copy, PartialEq, Eq)]
struct ThemePalette {
    is_light: bool,
    is_glass: bool,
    bg: egui::Color32,
    sidebar: egui::Color32,
    surface: egui::Color32,
    surface_hover: egui::Color32,
    well: egui::Color32,
    border: egui::Color32,
    border_subtle: egui::Color32,
    top_sheen: egui::Color32,
    text: egui::Color32,
    muted: egui::Color32,
    accent: egui::Color32,
    accent_alt: egui::Color32,
    accent_soft: egui::Color32,
    cta_text: egui::Color32,
    keycap_bg: egui::Color32,
    keycap_border: egui::Color32,
    ok: egui::Color32,
    err: egui::Color32,
}

impl ThemePalette {
    fn from_config(theme: SettingsTheme, preset: AccentPreset) -> Self {
        let is_light = theme == SettingsTheme::Light;
        let ([ar, ag, ab], [br, bg_c, bb]) = if is_light {
            preset.rgb_pair_light()
        } else {
            preset.rgb_pair()
        };
        let accent = egui::Color32::from_rgb(ar, ag, ab);
        let accent_alt = egui::Color32::from_rgb(br, bg_c, bb);

        match theme {
            SettingsTheme::Dark => Self {
                is_light: false,
                is_glass: false,
                bg: egui::Color32::from_rgb(10, 11, 15),
                sidebar: egui::Color32::from_rgb(15, 17, 23),
                surface: egui::Color32::from_rgb(21, 24, 33),
                surface_hover: egui::Color32::from_rgb(29, 33, 45),
                well: egui::Color32::from_rgb(13, 15, 20),
                border: egui::Color32::from_rgb(38, 43, 56),
                border_subtle: egui::Color32::from_rgb(29, 33, 44),
                top_sheen: egui::Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                text: egui::Color32::from_rgb(241, 243, 248),
                muted: egui::Color32::from_rgb(144, 153, 170),
                accent,
                accent_alt,
                accent_soft: mix_opaque(egui::Color32::from_rgb(21, 24, 33), accent, 0.20),
                cta_text: egui::Color32::from_rgb(10, 12, 18),
                keycap_bg: egui::Color32::from_rgb(24, 27, 36),
                keycap_border: egui::Color32::from_rgb(46, 52, 68),
                ok: egui::Color32::from_rgb(118, 214, 154),
                err: egui::Color32::from_rgb(242, 124, 142),
            },
            SettingsTheme::OledDark => Self {
                is_light: false,
                is_glass: false,
                bg: egui::Color32::from_rgb(0, 0, 0),
                sidebar: egui::Color32::from_rgb(4, 5, 7),
                surface: egui::Color32::from_rgb(10, 11, 15),
                surface_hover: egui::Color32::from_rgb(19, 22, 30),
                well: egui::Color32::from_rgb(0, 0, 0),
                border: egui::Color32::from_rgb(28, 32, 43),
                border_subtle: egui::Color32::from_rgb(20, 23, 31),
                top_sheen: egui::Color32::from_rgba_unmultiplied(255, 255, 255, 24),
                text: egui::Color32::from_rgb(248, 249, 252),
                muted: egui::Color32::from_rgb(142, 150, 166),
                accent,
                accent_alt,
                accent_soft: mix_opaque(egui::Color32::from_rgb(8, 9, 13), accent, 0.22),
                cta_text: egui::Color32::from_rgb(0, 0, 0),
                keycap_bg: egui::Color32::from_rgb(14, 16, 22),
                keycap_border: egui::Color32::from_rgb(34, 39, 52),
                ok: egui::Color32::from_rgb(112, 224, 156),
                err: egui::Color32::from_rgb(248, 118, 138),
            },
            SettingsTheme::Light => Self {
                is_light: true,
                is_glass: false,
                bg: egui::Color32::from_rgb(242, 244, 249),
                sidebar: egui::Color32::from_rgb(233, 238, 246),
                surface: egui::Color32::from_rgb(255, 255, 255),
                surface_hover: egui::Color32::from_rgb(244, 247, 252),
                well: egui::Color32::from_rgb(245, 247, 251),
                border: egui::Color32::from_rgb(214, 222, 236),
                border_subtle: egui::Color32::from_rgb(224, 230, 242),
                top_sheen: egui::Color32::from_rgba_unmultiplied(255, 255, 255, 190),
                text: egui::Color32::from_rgb(20, 24, 36),
                muted: egui::Color32::from_rgb(92, 102, 122),
                accent,
                accent_alt,
                accent_soft: mix_opaque(egui::Color32::from_rgb(255, 255, 255), accent, 0.13),
                cta_text: egui::Color32::from_rgb(255, 255, 255),
                keycap_bg: egui::Color32::from_rgb(246, 248, 252),
                keycap_border: egui::Color32::from_rgb(204, 213, 228),
                ok: egui::Color32::from_rgb(20, 138, 86),
                err: egui::Color32::from_rgb(206, 54, 78),
            },
            SettingsTheme::Hyperglass => Self {
                is_light: false,
                is_glass: true,
                bg: egui::Color32::from_rgb(9, 13, 26),
                sidebar: egui::Color32::from_rgba_unmultiplied(15, 21, 40, 196),
                surface: egui::Color32::from_rgba_unmultiplied(21, 30, 54, 174),
                surface_hover: egui::Color32::from_rgba_unmultiplied(32, 46, 78, 204),
                well: egui::Color32::from_rgba_unmultiplied(11, 16, 32, 185),
                border: egui::Color32::from_rgba_unmultiplied(168, 198, 255, 48),
                border_subtle: egui::Color32::from_rgba_unmultiplied(150, 185, 255, 34),
                top_sheen: egui::Color32::from_rgba_unmultiplied(235, 245, 255, 58),
                text: egui::Color32::from_rgb(244, 247, 255),
                muted: egui::Color32::from_rgb(162, 178, 208),
                accent,
                accent_alt,
                accent_soft: egui::Color32::from_rgba_unmultiplied(ar, ag, ab, 44),
                cta_text: egui::Color32::from_rgb(8, 12, 24),
                keycap_bg: egui::Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                keycap_border: egui::Color32::from_rgba_unmultiplied(210, 228, 255, 44),
                ok: egui::Color32::from_rgb(110, 231, 183),
                err: egui::Color32::from_rgb(251, 132, 152),
            },
        }
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Tab {
    Appearance,
    Library,
    Transitions,
    General,
}

impl Tab {
    const ALL: [Tab; 4] = [Tab::Appearance, Tab::Library, Tab::Transitions, Tab::General];

    fn label(self, lang: AppLanguage) -> String {
        match self {
            Tab::Appearance => ui_tr(lang, "Appearance", "المظهر"),
            Tab::Library => ui_tr(lang, "Library", "المكتبة"),
            Tab::Transitions => ui_tr(lang, "Transitions", "الانتقالات"),
            Tab::General => ui_tr(lang, "General", "عام"),
        }
    }

    fn next(self) -> Tab {
        match self {
            Tab::Appearance => Tab::Library,
            Tab::Library => Tab::Transitions,
            Tab::Transitions => Tab::General,
            Tab::General => Tab::Appearance,
        }
    }

    fn prev(self) -> Tab {
        match self {
            Tab::Appearance => Tab::General,
            Tab::Library => Tab::Appearance,
            Tab::Transitions => Tab::Library,
            Tab::General => Tab::Transitions,
        }
    }
}

struct SettingsApp {
    cfg: AppConfig,
    baseline_cfg: AppConfig,
    tab: Tab,
    page_anim_start: Instant,
    search_query: String,
    focus_search_next: bool,
    startup: bool,
    monitors: Vec<(u32, u32)>,
    brand_tex: egui::TextureHandle,
    applied_theme_key: Option<(SettingsTheme, AccentPreset)>,
    dwm_synced_theme: Option<SettingsTheme>,
    frames_seen: u32,
    api_status: String,
    api_ok: Option<bool>,
    api_testing: bool,
    api_rx: Option<Receiver<Result<usize, String>>>,
    update_status: String,
    update_ok: Option<bool>,
    update_checking: bool,
    update_url: Option<String>,
    update_rx: Option<Receiver<UpdateCheckResult>>,
    cache_status: String,
    accent_status: String,
    last_saved_at: Option<Instant>,
    we_detected_key: String,
    we_detected_exe: Option<std::path::PathBuf>,
    tile_hover_started: HashMap<u64, Instant>,
    toggle_anim: HashMap<u64, f32>,
    last_frame_time: Instant,
}

pub fn run_settings_window() {
    let cfg = AppConfig::load();
    let monitors: Vec<(u32, u32)> = enum_monitors()
        .iter()
        .map(|m| (m.width() as u32, m.height() as u32))
        .collect();

    let icon_rgba = generate_brand_icon_rgba(64);
    let window_icon = Arc::new(egui::IconData {
        rgba: icon_rgba.clone(),
        width: 64,
        height: 64,
    });
    let init_title = if cfg.language.is_arabic() {
        "طيف — الإعدادات"
    } else {
        "Tayf — Settings"
    };

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([980.0, 680.0])
            .with_min_inner_size([800.0, 560.0])
            .with_icon(window_icon)
            .with_title(init_title),
        ..Default::default()
    };

    let _ = eframe::run_native(
        init_title,
        native_options,
        Box::new(move |cc| {
            configure_fonts(&cc.egui_ctx);
            let pal = ThemePalette::from_config(cfg.settings_theme, cfg.accent_preset);
            apply_theme_visuals(&cc.egui_ctx, pal);
            let brand_img = egui::ColorImage::from_rgba_unmultiplied([64, 64], &icon_rgba);
            let brand_tex = cc.egui_ctx.load_texture(
                "tayf_brand_mark",
                brand_img,
                egui::TextureOptions::LINEAR,
            );
            let baseline_cfg = cfg.clone();
            let we_detected_key = cfg.we_exe_path.clone();
            let we_detected_exe = crate::wallpaper_engine::find_wallpaper_engine_exe(&we_detected_key);
            let applied_theme_key = Some((cfg.settings_theme, cfg.accent_preset));
            let now = Instant::now();
            Ok(Box::new(SettingsApp {
                cfg,
                baseline_cfg,
                tab: Tab::Appearance,
                page_anim_start: now,
                search_query: String::new(),
                focus_search_next: false,
                startup: is_startup_enabled(),
                monitors,
                brand_tex,
                applied_theme_key,
                dwm_synced_theme: None,
                frames_seen: 0,
                api_status: String::new(),
                api_ok: None,
                api_testing: false,
                api_rx: None,
                update_status: String::new(),
                update_ok: None,
                update_checking: false,
                update_url: None,
                update_rx: None,
                cache_status: String::new(),
                accent_status: String::new(),
                last_saved_at: None,
                we_detected_key,
                we_detected_exe,
                tile_hover_started: HashMap::new(),
                toggle_anim: HashMap::new(),
                last_frame_time: now,
            }))
        }),
    );
}

fn configure_fonts(ctx: &egui::Context) {
    let segoe_path = Path::new("C:\\Windows\\Fonts\\segoeui.ttf");
    let semibold_path = Path::new("C:\\Windows\\Fonts\\seguisb.ttf");
    let tahoma_path = Path::new("C:\\Windows\\Fonts\\tahoma.ttf");
    let tahoma_bold_path = Path::new("C:\\Windows\\Fonts\\tahomabd.ttf");
    let mut fonts = egui::FontDefinitions::default();
    let mut loaded_any = false;

    let mut prop_prefix: Vec<String> = Vec::new();
    if let Ok(bytes) = fs::read(segoe_path) {
        fonts
            .font_data
            .insert("segoe_ui".into(), egui::FontData::from_owned(bytes));
        prop_prefix.push("segoe_ui".into());
        loaded_any = true;
    }
    if let Ok(bytes) = fs::read(tahoma_path) {
        fonts
            .font_data
            .insert("tahoma".into(), egui::FontData::from_owned(bytes));
        prop_prefix.push("tahoma".into());
        loaded_any = true;
    }
    if let Some(prop) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        for (i, name) in prop_prefix.iter().enumerate() {
            prop.insert(i, name.clone());
        }
    }

    let mut sb_list = Vec::new();
    if let Ok(bytes) = fs::read(semibold_path) {
        fonts
            .font_data
            .insert("segoe_ui_semibold".into(), egui::FontData::from_owned(bytes));
        sb_list.push("segoe_ui_semibold".into());
        loaded_any = true;
    }
    if let Ok(bytes) = fs::read(tahoma_bold_path) {
        fonts
            .font_data
            .insert("tahoma_bold".into(), egui::FontData::from_owned(bytes));
        sb_list.push("tahoma_bold".into());
        loaded_any = true;
    }
    for name in &prop_prefix {
        if !sb_list.contains(name) {
            sb_list.push(name.clone());
        }
    }
    if let Some(prop) = fonts.families.get(&egui::FontFamily::Proportional) {
        for f in prop {
            if !sb_list.contains(f) {
                sb_list.push(f.clone());
            }
        }
    }
    fonts
        .families
        .insert(egui::FontFamily::Name("semibold".into()), sb_list);

    if loaded_any {
        ctx.set_fonts(fonts);
    }
}

fn apply_theme_visuals(ctx: &egui::Context, pal: ThemePalette) {
    let mut visuals = if pal.is_light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    visuals.window_fill = pal.bg;
    visuals.panel_fill = pal.bg;
    visuals.extreme_bg_color = pal.well;
    visuals.faint_bg_color = pal.surface;
    visuals.override_text_color = Some(pal.text);

    visuals.selection.bg_fill = pal.accent_soft;
    visuals.selection.stroke = egui::Stroke::new(1.5_f32, pal.accent);

    visuals.widgets.noninteractive.bg_fill = pal.surface;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, pal.border);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, pal.text);
    visuals.widgets.noninteractive.rounding = egui::Rounding::same(CONTROL_RADIUS);

    visuals.widgets.inactive.bg_fill = pal.well;
    visuals.widgets.inactive.weak_bg_fill = pal.well;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, pal.border);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, pal.text);
    visuals.widgets.inactive.rounding = egui::Rounding::same(CONTROL_RADIUS);

    visuals.widgets.hovered.bg_fill = pal.surface_hover;
    visuals.widgets.hovered.weak_bg_fill = pal.surface_hover;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, pal.accent);
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, pal.text);
    visuals.widgets.hovered.rounding = egui::Rounding::same(CONTROL_RADIUS);

    visuals.widgets.active.bg_fill = pal.accent_soft;
    visuals.widgets.active.weak_bg_fill = pal.accent_soft;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.2_f32, pal.accent);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, pal.text);
    visuals.widgets.active.rounding = egui::Rounding::same(CONTROL_RADIUS);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 14.0);
    style.spacing.button_padding = egui::vec2(14.0, 10.0);
    style.spacing.interact_size.y = BTN_MIN_H;
    style.interaction.selectable_labels = false;
    ctx.set_style(style);
}

fn hash_key(s: &str) -> u64 {
    let mut h = 14695981039346656037u64;
    for b in s.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(1099511628211);
    }
    h
}

pub(crate) fn settings_card_matches(query: &str, haystack: &str) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return true;
    }
    let hay = haystack.to_ascii_lowercase();
    q.to_ascii_lowercase()
        .split_whitespace()
        .all(|tok| hay.contains(tok))
}

impl eframe::App for SettingsApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let dt = (now - self.last_frame_time).as_secs_f32().clamp(0.001, 0.05);
        self.last_frame_time = now;
        self.frames_seen = self.frames_seen.saturating_add(1);

        let pal = ThemePalette::from_config(self.cfg.settings_theme, self.cfg.accent_preset);
        let cur_theme_key = (self.cfg.settings_theme, self.cfg.accent_preset);
        if self.applied_theme_key != Some(cur_theme_key) {
            apply_theme_visuals(ctx, pal);
            self.applied_theme_key = Some(cur_theme_key);
        }
        // Sync native Windows 11 DWM titlebar color once window is visible (frame 2) and on any theme change.
        if self.frames_seen >= 2 && self.dwm_synced_theme != Some(self.cfg.settings_theme) {
            apply_settings_window_dwm_theme(self.cfg.settings_theme);
            self.dwm_synced_theme = Some(self.cfg.settings_theme);
        }

        let mut dirty = false;
        let mut needs_repaint = false;

        // Global keyboard shortcuts (Ctrl+F search, Ctrl+1..4 tabs, Alt+Up/Down cycle, Esc clear/close)
        let wants_kb = ctx.wants_keyboard_input();
        ctx.input(|i| {
            if (i.modifiers.ctrl && i.key_pressed(egui::Key::F))
                || (!wants_kb && i.key_pressed(egui::Key::Slash))
            {
                self.focus_search_next = true;
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::Num1) {
                self.switch_tab(Tab::Appearance);
            } else if i.modifiers.ctrl && i.key_pressed(egui::Key::Num2) {
                self.switch_tab(Tab::Library);
            } else if i.modifiers.ctrl && i.key_pressed(egui::Key::Num3) {
                self.switch_tab(Tab::Transitions);
            } else if i.modifiers.ctrl && i.key_pressed(egui::Key::Num4) {
                self.switch_tab(Tab::General);
            } else if i.modifiers.alt && i.key_pressed(egui::Key::ArrowDown) {
                self.switch_tab(self.tab.next());
            } else if i.modifiers.alt && i.key_pressed(egui::Key::ArrowUp) {
                self.switch_tab(self.tab.prev());
            }
            if i.key_pressed(egui::Key::Escape) {
                if !self.search_query.is_empty() {
                    self.search_query.clear();
                } else {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        });

        // Poll background Wallhaven API test
        if let Some(ref rx) = self.api_rx {
            match rx.try_recv() {
                Ok(Ok(n)) => {
                    self.api_status = ui_tr(
                        self.cfg.language,
                        &format!("Connected. Found {n} wallpapers."),
                        &format!("تم الاتصال بنجاح. تم العثور على {n} خلفية."),
                    );
                    self.api_ok = Some(true);
                    self.api_testing = false;
                    self.api_rx = None;
                }
                Ok(Err(e)) => {
                    self.api_status = e;
                    self.api_ok = Some(false);
                    self.api_testing = false;
                    self.api_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => needs_repaint = true,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.api_testing = false;
                    self.api_rx = None;
                }
            }
        }

        // Poll background GitHub release update check
        if let Some(ref rx) = self.update_rx {
            match rx.try_recv() {
                Ok(UpdateCheckResult::UpToDate { current }) => {
                    self.update_status = ui_tr(
                        self.cfg.language,
                        &format!("You're up to date (v{current})."),
                        &format!("لديك أحدث إصدار (v{current})."),
                    );
                    self.update_ok = Some(true);
                    self.update_url = None;
                    self.update_checking = false;
                    self.update_rx = None;
                }
                Ok(UpdateCheckResult::UpdateAvailable { latest, release_url }) => {
                    self.update_status = ui_tr(
                        self.cfg.language,
                        &format!("New release available: v{latest}"),
                        &format!("يتوفر إصدار جديد: v{latest}"),
                    );
                    self.update_ok = Some(true);
                    self.update_url = Some(release_url);
                    self.update_checking = false;
                    self.update_rx = None;
                }
                Ok(UpdateCheckResult::Error(msg)) => {
                    self.update_status = msg;
                    self.update_ok = Some(false);
                    self.update_url = None;
                    self.update_checking = false;
                    self.update_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => needs_repaint = true,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.update_checking = false;
                    self.update_rx = None;
                }
            }
        }

        // Paint ambient window backdrop underneath panels (Hyperglass spectral liquid aurora OR subtle Dark aura)
        let screen = ctx.screen_rect();
        let bg_painter = ctx.layer_painter(egui::LayerId::background());
        paint_window_backdrop(&bg_painter, screen, self.cfg.settings_theme, pal);

        let page_t = if self.cfg.reduce_motion {
            1.0
        } else {
            let raw = (self.page_anim_start.elapsed().as_secs_f32() / PAGE_TRANSITION_SECS)
                .clamp(0.0, 1.0);
            if raw < 1.0 {
                needs_repaint = true;
            }
            ease_out_cubic(raw)
        };

        let recently_saved = self
            .last_saved_at
            .is_some_and(|t| t.elapsed().as_secs_f32() < 1.6);
        if recently_saved {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }

        // Sleek left icon sidebar
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(240.0)
            .frame(
                egui::Frame::none()
                    .fill(pal.sidebar)
                    .stroke(egui::Stroke::new(1.0_f32, pal.border_subtle))
                    .inner_margin(egui::Margin::symmetric(16.0, 18.0)),
            )
            .show(ctx, |ui| {
                let lang = self.cfg.language;
                // Brand header — Tayf (طيف)
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.add(
                        egui::Image::new((self.brand_tex.id(), egui::vec2(40.0, 40.0)))
                            .fit_to_exact_size(egui::vec2(40.0, 40.0)),
                    );
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(ui_tr(lang, "Tayf", "طيف"))
                                    .family(egui::FontFamily::Name("semibold".into()))
                                    .size(21.0)
                                    .color(pal.text),
                            );
                            ui.label(
                                egui::RichText::new(ui_tr(lang, "طيف", "Tayf"))
                                    .size(13.0)
                                    .color(pal.muted),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            egui::Frame::none()
                                .fill(pal.accent_soft)
                                .stroke(egui::Stroke::new(1.0_f32, pal.accent.linear_multiply(0.45)))
                                .rounding(egui::Rounding::same(6.0))
                                .inner_margin(egui::Margin::symmetric(6.0, 1.0))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(format!("v{APP_VERSION}"))
                                            .size(10.5)
                                            .strong()
                                            .color(pal.accent),
                                    );
                                });
                            let toggle_lbl = if lang.is_arabic() {
                                "EN".to_string()
                            } else {
                                ui_tr(AppLanguage::Arabic, "AR", "عربي")
                            };
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(toggle_lbl)
                                            .size(10.5)
                                            .color(pal.text),
                                    )
                                    .fill(pal.well)
                                    .stroke(egui::Stroke::new(1.0_f32, pal.border))
                                    .rounding(egui::Rounding::same(6.0))
                                    .min_size(egui::vec2(38.0, 20.0)),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.cfg.language = if lang.is_arabic() {
                                    AppLanguage::English
                                } else {
                                    AppLanguage::Arabic
                                };
                                ctx.send_viewport_cmd(egui::ViewportCommand::Title(
                                    if self.cfg.language.is_arabic() {
                                        "طيف — الإعدادات".into()
                                    } else {
                                        "Tayf — Settings".into()
                                    },
                                ));
                                dirty = true;
                            }
                        });
                    });
                });

                ui.add_space(16.0);

                // Quick settings search box (Ctrl+F)
                let search_id = egui::Id::new("settings_search_input");
                egui::Frame::none()
                    .fill(pal.well)
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        if self.search_query.is_empty() {
                            pal.border
                        } else {
                            pal.accent
                        },
                    ))
                    .rounding(egui::Rounding::same(CONTROL_RADIUS))
                    .inner_margin(egui::Margin::symmetric(10.0, 4.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (icon_rect, _) =
                                ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                            draw_search_icon(ui.painter(), icon_rect, pal.muted);
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.search_query)
                                    .id(search_id)
                                    .frame(false)
                                    .hint_text(ui_tr(lang, "Search (Ctrl+F)", "بحث (Ctrl+F)"))
                                    .desired_width(148.0),
                            );
                            if self.focus_search_next {
                                resp.request_focus();
                                self.focus_search_next = false;
                            }
                            if !self.search_query.is_empty()
                                && ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("×").size(14.0).color(pal.muted),
                                        )
                                        .frame(false)
                                        .min_size(egui::vec2(18.0, 18.0)),
                                    )
                                    .clicked()
                            {
                                self.search_query.clear();
                            }
                        });
                    });

                ui.add_space(14.0);
                let align_hdr = if lang.is_arabic() {
                    egui::Align::Max
                } else {
                    egui::Align::Min
                };
                ui.with_layout(egui::Layout::top_down(align_hdr), |ui| {
                    ui.label(
                        egui::RichText::new(ui_tr(lang, "STUDIO", "الأقسام"))
                            .size(10.5)
                            .strong()
                            .color(pal.muted),
                    );
                });
                ui.add_space(4.0);

                let searching = !self.search_query.trim().is_empty();
                for (idx, t) in Tab::ALL.into_iter().enumerate() {
                    let selected = !searching && self.tab == t;
                    if self.sidebar_nav_item(ui, pal, t, idx + 1, selected).clicked() {
                        self.search_query.clear();
                        self.switch_tab(t);
                    }
                }

                // Bottom footer: quick theme indicator + autosave + Gradient Open Tayf CTA
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    ui.add_space(2.0);
                    let open_lbl = ui_tr(
                        lang,
                        &format!("Open Tayf  ({})", self.cfg.hotkey_picker),
                        &format!("فتح طيف  ({})", self.cfg.hotkey_picker),
                    );
                    if gradient_cta_button(ui, pal, &open_lbl, 208.0).clicked() {
                        self.cfg.save_diff(&mut self.baseline_cfg);
                        spawn_self("--picker");
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let dot_col = if recently_saved { pal.ok } else { pal.muted };
                        let (dot_r, _) =
                            ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot_r.center(), 3.0, dot_col);
                        let lbl = if recently_saved {
                            ui_tr(lang, "Saved", "تم الحفظ")
                        } else {
                            ui_tr(lang, "Autosave active", "الحفظ التلقائي مفعل")
                        };
                        ui.label(egui::RichText::new(lbl).size(11.5).color(dot_col));
                    });
                });
            });

        // Main scrollable content panel (transparent fill so Hyperglass/Dark ambient canvas breathes!)
        let query = self.search_query.trim().to_string();
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(egui::Color32::TRANSPARENT)
                    .inner_margin(egui::Margin::symmetric(28.0, 24.0)),
            )
            .show(ctx, |ui| {
                let glide_y = (1.0 - page_t) * 8.0;
                if glide_y > 0.05 {
                    ui.add_space(glide_y);
                }
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width());
                        if !query.is_empty() {
                            dirty |= self.ui_search_results(ui, pal, &query, dt, &mut needs_repaint);
                        } else {
                            match self.tab {
                                Tab::Appearance => {
                                    dirty |= self.ui_appearance(ui, pal, "", dt, &mut needs_repaint)
                                }
                                Tab::Library => {
                                    dirty |= self.ui_library(ui, pal, "", dt, &mut needs_repaint)
                                }
                                Tab::Transitions => {
                                    dirty |= self.ui_transitions(ui, pal, "", &mut needs_repaint)
                                }
                                Tab::General => {
                                    dirty |= self.ui_general(ui, pal, "", dt, &mut needs_repaint)
                                }
                            }
                        }
                        ui.add_space(18.0);
                    });
            });

        if dirty {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(
                if self.cfg.language.is_arabic() {
                    "طيف — الإعدادات".into()
                } else {
                    "Tayf — Settings".into()
                },
            ));
            self.cfg.save_diff(&mut self.baseline_cfg);
            self.last_saved_at = Some(Instant::now());
            // Immediately apply visual & DWM theme changes on the next frame
            let next_pal = ThemePalette::from_config(self.cfg.settings_theme, self.cfg.accent_preset);
            if self.applied_theme_key != Some((self.cfg.settings_theme, self.cfg.accent_preset)) {
                apply_theme_visuals(ctx, next_pal);
                self.applied_theme_key = Some((self.cfg.settings_theme, self.cfg.accent_preset));
                needs_repaint = true;
            }
            if self.dwm_synced_theme != Some(self.cfg.settings_theme) {
                apply_settings_window_dwm_theme(self.cfg.settings_theme);
                self.dwm_synced_theme = Some(self.cfg.settings_theme);
            }
        }
        if needs_repaint {
            ctx.request_repaint();
        }
    }
}

impl SettingsApp {
    fn switch_tab(&mut self, next: Tab) {
        if self.tab != next {
            self.tab = next;
            self.page_anim_start = Instant::now();
        }
    }

    fn sidebar_nav_item(
        &self,
        ui: &mut egui::Ui,
        pal: ThemePalette,
        tab: Tab,
        shortcut_num: usize,
        selected: bool,
    ) -> egui::Response {
        let size = egui::vec2(208.0, BTN_MIN_H);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        let hovered = resp.hovered();
        let focused = resp.has_focus();

        let bg = if selected {
            pal.accent_soft
        } else if hovered {
            pal.surface_hover
        } else {
            egui::Color32::TRANSPARENT
        };
        let border = if focused {
            egui::Stroke::new(1.5_f32, pal.accent)
        } else if selected {
            egui::Stroke::new(1.0_f32, pal.accent.linear_multiply(0.55))
        } else {
            egui::Stroke::NONE
        };

        let painter = ui.painter();
        painter.rect(rect, egui::Rounding::same(CONTROL_RADIUS), bg, border);

        // 3 px Fluent left/right accent pill on active tab (respects RTL)
        let rtl = self.cfg.language.is_arabic();
        if selected {
            let pill = if rtl {
                egui::Rect::from_min_max(
                    egui::pos2(rect.right() - 7.0, rect.top() + 10.0),
                    egui::pos2(rect.right() - 4.0, rect.bottom() - 10.0),
                )
            } else {
                egui::Rect::from_min_max(
                    egui::pos2(rect.left() + 4.0, rect.top() + 10.0),
                    egui::pos2(rect.left() + 7.0, rect.bottom() - 10.0),
                )
            };
            painter.rect_filled(pill, egui::Rounding::same(2.0), pal.accent);
        }

        let fg = if selected || hovered { pal.text } else { pal.muted };
        let icon_color = if selected { pal.accent } else { fg };
        let icon_x = if rtl { rect.right() - 26.0 } else { rect.left() + 26.0 };
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(icon_x, rect.center().y),
            egui::vec2(16.0, 16.0),
        );
        draw_tab_icon(painter, tab, icon_rect, icon_color);

        let font = egui::FontId::new(
            14.0,
            if selected {
                egui::FontFamily::Name("semibold".into())
            } else {
                egui::FontFamily::Proportional
            },
        );
        if rtl {
            painter.text(
                egui::pos2(rect.right() - 44.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                tab.label(self.cfg.language),
                font,
                fg,
            );
        } else {
            painter.text(
                egui::pos2(rect.left() + 44.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                tab.label(self.cfg.language),
                font,
                fg,
            );
        }

        // Physical Raycast-style keycap badge
        let kc_cx = if rtl { rect.left() + 22.0 } else { rect.right() - 22.0 };
        let kc_rect = egui::Rect::from_center_size(
            egui::pos2(kc_cx, rect.center().y),
            egui::vec2(26.0, 20.0),
        );
        painter.rect(
            kc_rect,
            egui::Rounding::same(5.0),
            pal.keycap_bg,
            egui::Stroke::new(1.0_f32, pal.keycap_border),
        );
        painter.text(
            kc_rect.center(),
            egui::Align2::CENTER_CENTER,
            format!("^{shortcut_num}"),
            egui::FontId::proportional(10.0),
            pal.muted,
        );

        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    fn show_card(ui: &mut egui::Ui, pal: ThemePalette, add_contents: impl FnOnce(&mut egui::Ui)) {
        let shadow = if pal.is_light {
            egui::epaint::Shadow {
                offset: egui::vec2(0.0, 4.0),
                blur: 14.0,
                spread: 0.0,
                color: egui::Color32::from_rgba_unmultiplied(15, 25, 45, 14),
            }
        } else if pal.is_glass {
            egui::epaint::Shadow {
                offset: egui::vec2(0.0, 10.0),
                blur: 24.0,
                spread: 0.0,
                color: egui::Color32::from_rgba_unmultiplied(2, 5, 16, 110),
            }
        } else {
            egui::epaint::Shadow::NONE
        };
        let frame = egui::Frame::none()
            .fill(pal.surface)
            .stroke(egui::Stroke::new(1.0_f32, pal.border))
            .rounding(egui::Rounding::same(CARD_RADIUS))
            .shadow(shadow)
            .inner_margin(egui::Margin::same(18.0));

        let resp = frame.show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            add_contents(ui);
        });
        // Crisp 1 px Raycast/Hyperglass specular top hairline along the card roof
        let r = resp.response.rect;
        let inset = CARD_RADIUS * 0.72;
        if r.width() > inset * 2.0 + 8.0 {
            ui.painter().line_segment(
                [
                    egui::pos2(r.left() + inset, r.top() + 1.0),
                    egui::pos2(r.right() - inset, r.top() + 1.0),
                ],
                egui::Stroke::new(1.0_f32, pal.top_sheen),
            );
        }
    }

    fn section_heading(
        ui: &mut egui::Ui,
        pal: ThemePalette,
        lang: AppLanguage,
        title: &str,
        subtitle: &str,
    ) {
        let align = if lang.is_arabic() {
            egui::Align::Max
        } else {
            egui::Align::Min
        };
        ui.with_layout(egui::Layout::top_down(align), |ui| {
            ui.label(
                egui::RichText::new(title)
                    .family(egui::FontFamily::Name("semibold".into()))
                    .size(23.0)
                    .color(pal.text),
            );
            ui.label(egui::RichText::new(subtitle).size(13.0).color(pal.muted));
        });
        ui.add_space(6.0);
    }

    fn card_header(
        ui: &mut egui::Ui,
        pal: ThemePalette,
        lang: AppLanguage,
        title: &str,
        desc: &str,
    ) {
        let align = if lang.is_arabic() {
            egui::Align::Max
        } else {
            egui::Align::Min
        };
        ui.with_layout(egui::Layout::top_down(align), |ui| {
            ui.label(
                egui::RichText::new(title)
                    .family(egui::FontFamily::Name("semibold".into()))
                    .size(15.2)
                    .color(pal.text),
            );
            if !desc.is_empty() {
                ui.label(egui::RichText::new(desc).size(12.8).color(pal.muted));
            }
        });
        ui.add_space(4.0);
    }

    fn sub_label(ui: &mut egui::Ui, pal: ThemePalette, lang: AppLanguage, text: &str) {
        let align = if lang.is_arabic() {
            egui::Align::Max
        } else {
            egui::Align::Min
        };
        ui.with_layout(egui::Layout::top_down(align), |ui| {
            ui.label(egui::RichText::new(text).size(12.5).color(pal.muted));
        });
    }

    fn action_button(
        ui: &mut egui::Ui,
        pal: ThemePalette,
        label: &str,
        min_w: f32,
    ) -> egui::Response {
        ui.add(
            egui::Button::new(egui::RichText::new(label).size(13.5).color(pal.text))
                .fill(pal.well)
                .stroke(egui::Stroke::new(1.0_f32, pal.border))
                .rounding(egui::Rounding::same(CONTROL_RADIUS))
                .min_size(egui::vec2(min_w, BTN_MIN_H)),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    fn choice_chip(
        ui: &mut egui::Ui,
        pal: ThemePalette,
        selected: bool,
        label: &str,
    ) -> egui::Response {
        let fill = if selected { pal.accent_soft } else { pal.well };
        let stroke = if selected {
            egui::Stroke::new(1.3_f32, pal.accent)
        } else {
            egui::Stroke::new(1.0_f32, pal.border)
        };
        let color = if selected { pal.text } else { pal.muted };
        ui.add(
            egui::Button::new(egui::RichText::new(label).size(13.0).color(color))
                .fill(fill)
                .stroke(stroke)
                .rounding(egui::Rounding::same(CONTROL_RADIUS))
                .min_size(egui::vec2(88.0, BTN_MIN_H)),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    fn text_field(ui: &mut egui::Ui, value: &mut String, hint: &str, width: f32) -> egui::Response {
        ui.add(
            egui::TextEdit::singleline(value)
                .hint_text(hint)
                .desired_width(width)
                .min_size(egui::vec2(width, BTN_MIN_H))
                .vertical_align(egui::Align::Center)
                .margin(egui::Margin::symmetric(12.0, 10.0)),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn toggle_row(
        &mut self,
        ui: &mut egui::Ui,
        pal: ThemePalette,
        title: &str,
        desc: &str,
        value: &mut bool,
        dt: f32,
        needs_repaint: &mut bool,
    ) -> bool {
        let row_w = ui.available_width();
        let row_h = 48.0;
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(row_w, row_h), egui::Sense::click());
        let hovered = resp.hovered();
        let focused = resp.has_focus();

        let mut changed = false;
        if resp.clicked() {
            *value = !*value;
            changed = true;
        }

        let key = hash_key(title);
        let target = if *value { 1.0_f32 } else { 0.0_f32 };
        let anim_pos = self.toggle_anim.entry(key).or_insert(target);
        if self.cfg.reduce_motion {
            *anim_pos = target;
        } else {
            let diff = target - *anim_pos;
            if diff.abs() > 0.005 {
                let alpha = 1.0 - (-20.0 * dt).exp();
                *anim_pos += diff * alpha;
                *needs_repaint = true;
            } else {
                *anim_pos = target;
            }
        }
        let t = *anim_pos;

        let painter = ui.painter();
        if hovered || focused {
            painter.rect(
                rect,
                egui::Rounding::same(10.0),
                if hovered {
                    pal.surface_hover
                } else {
                    egui::Color32::TRANSPARENT
                },
                if focused {
                    egui::Stroke::new(1.5_f32, pal.accent)
                } else {
                    egui::Stroke::NONE
                },
            );
        }

        let sw_w = 44.0;
        let sw_h = 24.0;
        let rtl = self.cfg.language.is_arabic();
        let sw_center_x = if rtl {
            rect.left() + sw_w * 0.5 + 8.0
        } else {
            rect.right() - sw_w * 0.5 - 8.0
        };
        let (text_x, text_align) = if rtl {
            (rect.right() - 8.0, egui::Align2::RIGHT_CENTER)
        } else {
            (rect.left() + 8.0, egui::Align2::LEFT_CENTER)
        };
        painter.text(
            egui::pos2(text_x, rect.center().y - 8.5),
            text_align,
            title,
            egui::FontId::proportional(14.0),
            pal.text,
        );
        painter.text(
            egui::pos2(text_x, rect.center().y + 9.5),
            text_align,
            desc,
            egui::FontId::proportional(12.2),
            pal.muted,
        );

        let sw_rect = egui::Rect::from_center_size(
            egui::pos2(sw_center_x, rect.center().y),
            egui::vec2(sw_w, sw_h),
        );
        let track_off = if pal.is_light {
            egui::Color32::from_rgb(206, 214, 228)
        } else {
            pal.well
        };
        let track_col = lerp_color(track_off, pal.accent, t);
        let track_border = lerp_color(pal.border, pal.accent, t);
        painter.rect(
            sw_rect,
            egui::Rounding::same(sw_h * 0.5),
            track_col,
            egui::Stroke::new(1.0_f32, track_border),
        );
        let thumb_r = 8.0;
        let thumb_x = egui::lerp((sw_rect.left() + 12.0)..=(sw_rect.right() - 12.0), t);
        let thumb_off = if pal.is_light {
            egui::Color32::WHITE
        } else {
            pal.muted
        };
        let thumb_col = lerp_color(thumb_off, pal.cta_text, t);
        painter.circle_filled(egui::pos2(thumb_x, sw_rect.center().y), thumb_r, thumb_col);

        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        changed
    }

    fn hover_phase(&mut self, id_key: u64, hovered: bool, needs_repaint: &mut bool) -> f32 {
        if !hovered || self.cfg.reduce_motion {
            self.tile_hover_started.remove(&id_key);
            return 0.0;
        }
        let start = *self
            .tile_hover_started
            .entry(id_key)
            .or_insert_with(Instant::now);
        *needs_repaint = true;
        (start.elapsed().as_secs_f32() % 1.4) / 1.4
    }

    /// Interactive mini-window visual selector card for `Dark`, `OLED Dark`, `Light`, and `Hyperglass`.
    fn theme_card_tile(
        &self,
        ui: &mut egui::Ui,
        pal: ThemePalette,
        theme: SettingsTheme,
        selected: bool,
        tile_w: f32,
    ) -> bool {
        let size = egui::vec2(tile_w, 114.0);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        let hovered = resp.hovered();
        let focused = resp.has_focus();

        let bg = if selected {
            pal.accent_soft
        } else if hovered {
            pal.surface_hover
        } else {
            pal.well
        };
        let border = if selected || focused {
            egui::Stroke::new(1.6_f32, pal.accent)
        } else if hovered {
            egui::Stroke::new(1.0_f32, pal.accent.linear_multiply(0.65))
        } else {
            egui::Stroke::new(1.0_f32, pal.border)
        };
        let painter = ui.painter();
        painter.rect(rect, egui::Rounding::same(13.0), bg, border);

        // Mini-window preview inside the tile showing actual theme surface hierarchy
        let preview = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 8.0, rect.top() + 8.0),
            egui::pos2(rect.right() - 8.0, rect.bottom() - 32.0),
        );
        let tp = ThemePalette::from_config(theme, self.cfg.accent_preset);
        painter.rect(
            preview,
            egui::Rounding::same(8.0),
            tp.bg,
            egui::Stroke::new(1.0_f32, tp.border),
        );
        let clip = painter.with_clip_rect(preview);
        if theme == SettingsTheme::Hyperglass {
            clip.circle_filled(
                egui::pos2(preview.left() + preview.width() * 0.25, preview.top() + 10.0),
                32.0,
                tp.accent.linear_multiply(0.32),
            );
            clip.circle_filled(
                egui::pos2(preview.right() - preview.width() * 0.18, preview.bottom() - 8.0),
                30.0,
                tp.accent_alt.linear_multiply(0.30),
            );
        }
        // Mini sidebar
        let mini_sb = egui::Rect::from_min_max(
            preview.min,
            egui::pos2(preview.left() + preview.width() * 0.28, preview.bottom()),
        );
        clip.rect_filled(mini_sb, egui::Rounding::ZERO, tp.sidebar);
        clip.line_segment(
            [
                egui::pos2(mini_sb.right(), preview.top()),
                egui::pos2(mini_sb.right(), preview.bottom()),
            ],
            egui::Stroke::new(1.0_f32, tp.border_subtle),
        );
        // Active sidebar pill
        let sb_pill = egui::Rect::from_min_size(
            egui::pos2(mini_sb.left() + 5.0, preview.top() + 14.0),
            egui::vec2((mini_sb.width() - 10.0).max(8.0), 8.0),
        );
        clip.rect_filled(sb_pill, egui::Rounding::same(3.0), tp.accent_soft);
        clip.rect_filled(
            egui::Rect::from_min_size(sb_pill.min, egui::vec2(2.5, 8.0)),
            egui::Rounding::same(1.0),
            tp.accent,
        );
        // Two mini settings cards on right
        let c_left = mini_sb.right() + 7.0;
        let c_w = (preview.right() - c_left - 7.0).max(16.0);
        let card1 = egui::Rect::from_min_size(
            egui::pos2(c_left, preview.top() + 10.0),
            egui::vec2(c_w, 24.0),
        );
        let card2 = egui::Rect::from_min_size(
            egui::pos2(c_left, preview.top() + 40.0),
            egui::vec2(c_w, 24.0),
        );
        for cr in [card1, card2] {
            clip.rect(
                cr,
                egui::Rounding::same(5.0),
                tp.surface,
                egui::Stroke::new(1.0_f32, tp.border),
            );
            clip.line_segment(
                [
                    egui::pos2(cr.left() + 6.0, cr.center().y - 3.0),
                    egui::pos2(cr.left() + cr.width() * 0.48, cr.center().y - 3.0),
                ],
                egui::Stroke::new(2.0_f32, tp.text.linear_multiply(0.8)),
            );
            clip.line_segment(
                [
                    egui::pos2(cr.left() + 6.0, cr.center().y + 4.0),
                    egui::pos2(cr.left() + cr.width() * 0.34, cr.center().y + 4.0),
                ],
                egui::Stroke::new(1.5_f32, tp.muted.linear_multiply(0.65)),
            );
        }
        // Accent toggle pill in card1
        let mini_sw = egui::Rect::from_center_size(
            egui::pos2(card1.right() - 12.0, card1.center().y),
            egui::vec2(14.0, 8.0),
        );
        clip.rect_filled(mini_sw, egui::Rounding::same(4.0), tp.accent);
        clip.circle_filled(
            egui::pos2(mini_sw.right() - 4.0, mini_sw.center().y),
            2.5,
            tp.cta_text,
        );

        // Theme name below preview
        painter.text(
            egui::pos2(rect.center().x, rect.bottom() - 16.0),
            egui::Align2::CENTER_CENTER,
            shape_ar_for_egui(settings_theme_label(self.cfg.language, theme)),
            egui::FontId::new(
                13.0,
                if selected {
                    egui::FontFamily::Name("semibold".into())
                } else {
                    egui::FontFamily::Proportional
                },
            ),
            if selected || hovered { pal.text } else { pal.muted },
        );

        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    fn accent_swatch_chip(
        &self,
        ui: &mut egui::Ui,
        pal: ThemePalette,
        preset: AccentPreset,
        selected: bool,
    ) -> bool {
        let label = shape_ar_for_egui(accent_preset_label(self.cfg.language, preset));
        let ([r1, g1, b1], [r2, g2, b2]) = if pal.is_light {
            preset.rgb_pair_light()
        } else {
            preset.rgb_pair()
        };
        let c1 = egui::Color32::from_rgb(r1, g1, b1);
        let c2 = egui::Color32::from_rgb(r2, g2, b2);

        let size = egui::vec2(124.0, BTN_MIN_H);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        let hovered = resp.hovered();

        let bg = if selected {
            pal.accent_soft
        } else if hovered {
            pal.surface_hover
        } else {
            pal.well
        };
        let stroke = if selected {
            egui::Stroke::new(1.5_f32, c1)
        } else if hovered {
            egui::Stroke::new(1.0_f32, c1.linear_multiply(0.65))
        } else {
            egui::Stroke::new(1.0_f32, pal.border)
        };
        let painter = ui.painter();
        painter.rect(rect, egui::Rounding::same(CONTROL_RADIUS), bg, stroke);

        // Dual-tone gradient swatch orb
        let rtl = self.cfg.language.is_arabic();
        let orb_c = egui::pos2(
            if rtl { rect.right() - 18.0 } else { rect.left() + 18.0 },
            rect.center().y,
        );
        painter.circle_filled(orb_c, 8.0, c1);
        painter.circle_filled(egui::pos2(orb_c.x + 2.5, orb_c.y + 2.0), 4.5, c2);
        if selected {
            painter.circle_stroke(orb_c, 10.5, egui::Stroke::new(1.3_f32, c1));
        }

        if rtl {
            painter.text(
                egui::pos2(rect.right() - 34.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                label,
                egui::FontId::proportional(12.5),
                if selected || hovered { pal.text } else { pal.muted },
            );
        } else {
            painter.text(
                egui::pos2(rect.left() + 34.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                egui::FontId::proportional(12.5),
                if selected || hovered { pal.text } else { pal.muted },
            );
        }

        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    fn transition_tile(
        &mut self,
        ui: &mut egui::Ui,
        pal: ThemePalette,
        kind: TransitionKind,
        selected: bool,
        tile_w: f32,
        needs_repaint: &mut bool,
    ) -> bool {
        let size = egui::vec2(tile_w, 94.0);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        let hovered = resp.hovered();
        let focused = resp.has_focus();
        let phase =
            self.hover_phase(hash_key(&format!("tr_{}", kind.name())), hovered, needs_repaint);

        let bg = if selected {
            pal.accent_soft
        } else if hovered {
            pal.surface_hover
        } else {
            pal.well
        };
        let border = if selected || focused {
            egui::Stroke::new(1.5_f32, pal.accent)
        } else if hovered {
            egui::Stroke::new(1.0_f32, pal.accent.linear_multiply(0.65))
        } else {
            egui::Stroke::new(1.0_f32, pal.border)
        };

        let painter = ui.painter();
        painter.rect(rect, egui::Rounding::same(12.0), bg, border);

        let canvas = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 8.0, rect.top() + 8.0),
            egui::pos2(rect.right() - 8.0, rect.bottom() - 28.0),
        );
        draw_transition_preview(painter, canvas, pal, kind, phase, selected);

        painter.text(
            egui::pos2(rect.center().x, rect.bottom() - 14.0),
            egui::Align2::CENTER_CENTER,
            shape_ar_for_egui(transition_label(self.cfg.language, kind)),
            egui::FontId::new(
                13.0,
                if selected {
                    egui::FontFamily::Name("semibold".into())
                } else {
                    egui::FontFamily::Proportional
                },
            ),
            if selected || hovered { pal.text } else { pal.muted },
        );

        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    fn style_tile(
        &mut self,
        ui: &mut egui::Ui,
        pal: ThemePalette,
        style: PickerStyle,
        selected: bool,
        tile_w: f32,
        needs_repaint: &mut bool,
    ) -> bool {
        let size = egui::vec2(tile_w, 108.0);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        let hovered = resp.hovered();
        let focused = resp.has_focus();
        let phase =
            self.hover_phase(hash_key(&format!("st_{}", style.name())), hovered, needs_repaint);

        let bg = if selected {
            pal.accent_soft
        } else if hovered {
            pal.surface_hover
        } else {
            pal.well
        };
        let border = if selected || focused {
            egui::Stroke::new(1.5_f32, pal.accent)
        } else if hovered {
            egui::Stroke::new(1.0_f32, pal.accent.linear_multiply(0.65))
        } else {
            egui::Stroke::new(1.0_f32, pal.border)
        };

        let painter = ui.painter();
        painter.rect(rect, egui::Rounding::same(12.0), bg, border);

        let canvas = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 8.0, rect.top() + 8.0),
            egui::pos2(rect.right() - 8.0, rect.bottom() - 30.0),
        );
        draw_style_preview(
            painter,
            canvas,
            pal,
            style,
            self.cfg.card_edges,
            phase,
            selected,
        );

        painter.text(
            egui::pos2(rect.center().x, rect.bottom() - 15.0),
            egui::Align2::CENTER_CENTER,
            shape_ar_for_egui(style_label(self.cfg.language, style)),
            egui::FontId::new(
                13.2,
                if selected {
                    egui::FontFamily::Name("semibold".into())
                } else {
                    egui::FontFamily::Proportional
                },
            ),
            if selected || hovered { pal.text } else { pal.muted },
        );

        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    fn draw_live_look_card(&self, ui: &mut egui::Ui, pal: ThemePalette) {
        let lang = self.cfg.language;
        Self::show_card(ui, pal, |ui| {
            Self::card_header(
                ui,
                pal,
                lang,
                &ui_tr(lang, "Live preview", "المعاينة المباشرة"),
                &ui_tr_wrap(
                    lang,
                    "Instant preview of your picker layout, card edges, theme, and backdrop.",
                    "معاينة فورية لتخطيط العجلة وحواف البطاقات والثيم والخلفية.",
                    68,
                ),
            );
            let avail_w = ui.available_width();
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(avail_w, 128.0), egui::Sense::hover());
            let painter = ui.painter();

            let bg_fill = match self.cfg.backdrop_mode {
                BackdropMode::Transparent => egui::Color32::from_rgb(16, 20, 29),
                BackdropMode::Blurred => egui::Color32::from_rgb(20, 26, 42),
                BackdropMode::Wallpaper => egui::Color32::from_rgb(24, 35, 56),
            };
            painter.rect(
                rect,
                egui::Rounding::same(12.0),
                bg_fill,
                egui::Stroke::new(1.0_f32, pal.border),
            );
            let clip = painter.with_clip_rect(rect);

            if self.cfg.backdrop_mode == BackdropMode::Transparent {
                let win = egui::Rect::from_min_max(
                    egui::pos2(rect.left() + 14.0, rect.top() + 14.0),
                    egui::pos2(rect.left() + rect.width() * 0.44, rect.bottom() - 20.0),
                );
                clip.rect(
                    win,
                    egui::Rounding::same(7.0),
                    egui::Color32::from_rgb(26, 31, 42),
                    egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(48, 56, 72)),
                );
            } else {
                clip.circle_filled(
                    egui::pos2(rect.left() + rect.width() * 0.25, rect.center().y),
                    48.0,
                    pal.accent.linear_multiply(0.18),
                );
                clip.circle_filled(
                    egui::pos2(rect.right() - rect.width() * 0.22, rect.center().y),
                    44.0,
                    pal.accent_alt.linear_multiply(0.16),
                );
            }

            // Taskbar strip (always visible and clean)
            let tb = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 1.0, rect.bottom() - 10.0),
                egui::pos2(rect.right() - 1.0, rect.bottom() - 1.0),
            );
            clip.rect_filled(tb, egui::Rounding::same(2.0), egui::Color32::from_rgba_unmultiplied(8, 10, 15, 220));

            let stage = rect.shrink2(egui::vec2(38.0, 18.0));
            draw_style_preview(
                painter,
                stage,
                pal,
                self.cfg.picker_style,
                self.cfg.card_edges,
                0.0,
                self.cfg.dynamic_accent,
            );

            let summary = shape_ar_for_egui(&format!(
                "{} · {} · {}",
                style_label(lang, self.cfg.picker_style),
                card_edges_label(lang, self.cfg.card_edges),
                backdrop_label(lang, self.cfg.backdrop_mode)
            ));
            painter.text(
                egui::pos2(rect.right() - 12.0, rect.top() + 14.0),
                egui::Align2::RIGHT_CENTER,
                summary,
                egui::FontId::proportional(11.5),
                egui::Color32::from_rgb(176, 186, 206),
            );
        });
    }

    fn ui_search_results(
        &mut self,
        ui: &mut egui::Ui,
        pal: ThemePalette,
        query: &str,
        dt: f32,
        needs_repaint: &mut bool,
    ) -> bool {
        let lang = self.cfg.language;
        Self::section_heading(
            ui,
            pal,
            lang,
            &ui_tr(lang, "Search results", "نتائج البحث"),
            &ui_tr(
                lang,
                &format!("Showing settings matching \"{query}\"."),
                &format!("عرض الإعدادات المطابقة لـ \"{query}\"."),
            ),
        );
        let mut dirty = false;
        let mut any = false;

        let before = ui.cursor().top();
        dirty |= self.ui_appearance(ui, pal, query, dt, needs_repaint);
        if ui.cursor().top() > before + 2.0 {
            any = true;
        }
        let before = ui.cursor().top();
        dirty |= self.ui_library(ui, pal, query, dt, needs_repaint);
        if ui.cursor().top() > before + 2.0 {
            any = true;
        }
        let before = ui.cursor().top();
        dirty |= self.ui_transitions(ui, pal, query, needs_repaint);
        if ui.cursor().top() > before + 2.0 {
            any = true;
        }
        let before = ui.cursor().top();
        dirty |= self.ui_general(ui, pal, query, dt, needs_repaint);
        if ui.cursor().top() > before + 2.0 {
            any = true;
        }

        if !any {
            Self::show_card(ui, pal, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(10.0);
                    ui.label(
                        egui::RichText::new(ui_tr(
                            lang,
                            "No matching settings",
                            "لا توجد إعدادات مطابقة",
                        ))
                        .size(15.0)
                        .strong()
                        .color(pal.text),
                    );
                    ui.label(
                        egui::RichText::new(ui_tr_wrap(
                            lang,
                            "Try searching for \"theme\", \"hyperglass\", \"oled\", \"wallpaper engine\", \"monitor\", or \"ripple\".",
                            "جرب البحث عن \"ثيم\" أو \"هايبر جلاس\" أو \"أوليد\" أو \"شاشات\" أو \"مجلد\" أو \"انتقال\".",
                            64,
                        ))
                        .size(12.5)
                        .color(pal.muted),
                    );
                    ui.add_space(8.0);
                    if Self::action_button(ui, pal, &ui_tr(lang, "Clear search", "مسح البحث"), 130.0)
                        .clicked()
                    {
                        self.search_query.clear();
                    }
                    ui.add_space(6.0);
                });
            });
        }
        dirty
    }

    fn ui_appearance(
        &mut self,
        ui: &mut egui::Ui,
        pal: ThemePalette,
        query: &str,
        dt: f32,
        needs_repaint: &mut bool,
    ) -> bool {
        let mut dirty = false;
        let lang = self.cfg.language;
        if query.is_empty() {
            Self::section_heading(
                ui,
                pal,
                lang,
                &ui_tr(lang, "Appearance", "المظهر"),
                &ui_tr_wrap(
                    lang,
                    "Craft your theme, spectral accent, picker layout, and backdrop.",
                    "خصص سمة التطبيق واللون الطيفي وتخطيط العجلة والخلفية.",
                    68,
                ),
            );
            self.draw_live_look_card(ui, pal);
        }

        if settings_card_matches(
            query,
            "theme dark oled light hyperglass glass appearance studio color سمة ثيم داكن فاتح أوليد هايبر جلاس مظهر",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Theme", "السمة"),
                    &ui_tr_wrap(
                        lang,
                        "Switch instantly between Obsidian Dark, pitch-black OLED, crisp Light, and translucent Hyperglass.",
                        "بدل فورا بين الداكن، أوليد الأسود النقي، الفاتح الهادئ، وهايبر جلاس الزجاجي الشفاف.",
                        66,
                    ),
                );
                let cols = 4usize;
                let gap = 10.0;
                let tile_w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32)
                    .max(120.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for &theme in SettingsTheme::ALL {
                        if self.theme_card_tile(
                            ui,
                            pal,
                            theme,
                            self.cfg.settings_theme == theme,
                            tile_w,
                        ) {
                            self.cfg.settings_theme = theme;
                            dirty = true;
                        }
                    }
                });

                ui.add_space(6.0);
                Self::sub_label(ui, pal, lang, &ui_tr(lang, "Spectral accent", "اللون الطيفي"));
                ui.horizontal_wrapped(|ui| {
                    for &preset in AccentPreset::ALL {
                        if self.accent_swatch_chip(
                            ui,
                            pal,
                            preset,
                            self.cfg.accent_preset == preset,
                        ) {
                            self.cfg.accent_preset = preset;
                            dirty = true;
                        }
                    }
                });
            });
        }

        if settings_card_matches(
            query,
            "picker layout style coverflow cards orbit accordion film roll radial fan تخطيط عجلة ستايل",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Picker layout", "تخطيط العجلة"),
                    &ui_tr_wrap(
                        lang,
                        "Hover any style tile to preview its motion. Press S in Tayf to cycle.",
                        "مرر فوق أي تخطيط لمعاينة حركته. اضغط S داخل طيف للتبديل.",
                        66,
                    ),
                );
                let cols = 3usize;
                let gap = 12.0;
                let tile_w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32)
                    .max(140.0);
                for row in PickerStyle::ALL.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for &st in row {
                            if self.style_tile(
                                ui,
                                pal,
                                st,
                                self.cfg.picker_style == st,
                                tile_w,
                                needs_repaint,
                            ) {
                                self.cfg.picker_style = st;
                                dirty = true;
                            }
                        }
                    });
                }
            });
        }

        if settings_card_matches(
            query,
            "card edges clean framed backdrop transparent blurred wallpaper dynamic accent tilt polish خلفية بطاقات حواف شفاف",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Backdrop & cards", "الخلفية والبطاقات"),
                    &ui_tr_wrap(
                        lang,
                        "Press B in Tayf to cycle Transparent, Blurred, or Wallpaper.",
                        "اضغط B داخل طيف للتبديل بين شفاف ومضبب وخلفية كاملة.",
                        66,
                    ),
                );
                Self::sub_label(ui, pal, lang, &ui_tr(lang, "Card edges", "حواف البطاقات"));
                ui.horizontal(|ui| {
                    for &edge in CardEdges::ALL {
                        let lbl = shape_ar_for_egui(card_edges_label(lang, edge));
                        if Self::choice_chip(ui, pal, self.cfg.card_edges == edge, &lbl).clicked() {
                            self.cfg.card_edges = edge;
                            dirty = true;
                        }
                    }
                });
                ui.add_space(4.0);
                Self::sub_label(ui, pal, lang, &ui_tr(lang, "Backdrop", "الخلفية"));
                ui.horizontal(|ui| {
                    for &bm in BackdropMode::ALL {
                        let lbl = shape_ar_for_egui(backdrop_label(lang, bm));
                        if Self::choice_chip(ui, pal, self.cfg.backdrop_mode == bm, &lbl).clicked()
                        {
                            self.cfg.backdrop_mode = bm;
                            self.cfg.background_blur = bm == BackdropMode::Blurred;
                            dirty = true;
                        }
                    }
                });
                ui.add_space(4.0);
                let mut dyn_acc = self.cfg.dynamic_accent;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Dynamic card accent", "لون إطار ديناميكي"),
                    &ui_tr(
                        lang,
                        "Match the selected border and highlights to the active wallpaper color.",
                        "مطابقة لون الإطار والتحديد مع لون الخلفية المختارة.",
                    ),
                    &mut dyn_acc,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.dynamic_accent = dyn_acc;
                    dirty = true;
                }
                let mut card_polish = self.cfg.subtle_card_polish;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Subtle card depth & sheen", "ميلان ولمعة خفيفة للبطاقة"),
                    &ui_tr(
                        lang,
                        "Gentle mouse-follow tilt and soft light on the selected card.",
                        "ميلان ناعم يتبع الماوس مع إضاءة خفيفة على البطاقة المحددة.",
                    ),
                    &mut card_polish,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.subtle_card_polish = card_polish;
                    dirty = true;
                }
                let mut hints_on = self.cfg.show_picker_hints;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Show bottom shortcut hints", "إظهار شريط الاختصارات السفلي"),
                    &ui_tr(
                        lang,
                        "Display compact keycaps along the bottom (toggle anytime with ?).",
                        "عرض اختصارات الأزرار بالأسفل (يمكن إخفاؤها بزر ?).",
                    ),
                    &mut hints_on,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.show_picker_hints = hints_on;
                    dirty = true;
                }
            });
        }

        dirty
    }

    fn ui_library(
        &mut self,
        ui: &mut egui::Ui,
        pal: ThemePalette,
        query: &str,
        dt: f32,
        needs_repaint: &mut bool,
    ) -> bool {
        let mut dirty = false;
        let lang = self.cfg.language;
        if query.is_empty() {
            Self::section_heading(
                ui,
                pal,
                lang,
                &ui_tr(lang, "Library", "المكتبة"),
                &ui_tr_wrap(
                    lang,
                    "Manage your local folders, Wallhaven, and multi-monitor Wallpaper Engine.",
                    "أدر مجلداتك المحلية و Wallhaven وتزامن شاشات Wallpaper Engine.",
                    68,
                ),
            );
        }

        if settings_card_matches(
            query,
            "local folder wallpaper directory browse open pictures مجلد محلي خلفيات",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Local folder", "المجلد المحلي"),
                    &ui_tr_wrap(
                        lang,
                        "Tayf scans this folder and its subfolders for JPG, PNG, BMP, and WebP images.",
                        "يفحص طيف هذا المجلد ومجلداته الفرعية لصور JPG و PNG و BMP و WebP.",
                        66,
                    ),
                );
                let field_w = (ui.available_width() - 196.0).max(220.0);
                ui.horizontal(|ui| {
                    if Self::text_field(
                        ui,
                        &mut self.cfg.wallpaper_folder,
                        &ui_tr(lang, "Select a folder with images...", "اختر مجلد الصور..."),
                        field_w,
                    )
                    .changed()
                    {
                        dirty = true;
                    }
                    if Self::action_button(ui, pal, &ui_tr(lang, "Browse", "استعراض"), 90.0)
                        .clicked()
                    {
                        if let Some(p) = rfd::FileDialog::new().pick_folder() {
                            let s = p.to_string_lossy().into_owned();
                            self.cfg.wallpaper_folder = s.clone();
                            self.cfg.remember_folder(&s);
                            dirty = true;
                        }
                    }
                    if Self::action_button(ui, pal, &ui_tr(lang, "Open", "فتح"), 76.0).clicked() {
                        open_in_explorer(&self.cfg.wallpaper_folder);
                    }
                });
            });
        }

        if settings_card_matches(
            query,
            "saved folders quick switch tab collections directories مجلدات محفوظة",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Saved folders (Tab)", "المجلدات المحفوظة (Tab)"),
                    &ui_tr_wrap(
                        lang,
                        "Switch between up to 9 wallpaper folders instantly inside Tayf with Tab.",
                        "بدل بين حتى 9 مجلدات خلفيات فورا داخل طيف بزر Tab.",
                        66,
                    ),
                );
                let mut switch_to: Option<String> = None;
                let mut remove_path: Option<String> = None;
                for (idx, folder) in self.cfg.saved_folders.iter().take(9).enumerate() {
                    let is_active = folder.eq_ignore_ascii_case(&self.cfg.wallpaper_folder);
                    ui.horizontal(|ui| {
                        let badge = format!("{}", idx + 1);
                        let short = std::path::Path::new(folder)
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| folder.clone());
                        let chip_lbl = shape_ar_for_egui(&format!("{badge} · {short}"));
                        if Self::choice_chip(ui, pal, is_active, &chip_lbl).clicked() && !is_active
                        {
                            switch_to = Some(folder.clone());
                        }
                        ui.label(
                            egui::RichText::new(shape_ar_for_egui(folder))
                                .size(11.5)
                                .color(pal.muted),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if self.cfg.saved_folders.len() > 1
                                && !is_active
                                && Self::action_button(
                                    ui,
                                    pal,
                                    &ui_tr(lang, "Remove", "إزالة"),
                                    74.0,
                                )
                                .clicked()
                            {
                                remove_path = Some(folder.clone());
                            }
                        });
                    });
                }
                if let Some(p) = switch_to {
                    self.cfg.wallpaper_folder = p;
                    dirty = true;
                }
                if let Some(p) = remove_path {
                    self.cfg.remove_saved_folder(&p);
                    dirty = true;
                }
                if self.cfg.saved_folders.len() < 9
                    && Self::action_button(
                        ui,
                        pal,
                        &ui_tr(lang, "Add folder...", "إضافة مجلد..."),
                        116.0,
                    )
                    .clicked()
                {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        let s = p.to_string_lossy().into_owned();
                        self.cfg.remember_folder(&s);
                        dirty = true;
                    }
                }
            });
        }

        if settings_card_matches(
            query,
            "wallpaper engine steam workshop live animated quit stop pause play monitor displays sync multi screen شاشات متحركة تزامن",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    "Wallpaper Engine",
                    &ui_tr_wrap(
                        lang,
                        "Browse Steam Workshop wallpapers in the WE tab. Updates every targeted monitor together and exits to 0 MB on static images.",
                        "تصفح خلفيات Steam Workshop في تبويب WE. يبدل كل الشاشات المستهدفة معا ويغلق تماما (0 MB) عند العودة لصورة ثابتة.",
                        66,
                    ),
                );
                if self.we_detected_key != self.cfg.we_exe_path {
                    self.we_detected_key = self.cfg.we_exe_path.clone();
                    self.we_detected_exe =
                        crate::wallpaper_engine::find_wallpaper_engine_exe(&self.we_detected_key);
                }
                let (status_txt, status_col) = match &self.we_detected_exe {
                    Some(p) => (
                        ui_tr(
                            lang,
                            &format!("Detected · {}", p.to_string_lossy()),
                            &format!("تم العثور عليه · {}", p.to_string_lossy()),
                        ),
                        pal.ok,
                    ),
                    None => (
                        ui_tr_wrap(
                            lang,
                            "Not auto-detected — browse for wallpaper64.exe below if installed elsewhere.",
                            "لم يتم اكتشافه تلقائيا — حدد مسار wallpaper64.exe أدناه إذا كان مثبتا بمكان آخر.",
                            66,
                        ),
                        pal.muted,
                    ),
                };
                ui.label(egui::RichText::new(status_txt).size(12.2).color(status_col));

                let field_w = (ui.available_width() - 122.0).max(220.0);
                ui.horizontal(|ui| {
                    if Self::text_field(
                        ui,
                        &mut self.cfg.we_exe_path,
                        &ui_tr(
                            lang,
                            "Auto-detect wallpaper64.exe (leave empty)",
                            "اكتشاف تلقائي لـ wallpaper64.exe (اتركه فارغا)",
                        ),
                        field_w,
                    )
                    .changed()
                    {
                        dirty = true;
                    }
                    if Self::action_button(ui, pal, &ui_tr(lang, "Browse", "استعراض"), 100.0)
                        .clicked()
                    {
                        if let Some(p) = rfd::FileDialog::new()
                            .set_title("Locate wallpaper64.exe")
                            .add_filter("Executable", &["exe"])
                            .pick_file()
                        {
                            self.cfg.we_exe_path = p.to_string_lossy().into_owned();
                            dirty = true;
                        }
                    }
                });

                // Multi-Monitor Wallpaper Engine Sync Setting
                ui.add_space(6.0);
                let mon_n = self.monitors.len().max(1);
                Self::sub_label(
                    ui,
                    pal,
                    lang,
                    &ui_tr(
                        lang,
                        &format!("Display sync ({mon_n} connected)"),
                        &format!("تزامن الشاشات ({mon_n} متصلة)"),
                    ),
                );
                ui.horizontal_wrapped(|ui| {
                    for &mode in WeMonitorMode::ALL {
                        let lbl = shape_ar_for_egui(we_monitor_mode_label(lang, mode));
                        if Self::choice_chip(ui, pal, self.cfg.we_monitor_mode == mode, &lbl)
                            .clicked()
                        {
                            self.cfg.we_monitor_mode = mode;
                            dirty = true;
                        }
                    }
                });
                let we_sync_hint = match self.cfg.we_monitor_mode {
                    WeMonitorMode::All => ui_tr_wrap(
                        lang,
                        "Applies your chosen Wallpaper Engine scene to every display simultaneously (keys 1 / 2 still throw to one monitor).",
                        "يطبق خلفية Wallpaper Engine على جميع الشاشات في نفس اللحظة (أزرار 1 و 2 لا تزال ترسل لشاشة واحدة).",
                        68,
                    ),
                    WeMonitorMode::FollowGlobal => ui_tr_wrap(
                        lang,
                        "Follows the Target Monitor setting in Transitions (and the All / M1 / M2 pill in the picker).",
                        "يتبع إعداد الشاشة المستهدفة في الانتقالات وزر اختيار الشاشة داخل العجلة.",
                        68,
                    ),
                    WeMonitorMode::ActiveMonitor => ui_tr_wrap(
                        lang,
                        "Updates only the display where your cursor opened Tayf.",
                        "يغير خلفية الشاشة التي فتحت فيها طيف فقط.",
                        68,
                    ),
                    WeMonitorMode::PrimaryOnly => ui_tr_wrap(
                        lang,
                        "Updates only your Windows primary display.",
                        "يغير خلفية الشاشة الرئيسية فقط.",
                        68,
                    ),
                };
                ui.label(egui::RichText::new(we_sync_hint).size(11.8).color(pal.muted));

                ui.add_space(4.0);
                let mut quit_we = self.cfg.we_quit_on_static;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(
                        lang,
                        "Quit Wallpaper Engine on static wallpaper",
                        "إغلاق Wallpaper Engine عند اختيار صورة عادية",
                    ),
                    &ui_tr(
                        lang,
                        "Exits WE completely (0 MB RAM, 0% GPU) on static images.",
                        "يغلق البرنامج بالكامل (0 MB رام) عند العودة لخلفية ثابتة.",
                    ),
                    &mut quit_we,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.we_quit_on_static = quit_we;
                    dirty = true;
                }

                let mut inc_def = self.cfg.we_include_defaults;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(
                        lang,
                        "Include built-in default wallpapers",
                        "تضمين الخلفيات الافتراضية المدمجة",
                    ),
                    &ui_tr(
                        lang,
                        "Show Wallpaper Engine's bundled defaults alongside Workshop items.",
                        "عرض خلفيات البرنامج الافتراضية مع اشتراكات Workshop.",
                    ),
                    &mut inc_def,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.we_include_defaults = inc_def;
                    dirty = true;
                }

                ui.add_space(4.0);
                Self::sub_label(ui, pal, lang, &ui_tr(lang, "Live reveal handoff", "توقيت الكشف المباشر"));
                ui.horizontal(|ui| {
                    for (ms, en, ar) in [
                        (220u32, "Fast", "سريع"),
                        (350, "Balanced", "متوازن"),
                        (550, "Smooth", "سلس"),
                    ] {
                        if Self::choice_chip(
                            ui,
                            pal,
                            self.cfg.we_reveal_delay_ms == ms,
                            &ui_tr(lang, en, ar),
                        )
                        .clicked()
                        {
                            self.cfg.we_reveal_delay_ms = ms;
                            dirty = true;
                        }
                    }
                });

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if Self::action_button(ui, pal, &ui_tr(lang, "Pause", "إيقاف مؤقت"), 96.0)
                        .clicked()
                    {
                        let exe = self.cfg.we_exe_path.clone();
                        std::thread::spawn(move || {
                            let _ =
                                crate::wallpaper_engine::control_wallpaper_engine(&exe, "pause");
                        });
                    }
                    if Self::action_button(ui, pal, &ui_tr(lang, "Resume", "استئناف"), 96.0)
                        .clicked()
                    {
                        let exe = self.cfg.we_exe_path.clone();
                        std::thread::spawn(move || {
                            let _ = crate::wallpaper_engine::control_wallpaper_engine(&exe, "play");
                        });
                    }
                    if Self::action_button(
                        ui,
                        pal,
                        &ui_tr(lang, "Stop & Quit WE", "إيقاف وإغلاق WE"),
                        144.0,
                    )
                    .clicked()
                    {
                        let exe = self.cfg.we_exe_path.clone();
                        std::thread::spawn(move || {
                            crate::wallpaper_engine::stop_or_quit_wallpaper_engine_if_running(
                                &exe, None, true,
                            );
                        });
                    }
                });
            });
        }

        if settings_card_matches(
            query,
            "wallhaven download folder save online images تحميلات تنزيل",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Wallhaven downloads", "مجلد تحميلات Wallhaven"),
                    &ui_tr_wrap(
                        lang,
                        "Wallpapers you download from Wallhaven are saved to this folder.",
                        "تحفظ الخلفيات المحملة من Wallhaven في هذا المجلد.",
                        66,
                    ),
                );
                let field_w = (ui.available_width() - 196.0).max(220.0);
                ui.horizontal(|ui| {
                    if Self::text_field(
                        ui,
                        &mut self.cfg.wallhaven_download_folder,
                        &ui_tr(
                            lang,
                            "Choose where downloaded wallpapers go...",
                            "اختر مجلد حفظ الخلفيات المحملة...",
                        ),
                        field_w,
                    )
                    .changed()
                    {
                        dirty = true;
                    }
                    if Self::action_button(ui, pal, &ui_tr(lang, "Browse", "استعراض"), 90.0)
                        .clicked()
                    {
                        if let Some(p) = rfd::FileDialog::new().pick_folder() {
                            self.cfg.wallhaven_download_folder = p.to_string_lossy().into_owned();
                            dirty = true;
                        }
                    }
                    if Self::action_button(ui, pal, &ui_tr(lang, "Open", "فتح"), 76.0).clicked() {
                        open_in_explorer(&self.cfg.wallhaven_download_folder);
                    }
                });
            });
        }

        if settings_card_matches(
            query,
            "wallhaven api key test connection encrypted dpapi مفتاح اتصال",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Wallhaven API key", "مفتاح Wallhaven API"),
                    &ui_tr_wrap(
                        lang,
                        "Optional. Encrypted locally with Windows DPAPI. Public SFW search works without a key.",
                        "اختياري ومشفر محليا عبر Windows DPAPI. البحث العام يعمل بدون مفتاح.",
                        66,
                    ),
                );
                let field_w = (ui.available_width() - 126.0).max(220.0);
                ui.horizontal(|ui| {
                    if Self::text_field(
                        ui,
                        &mut self.cfg.wallhaven_api_key,
                        &ui_tr(lang, "Paste API key (optional)", "الصق مفتاح API (اختياري)"),
                        field_w,
                    )
                    .changed()
                    {
                        dirty = true;
                    }
                    let btn_lbl = if self.api_testing {
                        ui_tr(lang, "Testing...", "جاري الفحص...")
                    } else {
                        ui_tr(lang, "Test API", "فحص المفتاح")
                    };
                    let btn = egui::Button::new(
                        egui::RichText::new(btn_lbl).size(13.5).color(pal.text),
                    )
                    .fill(pal.well)
                    .stroke(egui::Stroke::new(1.0_f32, pal.border))
                    .rounding(egui::Rounding::same(CONTROL_RADIUS))
                    .min_size(egui::vec2(108.0, BTN_MIN_H));
                    if ui
                        .add_enabled(!self.api_testing, btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.api_testing = true;
                        self.api_ok = None;
                        self.api_status =
                            ui_tr(lang, "Testing connection...", "جاري فحص الاتصال...");
                        let (tx, rx) = mpsc::channel();
                        let q = self.cfg.wallhaven_query.clone();
                        let sort = self.cfg.wallhaven_sorting.clone();
                        let cats = self.cfg.wallhaven_categories.clone();
                        let pur = self.cfg.wallhaven_purity.clone();
                        let key = self.cfg.wallhaven_api_key.clone();
                        std::thread::spawn(move || {
                            let res = search_wallhaven(&q, &sort, &cats, &pur, &key, 1)
                                .map(|list| list.len());
                            let _ = tx.send(res);
                        });
                        self.api_rx = Some(rx);
                    }
                });

                if !self.api_status.is_empty() {
                    let col = match self.api_ok {
                        Some(true) => pal.ok,
                        Some(false) => pal.err,
                        None => pal.muted,
                    };
                    ui.label(egui::RichText::new(&self.api_status).size(12.5).color(col));
                }
            });
        }

        if settings_card_matches(
            query,
            "wallhaven feed sorting categories toplist hot views random general anime people فرز تصنيفات",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Wallhaven feed", "تصفية نتائج Wallhaven"),
                    &ui_tr_wrap(
                        lang,
                        "Default sorting and categories when browsing online.",
                        "الفرز والتصنيفات الافتراضية عند التصفح أونلاين.",
                        66,
                    ),
                );
                Self::sub_label(ui, pal, lang, &ui_tr(lang, "Sorting", "الفرز"));
                ui.horizontal_wrapped(|ui| {
                    for id in ["toplist", "hot", "views", "random"] {
                        let lbl = shape_ar_for_egui(wh_sort_label(lang, id));
                        if Self::choice_chip(ui, pal, self.cfg.wallhaven_sorting == id, &lbl)
                            .clicked()
                        {
                            self.cfg.wallhaven_sorting = id.into();
                            dirty = true;
                        }
                    }
                });

                ui.add_space(4.0);
                Self::sub_label(ui, pal, lang, &ui_tr(lang, "Categories", "التصنيفات"));
                let chars: Vec<char> = if self.cfg.wallhaven_categories.len() == 3 {
                    self.cfg.wallhaven_categories.chars().collect()
                } else {
                    vec!['1', '1', '1']
                };
                let mut g = chars[0] == '1';
                let mut a = chars[1] == '1';
                let mut p = chars[2] == '1';
                let mut cat_changed = false;
                ui.horizontal(|ui| {
                    if Self::choice_chip(ui, pal, g, &ui_tr(lang, "General", "عام")).clicked() {
                        g = !g;
                        cat_changed = true;
                    }
                    if Self::choice_chip(ui, pal, a, &ui_tr(lang, "Anime", "أنمي")).clicked() {
                        a = !a;
                        cat_changed = true;
                    }
                    if Self::choice_chip(ui, pal, p, &ui_tr(lang, "People", "أشخاص")).clicked() {
                        p = !p;
                        cat_changed = true;
                    }
                });
                if cat_changed {
                    if !g && !a && !p {
                        g = true;
                        a = true;
                        p = true;
                    }
                    self.cfg.wallhaven_categories = format!(
                        "{}{}{}",
                        if g { '1' } else { '0' },
                        if a { '1' } else { '0' },
                        if p { '1' } else { '0' }
                    );
                    dirty = true;
                }
            });
        }

        dirty
    }

    fn ui_transitions(
        &mut self,
        ui: &mut egui::Ui,
        pal: ThemePalette,
        query: &str,
        needs_repaint: &mut bool,
    ) -> bool {
        let mut dirty = false;
        let lang = self.cfg.language;
        if query.is_empty() {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(ui_tr(lang, "Transitions", "الانتقالات"))
                            .family(egui::FontFamily::Name("semibold".into()))
                            .size(23.0)
                            .color(pal.text),
                    );
                    ui.label(
                        egui::RichText::new(ui_tr(
                            lang,
                            "Hover any tile to preview its motion.",
                            "مرر الماوس على أي تأثير لمعاينة حركته.",
                        ))
                        .size(13.0)
                        .color(pal.muted),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if gradient_cta_button(
                        ui,
                        pal,
                        &ui_tr(lang, "Preview Now", "معاينة الآن"),
                        136.0,
                    )
                    .clicked()
                    {
                        self.cfg.save_diff(&mut self.baseline_cfg);
                        spawn_self("--random");
                    }
                });
            });
            ui.add_space(6.0);
        }

        if settings_card_matches(
            query,
            "transition effect expand ripple circle wave diagonal zoom burn random animation تأثير انتقال",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Effect", "التأثير"),
                    &ui_tr_wrap(
                        lang,
                        "Hover a tile to animate its preview. Expand is the calm default.",
                        "مرر فوق أي مربع لمعاينة الحركة. التمدد هو الافتراضي الهادئ.",
                        66,
                    ),
                );
                let cols = 4usize;
                let gap = 10.0;
                let tile_w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32)
                    .max(110.0);
                for row in TransitionKind::ALL.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for &tr in row {
                            if self.transition_tile(
                                ui,
                                pal,
                                tr,
                                self.cfg.transition == tr,
                                tile_w,
                                needs_repaint,
                            ) {
                                self.cfg.transition = tr;
                                dirty = true;
                            }
                        }
                    });
                }
            });
        }

        if settings_card_matches(query, "speed duration fast balanced calm seconds سرعة مدة") {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Speed", "السرعة"),
                    &ui_tr_wrap(
                        lang,
                        "Controls how quickly shader transitions complete.",
                        "تتحكم بسرعة اكتمال تأثيرات الانتقال.",
                        66,
                    ),
                );
                ui.horizontal_wrapped(|ui| {
                    for (secs, en, ar) in [
                        (0.40_f32, "Fast (0.4 s)", "سريع (0.4 ث)"),
                        (0.65_f32, "Balanced (0.65 s)", "متوازن (0.65 ث)"),
                        (1.00_f32, "Calm (1.0 s)", "هادئ (1.0 ث)"),
                    ] {
                        let selected = (self.cfg.duration_secs - secs).abs() < 0.08;
                        if Self::choice_chip(ui, pal, selected, &ui_tr(lang, en, ar)).clicked() {
                            self.cfg.duration_secs = secs;
                            dirty = true;
                        }
                    }
                });
            });
        }

        if settings_card_matches(
            query,
            "start point origin cursor center corner نقطة البداية مؤشر",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Start point", "نقطة البداية"),
                    &ui_tr_wrap(
                        lang,
                        "Where radial effects begin when triggered outside the picker.",
                        "مكان انطلاق التأثيرات الدائرية عند التشغيل خارج العجلة.",
                        66,
                    ),
                );
                ui.horizontal_wrapped(|ui| {
                    for &o in OriginKind::ALL {
                        let lbl = shape_ar_for_egui(origin_label(lang, o));
                        if Self::choice_chip(ui, pal, self.cfg.origin == o, &lbl).clicked() {
                            self.cfg.origin = o;
                            dirty = true;
                        }
                    }
                });
            });
        }

        if settings_card_matches(query, "monitor display multi screen target شاشة شاشات") {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Target monitor", "الشاشة المستهدفة"),
                    &ui_tr_wrap(
                        lang,
                        "Choose whether static wallpapers update across all displays or one monitor.",
                        "اختر تحديث الخلفيات الثابتة على كل الشاشات أو شاشة واحدة محددة.",
                        66,
                    ),
                );
                ui.horizontal_wrapped(|ui| {
                    let count = self.monitors.len().max(1);
                    let all_lbl = ui_tr(
                        lang,
                        &format!("All Monitors ({count})"),
                        &format!("كل الشاشات ({count})"),
                    );
                    if Self::choice_chip(ui, pal, self.cfg.target_monitor < 0, &all_lbl).clicked() {
                        self.cfg.target_monitor = -1;
                        dirty = true;
                    }
                    for (i, &(mw, mh)) in self.monitors.iter().enumerate() {
                        let label = ui_tr(
                            lang,
                            &format!("Monitor {} ({} × {})", i + 1, mw, mh),
                            &format!("الشاشة {} ({} × {})", i + 1, mw, mh),
                        );
                        if Self::choice_chip(ui, pal, self.cfg.target_monitor == i as i32, &label)
                            .clicked()
                        {
                            self.cfg.target_monitor = i as i32;
                            dirty = true;
                        }
                    }
                });
            });
        }

        dirty
    }

    fn ui_general(
        &mut self,
        ui: &mut egui::Ui,
        pal: ThemePalette,
        query: &str,
        dt: f32,
        needs_repaint: &mut bool,
    ) -> bool {
        let mut dirty = false;
        let lang = self.cfg.language;
        if query.is_empty() {
            Self::section_heading(
                ui,
                pal,
                lang,
                &ui_tr(lang, "General", "عام"),
                &ui_tr_wrap(
                    lang,
                    "Language, performance, automation, hotkeys, presets, and updates.",
                    "اللغة والأداء والأتمتة والاختصارات والقوالب والتحديثات.",
                    68,
                ),
            );
        }

        if settings_card_matches(query, "language arabic english لغة عربي انجليزي العربية") {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Language / اللغة", "اللغة / Language"),
                    &ui_tr_wrap(
                        lang,
                        "Switch Tayf's interface, Picker HUD, clock, and tray menu between English and Arabic.",
                        "بدل واجهة طيف وعجلة الخلفيات والساعة وقائمة النظام بين العربية والإنجليزية فورا.",
                        66,
                    ),
                );
                ui.horizontal(|ui| {
                    if Self::choice_chip(
                        ui,
                        pal,
                        self.cfg.language == AppLanguage::English,
                        "English",
                    )
                    .clicked()
                    {
                        self.cfg.language = AppLanguage::English;
                        dirty = true;
                    }
                    let ar_lbl = ui_tr(AppLanguage::Arabic, "Arabic", "العربية");
                    if Self::choice_chip(
                        ui,
                        pal,
                        self.cfg.language == AppLanguage::Arabic,
                        &ar_lbl,
                    )
                    .clicked()
                    {
                        self.cfg.language = AppLanguage::Arabic;
                        dirty = true;
                    }
                });
            });
        }

        if settings_card_matches(
            query,
            "instant mode performance reduce motion startup boot tray windows أداء سرعة تشغيل أصوات",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Performance & startup", "الأداء والتشغيل التلقائي"),
                    &ui_tr_wrap(
                        lang,
                        "Keep idle memory tiny while staying responsive when you press Alt+W.",
                        "حافظ على استهلاك رام ضئيل (~3 MB) مع استجابة فورية عند الضغط.",
                        66,
                    ),
                );
                let mut instant = self.cfg.instant_mode;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Instant mode", "الوضع الفوري"),
                    &ui_tr(
                        lang,
                        "Keep GPU helper warm for 5 min after use, then exit to ~3 MB idle.",
                        "يبقي محرك GPU جاهزا 5 دقائق ثم يعود إلى ~3 MB بالخمول.",
                    ),
                    &mut instant,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.instant_mode = instant;
                    dirty = true;
                    if !self.cfg.instant_mode {
                        crate::daemon::shutdown_gpu_helper();
                    }
                }
                let mut red_m = self.cfg.reduce_motion;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Reduce motion", "تقليل الحركة"),
                    &ui_tr(
                        lang,
                        "Use short calm fades instead of zooms, glides, and hover animations.",
                        "استخدام تلاشي هادئ وقصير بدلا من الحركات والتكبير.",
                    ),
                    &mut red_m,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.reduce_motion = red_m;
                    dirty = true;
                }
                let mut sounds = self.cfg.ui_sounds;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Quiet interface sounds", "أصوات واجهة هادئة"),
                    &ui_tr(
                        lang,
                        "Subtle tactile tick on scroll and soft chime on apply.",
                        "نقرة خفيفة عند التمرير ونغمة هادئة عند تطبيق الخلفية.",
                    ),
                    &mut sounds,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.ui_sounds = sounds;
                    dirty = true;
                    if sounds {
                        crate::win_util::play_ui_sound(true, crate::win_util::UiSound::Tick);
                    }
                }
                let mut st_on = self.startup;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Start with Windows", "التشغيل مع ويندوز"),
                    &ui_tr(
                        lang,
                        "Launch silently in the system tray when you sign in.",
                        "يبدأ بصمت في شريط النظام عند تسجيل الدخول.",
                    ),
                    &mut st_on,
                    dt,
                    needs_repaint,
                ) {
                    self.startup = st_on;
                    set_startup_enabled(self.startup);
                }
            });
        }

        if settings_card_matches(
            query,
            "auto switch schedule timer fullscreen pause game تبديل تلقائي مؤقت ألعاب",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Auto-switch", "التبديل التلقائي"),
                    &ui_tr_wrap(
                        lang,
                        "Automatically rotate wallpapers on a quiet schedule.",
                        "تبديل الخلفيات تلقائيا حسب جدول زمني هادئ.",
                        66,
                    ),
                );
                ui.horizontal_wrapped(|ui| {
                    for (m, en, ar) in [
                        (0, "Off", "إيقاف"),
                        (5, "5 min", "5 د"),
                        (15, "15 min", "15 د"),
                        (30, "30 min", "30 د"),
                        (60, "1 hr", "ساعة"),
                        (180, "3 hr", "3 ساعات"),
                    ] {
                        if Self::choice_chip(
                            ui,
                            pal,
                            self.cfg.auto_switch_minutes == m,
                            &ui_tr(lang, en, ar),
                        )
                        .clicked()
                        {
                            self.cfg.auto_switch_minutes = m;
                            dirty = true;
                        }
                    }
                });
                ui.add_space(2.0);
                let mut pause_fs = self.cfg.pause_when_fullscreen;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Pause in fullscreen", "إيقاف مؤقت بملء الشاشة"),
                    &ui_tr(
                        lang,
                        "Skip scheduled switches while games or fullscreen apps are active.",
                        "تخطي التبديل التلقائي أثناء الألعاب أو التطبيقات بملء الشاشة.",
                    ),
                    &mut pause_fs,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.pause_when_fullscreen = pause_fs;
                    dirty = true;
                }
            });
        }

        if settings_card_matches(
            query,
            "picker features peek space undo z monitor throw 1 2 color mood dots surprise me r accent sync windows restore ميزات معاينة تراجع ألوان",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Picker features", "ميزات العجلة"),
                    &ui_tr_wrap(
                        lang,
                        "Toggle any interactive shortcut on or off.",
                        "فعل أو عطل أي اختصار تفاعلي حسب رغبتك.",
                        66,
                    ),
                );
                let mut f_peek = self.cfg.feature_peek;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Peek (hold Space)", "معاينة سريعة (اضغط Space)"),
                    &ui_tr(
                        lang,
                        "Preview the selected wallpaper full screen until you release.",
                        "عرض الخلفية بملء الشاشة مؤقتا طالما الزر مضغوط.",
                    ),
                    &mut f_peek,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.feature_peek = f_peek;
                    dirty = true;
                }
                let mut f_undo = self.cfg.feature_undo;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Undo (Z)", "تراجع (Z)"),
                    &ui_tr(
                        lang,
                        "Restore the previous wallpaper from inside the picker.",
                        "استعادة الخلفية السابقة بضغطة زر داخل العجلة.",
                    ),
                    &mut f_undo,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.feature_undo = f_undo;
                    dirty = true;
                }
                let mut f_throw = self.cfg.feature_monitor_throw;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Monitor throw (1 / 2)", "إرسال لشاشة محددة (1 / 2)"),
                    &ui_tr(
                        lang,
                        "Send the selected wallpaper to a specific monitor only.",
                        "تطبيق الخلفية المختارة على الشاشة 1 أو 2 فقط.",
                    ),
                    &mut f_throw,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.feature_monitor_throw = f_throw;
                    dirty = true;
                }
                let mut f_mood = self.cfg.feature_color_mood;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Color mood dots", "نقاط تصفية الألوان"),
                    &ui_tr(
                        lang,
                        "Filter wallpapers by dominant tone beside the search bar.",
                        "تصفية الخلفيات حسب اللون السائد بجانب شريط البحث.",
                    ),
                    &mut f_mood,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.feature_color_mood = f_mood;
                    dirty = true;
                }
                let mut f_surp = self.cfg.feature_surprise_me;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Surprise me (R)", "فاجئني (R)"),
                    &ui_tr(
                        lang,
                        "Spin smoothly through cards to a random pick.",
                        "تدوير سلس للعجلة نحو اختيار عشوائي.",
                    ),
                    &mut f_surp,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.feature_surprise_me = f_surp;
                    dirty = true;
                }
                let mut f_accent = self.cfg.feature_accent_sync;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Windows accent sync", "مزامنة لون تمييز ويندوز"),
                    &ui_tr(
                        lang,
                        "Match Windows accent color to each applied wallpaper.",
                        "مطابقة لون نظام ويندوز مع كل خلفية جديدة (قابل للاستعادة).",
                    ),
                    &mut f_accent,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.feature_accent_sync = f_accent;
                    dirty = true;
                    if !self.cfg.feature_accent_sync {
                        self.restore_saved_accent();
                    } else {
                        self.accent_status.clear();
                    }
                }
                if self.cfg.saved_windows_accent.is_some() {
                    ui.add_space(4.0);
                    if Self::action_button(
                        ui,
                        pal,
                        &ui_tr(lang, "Restore Windows accent", "استعادة لون ويندوز الأصلي"),
                        196.0,
                    )
                    .clicked()
                    {
                        self.restore_saved_accent();
                    }
                }
                if !self.accent_status.is_empty() {
                    ui.label(
                        egui::RichText::new(&self.accent_status)
                            .size(12.5)
                            .color(pal.ok),
                    );
                }
            });
        }

        if settings_card_matches(
            query,
            "day night folders daytime nighttime schedule نهار ليل مجلدات",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Day and night folders", "مجلدات النهار والليل"),
                    &ui_tr_wrap(
                        lang,
                        "Use separate wallpaper collections for daytime (6 AM – 6 PM) and nighttime.",
                        "استخدم مجموعتي خلفيات منفصلتين للنهار والليل حسب التوقيت.",
                        66,
                    ),
                );
                let mut dn = self.cfg.use_day_night_folders;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Enable day & night folders", "تفعيل مجلدات النهار والليل"),
                    &ui_tr(
                        lang,
                        "Auto-switch picks from the matching folder based on local time.",
                        "يختار التبديل التلقائي من المجلد المناسب للوقت الحالي.",
                    ),
                    &mut dn,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.use_day_night_folders = dn;
                    dirty = true;
                }
                if self.cfg.use_day_night_folders {
                    let field_w = (ui.available_width() - 168.0).max(200.0);
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [52.0, BTN_MIN_H],
                            egui::Label::new(ui_tr(lang, "Day", "النهار")),
                        );
                        if Self::text_field(
                            ui,
                            &mut self.cfg.day_folder,
                            &ui_tr(lang, "Daytime folder...", "مجلد النهار..."),
                            field_w,
                        )
                        .changed()
                        {
                            dirty = true;
                        }
                        if Self::action_button(ui, pal, &ui_tr(lang, "Browse", "استعراض"), 90.0)
                            .clicked()
                        {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                self.cfg.day_folder = p.to_string_lossy().into_owned();
                                dirty = true;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [52.0, BTN_MIN_H],
                            egui::Label::new(ui_tr(lang, "Night", "الليل")),
                        );
                        if Self::text_field(
                            ui,
                            &mut self.cfg.night_folder,
                            &ui_tr(lang, "Nighttime folder...", "مجلد الليل..."),
                            field_w,
                        )
                        .changed()
                        {
                            dirty = true;
                        }
                        if Self::action_button(ui, pal, &ui_tr(lang, "Browse", "استعراض"), 90.0)
                            .clicked()
                        {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                self.cfg.night_folder = p.to_string_lossy().into_owned();
                                dirty = true;
                            }
                        }
                    });
                }
            });
        }

        if settings_card_matches(
            query,
            "hotkeys shortcuts global keybind alt w random picker اختصارات مفاتيح",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Global hotkeys", "الاختصارات العالمية"),
                    &ui_tr_wrap(
                        lang,
                        "Format examples: Alt+W, Ctrl+Alt+W, Alt+Shift+Space, Ctrl+F9.",
                        "أمثلة الصيغة: Alt+W أو Ctrl+Alt+W أو Alt+Shift+Space.",
                        66,
                    ),
                );
                let picker_valid =
                    crate::win_util::parse_hotkey_spec(&self.cfg.hotkey_picker).is_some();
                let random_valid =
                    crate::win_util::parse_hotkey_spec(&self.cfg.hotkey_random).is_some();
                let mut hk_changed = false;
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [124.0, BTN_MIN_H],
                        egui::Label::new(ui_tr(lang, "Open picker", "فتح طيف")),
                    );
                    if Self::text_field(ui, &mut self.cfg.hotkey_picker, "Alt+W", 200.0).changed() {
                        dirty = true;
                        hk_changed = true;
                    }
                    ui.label(
                        egui::RichText::new(if picker_valid {
                            ui_tr(lang, "Valid", "صالح")
                        } else {
                            ui_tr(lang, "Invalid", "غير صالح")
                        })
                        .size(12.2)
                        .color(if picker_valid { pal.ok } else { pal.err }),
                    );
                });
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [124.0, BTN_MIN_H],
                        egui::Label::new(ui_tr(lang, "Random wallpaper", "خلفية عشوائية")),
                    );
                    if Self::text_field(ui, &mut self.cfg.hotkey_random, "Alt+Shift+W", 200.0)
                        .changed()
                    {
                        dirty = true;
                        hk_changed = true;
                    }
                    ui.label(
                        egui::RichText::new(if random_valid {
                            ui_tr(lang, "Valid", "صالح")
                        } else {
                            ui_tr(lang, "Invalid", "غير صالح")
                        })
                        .size(12.2)
                        .color(if random_valid { pal.ok } else { pal.err }),
                    );
                });
                if hk_changed && picker_valid && random_valid {
                    self.cfg.save_diff(&mut self.baseline_cfg);
                    notify_daemon_reload_hotkeys();
                }
            });
        }

        if settings_card_matches(
            query,
            "cache thumbnail clear config json files preset export import intro كاش اعدادات",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Presets, cache & files", "القوالب والكاش والملفات"),
                    &ui_tr_wrap(
                        lang,
                        "Share your visual setup safely (API keys and folder paths are never exported).",
                        "شارك إعداداتك البصرية بأمان (مفاتيح API ومساراتك الشخصية لا تصدر أبدا).",
                        66,
                    ),
                );
                ui.horizontal_wrapped(|ui| {
                    if Self::action_button(
                        ui,
                        pal,
                        &ui_tr(lang, "Export preset", "تصدير الإعدادات"),
                        136.0,
                    )
                    .clicked()
                    {
                        if let Some(p) = rfd::FileDialog::new()
                            .set_file_name("tayf-preset.json")
                            .add_filter("JSON Preset", &["json"])
                            .save_file()
                        {
                            let preset = WallFlowPreset::from_config(&self.cfg);
                            if let Ok(text) = serde_json::to_string_pretty(&preset) {
                                if fs::write(&p, text).is_ok() {
                                    self.cache_status = ui_tr(
                                        lang,
                                        "Preset exported cleanly (no secrets included).",
                                        "تم تصدير القالب بأمان (بدون أي مفاتيح خاصة).",
                                    );
                                }
                            }
                        }
                    }
                    if Self::action_button(
                        ui,
                        pal,
                        &ui_tr(lang, "Import preset", "استيراد الإعدادات"),
                        136.0,
                    )
                    .clicked()
                    {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("JSON Preset", &["json"])
                            .pick_file()
                        {
                            if let Ok(text) = fs::read_to_string(&p) {
                                if let Ok(preset) = serde_json::from_str::<WallFlowPreset>(&text) {
                                    preset.apply_to(&mut self.cfg);
                                    dirty = true;
                                    self.cache_status = ui_tr(
                                        lang,
                                        "Preset imported and applied.",
                                        "تم استيراد وتطبيق الإعدادات بنجاح.",
                                    );
                                } else {
                                    self.cache_status = ui_tr(
                                        lang,
                                        "Could not parse preset file.",
                                        "تعذر قراءة ملف القالب.",
                                    );
                                }
                            }
                        }
                    }
                    if Self::action_button(
                        ui,
                        pal,
                        &ui_tr(lang, "Clear thumbnail cache", "مسح كاش الصور"),
                        174.0,
                    )
                    .clicked()
                    {
                        let dir = AppConfig::cache_dir().join("ThumbCache");
                        let _ = fs::remove_dir_all(&dir);
                        self.cache_status = ui_tr(
                            lang,
                            "Thumbnail cache cleared.",
                            "تم مسح كاش الصور المصغرة.",
                        );
                    }
                    if Self::action_button(
                        ui,
                        pal,
                        &ui_tr(lang, "Open config.json", "فتح config.json"),
                        146.0,
                    )
                    .clicked()
                    {
                        self.cfg.save_diff(&mut self.baseline_cfg);
                        let _ = Command::new("cmd")
                            .args([
                                "/C",
                                "start",
                                "",
                                &AppConfig::config_path().to_string_lossy(),
                            ])
                            .spawn();
                    }
                    if Self::action_button(
                        ui,
                        pal,
                        &ui_tr(lang, "Replay intro", "إعادة المقدمة"),
                        124.0,
                    )
                    .clicked()
                    {
                        self.cfg.intro_seen = false;
                        dirty = true;
                        self.cache_status = ui_tr(
                            lang,
                            "Welcome intro will appear next time you open Tayf.",
                            "ستظهر المقدمة الترحيبية عند فتح طيف في المرة القادمة.",
                        );
                    }
                });
                if !self.cache_status.is_empty() {
                    ui.label(
                        egui::RichText::new(&self.cache_status)
                            .size(12.5)
                            .color(pal.ok),
                    );
                }
            });
        }

        if settings_card_matches(
            query,
            "updates update version github release about tayf تحديث اصدار",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Updates & About", "التحديثات وحول طيف"),
                    &ui_tr_wrap(
                        lang,
                        &format!(
                            "Tayf v{APP_VERSION} · Checks GitHub Releases only when you click below."
                        ),
                        &format!(
                            "طيف v{APP_VERSION} · يتحقق من إصدارات GitHub فقط عند ضغط الزر."
                        ),
                        66,
                    ),
                );
                ui.horizontal_wrapped(|ui| {
                    let check_lbl = if self.update_checking {
                        ui_tr(lang, "Checking...", "جاري التحقق...")
                    } else {
                        ui_tr(lang, "Check for updates", "التحقق من التحديثات")
                    };
                    let btn = egui::Button::new(
                        egui::RichText::new(check_lbl).size(13.5).color(pal.text),
                    )
                    .fill(pal.well)
                    .stroke(egui::Stroke::new(1.0_f32, pal.border))
                    .rounding(egui::Rounding::same(CONTROL_RADIUS))
                    .min_size(egui::vec2(168.0, BTN_MIN_H));
                    if ui
                        .add_enabled(!self.update_checking, btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.update_checking = true;
                        self.update_ok = None;
                        self.update_url = None;
                        self.update_status = ui_tr(
                            lang,
                            "Checking GitHub Releases...",
                            "جاري فحص GitHub Releases...",
                        );
                        let (tx, rx) = mpsc::channel();
                        std::thread::spawn(move || {
                            let _ = tx.send(check_github_update());
                        });
                        self.update_rx = Some(rx);
                    }

                    if let Some(ref url) = self.update_url {
                        if Self::action_button(
                            ui,
                            pal,
                            &ui_tr(lang, "Open GitHub Release", "فتح صفحة التحديث"),
                            172.0,
                        )
                        .clicked()
                        {
                            let _ = Command::new("cmd").args(["/C", "start", "", url]).spawn();
                        }
                    }
                });
                if !self.update_status.is_empty() {
                    let col = match self.update_ok {
                        Some(true) => pal.ok,
                        Some(false) => pal.err,
                        None => pal.muted,
                    };
                    ui.label(egui::RichText::new(&self.update_status).size(12.5).color(col));
                }
            });
        }

        dirty
    }

    fn restore_saved_accent(&mut self) {
        let saved = self
            .cfg
            .saved_windows_accent
            .take()
            .or_else(|| AppConfig::load().saved_windows_accent);
        self.baseline_cfg.saved_windows_accent = None;
        if let Some(saved) = saved {
            AppConfig::update_on_disk(|d| d.saved_windows_accent = None);
            std::thread::spawn(move || {
                crate::win_util::restore_windows_accent(&saved);
            });
            self.accent_status = ui_tr(
                self.cfg.language,
                "Original Windows accent restored.",
                "تمت استعادة لون تمييز ويندوز الأصلي.",
            );
        }
    }
}

/// Paints the window background canvas: crisp flat OLED/Light, subtle obsidian top aura on Dark,
/// or layered spectral liquid-glass aurora fields for Hyperglass (pure vector GPU shapes, 0 MB RAM).
fn paint_window_backdrop(
    painter: &egui::Painter,
    rect: egui::Rect,
    theme: SettingsTheme,
    pal: ThemePalette,
) {
    painter.rect_filled(rect, egui::Rounding::ZERO, pal.bg);
    match theme {
        SettingsTheme::OledDark | SettingsTheme::Light => {}
        SettingsTheme::Dark => {
            // Very quiet ambient top-right spectral glow (Linear craft)
            let c1 = egui::pos2(rect.right() - rect.width() * 0.14, rect.top() + 40.0);
            for (r, a) in [(260.0, 9u8), (180.0, 12), (110.0, 14)] {
                painter.circle_filled(
                    c1,
                    r,
                    egui::Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), a),
                );
            }
        }
        SettingsTheme::Hyperglass => {
            // Deep diagonal base mesh + soft layered spectral light pools behind frosted glass panels
            let mut mesh = egui::Mesh::default();
            let top_l = egui::Color32::from_rgb(12, 18, 36);
            let top_r = egui::Color32::from_rgb(16, 22, 46);
            let bot_l = egui::Color32::from_rgb(8, 11, 22);
            let bot_r = egui::Color32::from_rgb(12, 14, 30);
            mesh.colored_vertex(rect.left_top(), top_l);
            mesh.colored_vertex(rect.right_top(), top_r);
            mesh.colored_vertex(rect.right_bottom(), bot_r);
            mesh.colored_vertex(rect.left_bottom(), bot_l);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(egui::Shape::mesh(mesh));

            let p1 = egui::pos2(rect.left() + rect.width() * 0.22, rect.top() + rect.height() * 0.18);
            let p2 = egui::pos2(rect.right() - rect.width() * 0.16, rect.top() + rect.height() * 0.26);
            let p3 = egui::pos2(rect.center().x + rect.width() * 0.08, rect.bottom() - rect.height() * 0.14);
            for (center, col, rad, alpha) in [
                (p1, pal.accent, 290.0_f32, 18u8),
                (p1, pal.accent, 180.0, 22),
                (p2, pal.accent_alt, 310.0, 16),
                (p2, pal.accent_alt, 190.0, 22),
                (p3, pal.accent, 280.0, 14),
            ] {
                painter.circle_filled(
                    center,
                    rad,
                    egui::Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), alpha),
                );
            }
        }
    }
}

/// Primary spectral gradient CTA button painted via a 4-vertex horizontal mesh (zero textures).
fn gradient_cta_button(
    ui: &mut egui::Ui,
    pal: ThemePalette,
    label: &str,
    min_w: f32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(min_w, BTN_MIN_H), egui::Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();

    let (c_left, c_right) = if pressed {
        (pal.accent.linear_multiply(0.88), pal.accent_alt.linear_multiply(0.88))
    } else if hovered {
        (
            mix_opaque(pal.accent, egui::Color32::WHITE, 0.12),
            mix_opaque(pal.accent_alt, egui::Color32::WHITE, 0.12),
        )
    } else {
        (pal.accent, pal.accent_alt)
    };

    let painter = ui.painter();
    // Soft ambient halo beneath CTA on hover
    if hovered {
        painter.rect_filled(
            rect.expand(2.0),
            egui::Rounding::same(CONTROL_RADIUS + 2.0),
            egui::Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 38),
        );
    }
    // Rounded fill base + clipped horizontal linear gradient mesh
    painter.rect_filled(rect, egui::Rounding::same(CONTROL_RADIUS), c_left);
    let inner = rect.shrink(1.0);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(inner.left_top(), c_left);
    mesh.colored_vertex(inner.right_top(), c_right);
    mesh.colored_vertex(inner.right_bottom(), c_right);
    mesh.colored_vertex(inner.left_bottom(), c_left);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.with_clip_rect(inner).add(egui::Shape::mesh(mesh));
    // Re-stroke smooth rounded frame so corners stay razor clean
    painter.rect_stroke(
        rect,
        egui::Rounding::same(CONTROL_RADIUS),
        egui::Stroke::new(
            1.2_f32,
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, if hovered { 95 } else { 52 }),
        ),
    );

    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::new(13.5, egui::FontFamily::Name("semibold".into())),
        pal.cta_text,
    );

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn mix_opaque(base: egui::Color32, overlay: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |a: u8, b: u8| ((a as f32) * (1.0 - t) + (b as f32) * t).round() as u8;
    egui::Color32::from_rgb(
        ch(base.r(), overlay.r()),
        ch(base.g(), overlay.g()),
        ch(base.b(), overlay.b()),
    )
}

fn lerp_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 { ((x as f32) + (y as f32 - x as f32) * t).round() as u8 };
    egui::Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

fn draw_search_icon(painter: &egui::Painter, rect: egui::Rect, col: egui::Color32) {
    let stroke = egui::Stroke::new(1.4_f32, col);
    let c = egui::pos2(
        rect.left() + rect.width() * 0.42,
        rect.top() + rect.height() * 0.42,
    );
    let r = rect.width() * 0.30;
    painter.circle_stroke(c, r, stroke);
    painter.line_segment(
        [
            egui::pos2(c.x + r * 0.72, c.y + r * 0.72),
            egui::pos2(rect.right() - 1.5, rect.bottom() - 1.5),
        ],
        stroke,
    );
}

fn draw_tab_icon(painter: &egui::Painter, tab: Tab, r: egui::Rect, col: egui::Color32) {
    let stroke = egui::Stroke::new(1.5_f32, col);
    match tab {
        Tab::Appearance => {
            // Minimalist sparkle / palette prism diamond
            let c = r.center();
            let rad = r.width() * 0.44;
            let pts = vec![
                egui::pos2(c.x, c.y - rad),
                egui::pos2(c.x + rad * 0.78, c.y),
                egui::pos2(c.x, c.y + rad),
                egui::pos2(c.x - rad * 0.78, c.y),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
            painter.circle_filled(c, 2.0, col);
        }
        Tab::Library => {
            let outer = r.shrink(1.0);
            painter.rect_stroke(outer, egui::Rounding::same(3.0), stroke);
            painter.circle_filled(
                egui::pos2(outer.left() + 4.5, outer.top() + 4.5),
                1.4,
                col,
            );
            painter.line_segment(
                [
                    egui::pos2(outer.left() + 2.0, outer.bottom() - 2.5),
                    egui::pos2(outer.center().x - 1.0, outer.center().y + 0.5),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(outer.center().x - 1.0, outer.center().y + 0.5),
                    egui::pos2(outer.right() - 2.0, outer.bottom() - 4.0),
                ],
                stroke,
            );
        }
        Tab::Transitions => {
            painter.circle_stroke(r.center(), r.width() * 0.42, stroke);
            painter.circle_stroke(r.center(), r.width() * 0.18, stroke);
        }
        Tab::General => {
            let y1 = r.top() + r.height() * 0.32;
            let y2 = r.top() + r.height() * 0.68;
            painter.line_segment(
                [egui::pos2(r.left() + 1.0, y1), egui::pos2(r.right() - 1.0, y1)],
                stroke,
            );
            painter.line_segment(
                [egui::pos2(r.left() + 1.0, y2), egui::pos2(r.right() - 1.0, y2)],
                stroke,
            );
            painter.circle_filled(egui::pos2(r.left() + r.width() * 0.34, y1), 2.4, col);
            painter.circle_filled(egui::pos2(r.left() + r.width() * 0.68, y2), 2.4, col);
        }
    }
}

fn draw_transition_preview(
    painter: &egui::Painter,
    canvas: egui::Rect,
    pal: ThemePalette,
    kind: TransitionKind,
    phase: f32,
    selected: bool,
) {
    let p = if phase > 0.0 {
        ease_out_cubic(phase)
    } else {
        0.48
    };
    let old_col = if pal.is_light {
        egui::Color32::from_rgb(230, 236, 246)
    } else {
        egui::Color32::from_rgb(20, 24, 34)
    };
    let new_col = if selected {
        pal.accent.linear_multiply(0.55)
    } else if pal.is_light {
        mix_opaque(old_col, pal.accent, 0.32)
    } else {
        mix_opaque(old_col, pal.accent, 0.34)
    };
    let hi_col = if selected {
        pal.accent
    } else {
        pal.text.linear_multiply(0.75)
    };

    painter.rect_filled(canvas, egui::Rounding::same(7.0), old_col);
    let clipped = painter.with_clip_rect(canvas);
    let c = canvas.center();
    let (w, h) = (canvas.width(), canvas.height());

    match kind {
        TransitionKind::Expand => {
            let cw = egui::lerp((w * 0.24)..=w, p);
            let ch = egui::lerp((h * 0.56)..=h, p);
            let r = egui::Rect::from_center_size(c, egui::vec2(cw, ch));
            clipped.rect(
                r,
                egui::Rounding::same((1.0 - p) * 5.0),
                new_col,
                egui::Stroke::new(1.1_f32, hi_col),
            );
        }
        TransitionKind::Ripple => {
            let rad = p * (w * 0.72);
            clipped.circle_filled(c, rad, new_col);
            clipped.circle_stroke(c, rad, egui::Stroke::new(1.5_f32, hi_col));
            if rad > 7.0 {
                clipped.circle_stroke(
                    c,
                    rad - 5.0,
                    egui::Stroke::new(1.0_f32, hi_col.linear_multiply(0.45)),
                );
            }
        }
        TransitionKind::Circle => {
            let rad = p * (w * 0.72);
            clipped.circle_filled(c, rad, new_col);
            clipped.circle_stroke(c, rad, egui::Stroke::new(1.1_f32, hi_col));
        }
        TransitionKind::Wave => {
            let edge_x = canvas.left() + p * w;
            let mut pts = Vec::with_capacity(14);
            pts.push(egui::pos2(canvas.left(), canvas.top()));
            for i in 0..=10 {
                let fy = i as f32 / 10.0;
                let x = edge_x + (fy * std::f32::consts::TAU + p * 6.0).sin() * 5.0;
                pts.push(egui::pos2(x, canvas.top() + fy * h));
            }
            pts.push(egui::pos2(canvas.left(), canvas.bottom()));
            clipped.add(egui::Shape::convex_polygon(pts, new_col, egui::Stroke::NONE));
            clipped.line_segment(
                [
                    egui::pos2(edge_x, canvas.top()),
                    egui::pos2(edge_x, canvas.bottom()),
                ],
                egui::Stroke::new(1.0_f32, hi_col.linear_multiply(0.55)),
            );
        }
        TransitionKind::Diagonal => {
            let x_top = canvas.left() + p * (w + h * 0.6);
            let x_bot = x_top - h * 0.55;
            let poly = vec![
                egui::pos2(canvas.left(), canvas.top()),
                egui::pos2(x_top, canvas.top()),
                egui::pos2(x_bot, canvas.bottom()),
                egui::pos2(canvas.left(), canvas.bottom()),
            ];
            clipped.add(egui::Shape::convex_polygon(poly, new_col, egui::Stroke::NONE));
            clipped.line_segment(
                [
                    egui::pos2(x_top, canvas.top()),
                    egui::pos2(x_bot, canvas.bottom()),
                ],
                egui::Stroke::new(1.3_f32, hi_col),
            );
        }
        TransitionKind::Zoom => {
            let sc = 0.55 + p * 0.45;
            let r = egui::Rect::from_center_size(c, egui::vec2(w * sc, h * sc));
            clipped.rect_filled(r, egui::Rounding::same(4.0), new_col);
            clipped.rect_stroke(r, egui::Rounding::same(4.0), egui::Stroke::new(1.1_f32, hi_col));
        }
        TransitionKind::Burn => {
            let rad = p * (w * 0.68);
            clipped.circle_filled(c, rad, new_col);
            clipped.circle_stroke(
                c,
                rad,
                egui::Stroke::new(2.2_f32, egui::Color32::from_rgb(245, 130, 62)),
            );
            clipped.circle_stroke(
                c,
                (rad - 1.8).max(0.0),
                egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(252, 224, 148)),
            );
        }
        TransitionKind::Random => {
            let shift = (p * std::f32::consts::TAU).sin() * 3.0;
            for (dx, dy, r) in [(-14.0, -4.0, 7.0), (0.0, 2.0, 9.0), (14.0, -3.0, 7.0)] {
                clipped.circle_filled(
                    egui::pos2(c.x + dx, c.y + dy + shift * (dx / 14.0)),
                    r,
                    new_col,
                );
                clipped.circle_stroke(
                    egui::pos2(c.x + dx, c.y + dy + shift * (dx / 14.0)),
                    r,
                    egui::Stroke::new(1.0_f32, hi_col),
                );
            }
        }
    }
    painter.rect_stroke(
        canvas,
        egui::Rounding::same(7.0),
        egui::Stroke::new(1.0_f32, pal.border_subtle),
    );
}

fn draw_style_preview(
    painter: &egui::Painter,
    canvas: egui::Rect,
    pal: ThemePalette,
    style: PickerStyle,
    edges: CardEdges,
    phase: f32,
    accent_hero: bool,
) {
    let shift = if phase > 0.0 {
        (phase * std::f32::consts::TAU).sin() * 0.55
    } else {
        0.0
    };
    let clipped = painter.with_clip_rect(canvas);
    let c = canvas.center();
    let (w, h) = (canvas.width(), canvas.height());
    let rad = match edges {
        CardEdges::Clean => 2.0,
        CardEdges::Framed => 5.0,
    };

    let hero_base = mix_opaque(egui::Color32::from_rgb(38, 48, 72), pal.accent, 0.42);
    let side_base = if pal.is_light {
        egui::Color32::from_rgb(156, 168, 192)
    } else {
        egui::Color32::from_rgb(40, 47, 64)
    };

    let draw_mini_card = |cx: f32, cy: f32, cw: f32, ch: f32, alpha: f32, is_hero: bool| {
        let r = egui::Rect::from_center_size(egui::pos2(cx, cy), egui::vec2(cw, ch));
        let fill = if is_hero {
            hero_base.linear_multiply(alpha)
        } else {
            side_base.linear_multiply(alpha)
        };
        let stroke = if is_hero && accent_hero {
            egui::Stroke::new(1.25_f32, pal.accent)
        } else if edges == CardEdges::Framed {
            egui::Stroke::new(1.0_f32, pal.border.linear_multiply(alpha))
        } else {
            egui::Stroke::NONE
        };
        clipped.rect(r, egui::Rounding::same(rad), fill, stroke);
    };

    match style {
        PickerStyle::Coverflow => {
            for k in [-3i32, 3, -2, 2, -1, 1, 0] {
                let off = k as f32 + shift;
                let a = off.abs();
                let is_hero = a < 0.45;
                let cw = (w * 0.16) * (1.0 - a * 0.08).max(0.55);
                let ch = (h * 0.72) * (1.0 - a * 0.10).max(0.48);
                let cx = c.x + off * (w * 0.135);
                let alpha = (1.0 - a * 0.22).clamp(0.25, 1.0);
                draw_mini_card(cx, c.y, cw, ch, alpha, is_hero);
            }
        }
        PickerStyle::Cards => {
            for k in [-2i32, 2, -1, 1, 0] {
                let off = k as f32 + shift;
                let a = off.abs();
                let is_hero = a < 0.45;
                let cw = (w * 0.34) * (1.0 - a * 0.16).max(0.52);
                let ch = cw * 0.58;
                let cx = c.x + off * (w * 0.28);
                let alpha = (1.0 - a * 0.28).clamp(0.25, 1.0);
                draw_mini_card(cx, c.y, cw, ch, alpha, is_hero);
            }
        }
        PickerStyle::Orbit => {
            for k in [-3i32, 3, -2, 2, -1, 1, 0] {
                let off = k as f32 + shift;
                let ang = off * 0.44;
                let depth = ang.cos().max(0.0);
                let is_hero = off.abs() < 0.45;
                let cw = (w * 0.24) * (0.55 + 0.45 * depth);
                let ch = cw * 0.62;
                let cx = c.x + ang.sin() * (w * 0.36);
                let cy = c.y + (1.0 - depth) * (h * 0.22);
                let alpha = (0.30 + 0.70 * depth).clamp(0.25, 1.0);
                draw_mini_card(cx, cy, cw, ch, alpha, is_hero);
            }
        }
        PickerStyle::Accordion => {
            let open_w = w * 0.36;
            let slim_w = w * 0.085;
            let gap = 3.0;
            let ch = h * 0.78;
            for k in [-3i32, 3, -2, 2, -1, 1, 0] {
                let off = k as f32 + shift;
                let a = off.abs();
                let exp_f = (-(off * off) * 2.6).exp();
                let cw = slim_w + (open_w - slim_w) * exp_f;
                let first = a.min(1.0);
                let rest = (a - 1.0).max(0.0);
                let cx = c.x
                    + off.signum()
                        * (first * (0.5 * (open_w + slim_w) + gap) + rest * (slim_w + gap));
                let alpha = (0.45 + 0.55 * exp_f).clamp(0.32, 1.0);
                draw_mini_card(cx, c.y, cw, ch, alpha, a < 0.45);
            }
        }
        PickerStyle::FilmRoll => {
            let fw = w * 0.28;
            let fh = h * 0.56;
            let step = fw + 4.5;
            for k in [-2i32, 2, -1, 1, 0] {
                let off = k as f32 + shift;
                let a = off.abs();
                let f = (-(off * off) * 2.4).exp();
                let sc = 0.90 + 0.14 * f;
                let cx = c.x + off * step;
                let cy = c.y - 2.5 * f;
                let alpha = (0.42 + 0.58 * f).clamp(0.30, 1.0);
                draw_mini_card(cx, cy, fw * sc, fh * sc, alpha, a < 0.45);
            }
        }
        PickerStyle::RadialFan => {
            let fw = w * 0.36;
            let fh = h * 0.40;
            for k in [-2i32, 2, -1, 1, 0] {
                let off = k as f32 + shift;
                let a = off.abs();
                let f = (-(off * off) * 2.2).exp();
                let th = off * 0.34;
                let cx = c.x + (1.0 - th.cos()) * (w * 0.24) + a * 3.0;
                let cy = c.y + th.sin() * (h * 0.34);
                let sc = (0.76 + 0.24 * f).clamp(0.60, 1.0);
                let alpha = (0.35 + 0.65 * f).clamp(0.28, 1.0);
                draw_mini_card(cx, cy, fw * sc, fh * sc, alpha, a < 0.45);
            }
        }
    }
}

fn open_in_explorer(path: &str) {
    if !path.is_empty() {
        let p = Path::new(path);
        if !p.exists() {
            let _ = fs::create_dir_all(p);
        }
        let _ = Command::new("explorer").arg(path).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_search_matches_multi_token_case_insensitive() {
        assert!(settings_card_matches("", "anything"));
        assert!(settings_card_matches("  ", "anything"));
        assert!(settings_card_matches("wallhaven api", "Wallhaven API key DPAPI"));
        assert!(settings_card_matches("peek space", "Peek (hold Space) preview"));
        assert!(!settings_card_matches("ripple burn", "Wallhaven API key"));
    }

    #[test]
    fn tab_cycle_wraps_cleanly() {
        assert_eq!(Tab::Appearance.next(), Tab::Library);
        assert_eq!(Tab::Library.next(), Tab::Transitions);
        assert_eq!(Tab::Transitions.next(), Tab::General);
        assert_eq!(Tab::General.next(), Tab::Appearance);
        assert_eq!(Tab::Appearance.prev(), Tab::General);
    }

    #[test]
    fn all_four_themes_build_distinct_palettes() {
        let dark = ThemePalette::from_config(SettingsTheme::Dark, AccentPreset::SpectralIndigo);
        let oled = ThemePalette::from_config(SettingsTheme::OledDark, AccentPreset::SpectralIndigo);
        let light = ThemePalette::from_config(SettingsTheme::Light, AccentPreset::SpectralIndigo);
        let glass =
            ThemePalette::from_config(SettingsTheme::Hyperglass, AccentPreset::SpectralIndigo);

        assert_eq!(oled.bg, egui::Color32::from_rgb(0, 0, 0));
        assert!(light.is_light && !dark.is_light);
        assert!(glass.is_glass && glass.surface.a() < 255);
        assert_ne!(dark.bg, oled.bg);
        assert_ne!(dark.bg, light.bg);
    }
}
