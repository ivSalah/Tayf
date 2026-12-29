use crate::brand_icon::generate_brand_icon_rgba;
use crate::config::{
    AccentPreset, AppConfig, AppLanguage, CardEdges, ClockAlign, ClockColorMode,
    ClockLanguage, ClockMonitorMode, ClockPreset, DesktopClockConfig,
    OriginKind, PickerStyle, SettingsTheme, TransitionKind, WeMonitorMode,
};
use crate::daemon::{notify_daemon_reload_hotkeys, spawn_self, spawn_self_args};
use crate::i18n::{
    accent_preset_label, card_edges_label, clock_align_label,
    clock_color_mode_label, clock_lang_label, clock_monitor_mode_label, clock_preset_label,
    origin_label, settings_theme_label, shape_ar_for_egui, style_label,
    transition_label, ui_tr, ui_tr_wrap, we_monitor_mode_label, wh_sort_label,
};
use crate::theme::{
    ease_out_cubic, expand_bezier, Motion, Radius, Rgb, Spacing, Spring1D, ThemeIcon, ThemeTokens,
    TypeScale,
};
use crate::updater::{check_github_update, UpdateCheckResult, APP_VERSION};
use crate::wallhaven::search_wallhaven;
use crate::win_util::{
    apply_settings_window_dwm_theme, enum_monitors, find_exact_duplicate_images,
    is_startup_enabled, move_file_to_recycle_bin, set_startup_enabled, DuplicateGroup,
};
use eframe::egui;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::System::SystemInformation::GetLocalTime;

const CARD_RADIUS: f32 = Radius::CARD;
const CONTROL_RADIUS: f32 = Radius::CONTROL;
const BTN_MIN_H: f32 = Spacing::ROW_MIN_H;

fn rgb32(c: Rgb) -> egui::Color32 {
    egui::Color32::from_rgb(c.r, c.g, c.b)
}

/// Semantic design tokens for the 3 opaque Settings Studio themes (`Dark`, `OLED Dark`, `Light`)
/// paired dynamically with the user's chosen `AccentPreset`.
#[derive(Clone, Copy, PartialEq, Eq)]
struct ThemePalette {
    is_light: bool,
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
    fn for_cfg(cfg: &AppConfig) -> Self {
        Self::from_config(cfg.settings_theme, cfg.accent_preset)
    }

    fn from_config(theme: SettingsTheme, preset: AccentPreset) -> Self {
        let t = ThemeTokens::from_config(theme, preset);
        Self {
            is_light: t.is_light,
            bg: rgb32(t.bg),
            sidebar: rgb32(t.sidebar),
            surface: rgb32(t.surface),
            surface_hover: rgb32(t.surface_hover),
            well: rgb32(t.well),
            border: rgb32(t.border),
            border_subtle: rgb32(t.border_subtle),
            top_sheen: egui::Color32::from_rgba_unmultiplied(255, 255, 255, t.top_sheen_alpha),
            text: rgb32(t.text),
            muted: rgb32(t.muted),
            accent: rgb32(t.accent),
            accent_alt: rgb32(t.accent_alt),
            accent_soft: rgb32(t.accent_soft),
            cta_text: rgb32(t.cta_text),
            keycap_bg: rgb32(t.keycap_bg),
            keycap_border: rgb32(t.keycap_border),
            ok: rgb32(t.ok),
            err: rgb32(t.err),
        }
    }
}

type ThemeKey = (SettingsTheme, AccentPreset);

fn theme_key_from_cfg(cfg: &AppConfig) -> ThemeKey {
    (cfg.settings_theme, cfg.accent_preset)
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Tab {
    Appearance,
    Clock,
    Library,
    Transitions,
    General,
}

impl Tab {
    const ALL: [Tab; 5] = [
        Tab::Appearance,
        Tab::Clock,
        Tab::Library,
        Tab::Transitions,
        Tab::General,
    ];

    fn label(self, lang: AppLanguage) -> String {
        match self {
            Tab::Appearance => ui_tr(lang, "Appearance", "المظهر"),
            Tab::Clock => ui_tr(lang, "Clock", "الساعة"),
            Tab::Library => ui_tr(lang, "Library", "المكتبة"),
            Tab::Transitions => ui_tr(lang, "Transitions", "الانتقالات"),
            Tab::General => ui_tr(lang, "General", "عام"),
        }
    }

    fn icon(self) -> ThemeIcon {
        match self {
            Tab::Appearance => ThemeIcon::Appearance,
            Tab::Clock => ThemeIcon::Clock,
            Tab::Library => ThemeIcon::Library,
            Tab::Transitions => ThemeIcon::Transitions,
            Tab::General => ThemeIcon::General,
        }
    }

    fn next(self) -> Tab {
        match self {
            Tab::Appearance => Tab::Clock,
            Tab::Clock => Tab::Library,
            Tab::Library => Tab::Transitions,
            Tab::Transitions => Tab::General,
            Tab::General => Tab::Appearance,
        }
    }

    fn prev(self) -> Tab {
        match self {
            Tab::Appearance => Tab::General,
            Tab::Clock => Tab::Appearance,
            Tab::Library => Tab::Clock,
            Tab::Transitions => Tab::Library,
            Tab::General => Tab::Transitions,
        }
    }
}

struct SettingsApp {
    cfg: AppConfig,
    baseline_cfg: AppConfig,
    tab: Tab,
    page_spring: Spring1D,
    search_query: String,
    focus_search_next: bool,
    startup: bool,
    monitors: Vec<(u32, u32)>,
    brand_tex: egui::TextureHandle,
    applied_theme_key: Option<ThemeKey>,
    dwm_synced_key: Option<SettingsTheme>,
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
    toggle_anim: HashMap<u64, Spring1D>,
    last_frame_time: Instant,
    window_visible: bool,
    new_collection_input: String,
    dup_scanning: bool,
    dup_rx: Option<Receiver<Vec<DuplicateGroup>>>,
    dup_groups: Vec<DuplicateGroup>,
    dup_status: String,
    dup_confirm_path: Option<std::path::PathBuf>,
    palette_cache: Option<(String, crate::win_util::WallpaperPalette)>,
    palette_status: String,
    palette_ok: Option<bool>,
    hotkey_probe_picker: Option<bool>,
    hotkey_probe_random: Option<bool>,
    new_profile_name: String,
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
            .with_transparent(false)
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
            let pal = ThemePalette::for_cfg(&cfg);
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
            let applied_theme_key = Some(theme_key_from_cfg(&cfg));
            let now = Instant::now();
            Ok(Box::new(SettingsApp {
                cfg,
                baseline_cfg,
                tab: Tab::Appearance,
                page_spring: Spring1D::new(1.0, Motion::PAGE_SPRING_OMEGA),
                search_query: String::new(),
                focus_search_next: false,
                startup: is_startup_enabled(),
                monitors,
                brand_tex,
                applied_theme_key,
                dwm_synced_key: None,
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
                window_visible: true,
                new_collection_input: String::new(),
                dup_scanning: false,
                dup_rx: None,
                dup_groups: Vec::new(),
                dup_status: String::new(),
                dup_confirm_path: None,
                palette_cache: None,
                palette_status: String::new(),
                palette_ok: None,
                hotkey_probe_picker: None,
                hotkey_probe_random: None,
                new_profile_name: String::new(),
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
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let pal = ThemePalette::for_cfg(&self.cfg);
        [
            pal.bg.r() as f32 / 255.0,
            pal.bg.g() as f32 / 255.0,
            pal.bg.b() as f32 / 255.0,
            1.0,
        ]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let dt = (now - self.last_frame_time).as_secs_f32().clamp(0.001, 0.05);
        self.last_frame_time = now;
        self.frames_seen = self.frames_seen.saturating_add(1);

        let prev_clock = self.cfg.clock.clone();
        let prev_lang = self.cfg.language;
        let prev_auto_min = self.cfg.auto_switch_minutes;
        let prev_day_night = self.cfg.use_day_night_folders;

        let pal = ThemePalette::for_cfg(&self.cfg);
        let cur_theme_key = theme_key_from_cfg(&self.cfg);
        if self.applied_theme_key != Some(cur_theme_key) {
            apply_theme_visuals(ctx, pal);
            self.applied_theme_key = Some(cur_theme_key);
        }
        // Sync native Windows 11 DWM titlebar & border immediately on frame 1 so there is no white flash.
        let cur_dwm_key = self.cfg.settings_theme;
        if self.dwm_synced_key != Some(cur_dwm_key) {
            if apply_settings_window_dwm_theme(self.cfg.settings_theme) {
                self.dwm_synced_key = Some(cur_dwm_key);
            } else if self.frames_seen < 12 {
                ctx.request_repaint();
            }
        }

        let mut dirty = false;
        let mut needs_repaint = false;

        // Track viewport visibility so tile & clock preview animations stop completely when minimized/hidden.
        let screen_check = ctx.screen_rect();
        let minimized = ctx.input(|i| i.viewport().minimized == Some(true));
        self.window_visible = !minimized && screen_check.width() > 16.0 && screen_check.height() > 16.0;

        // Global keyboard shortcuts (Ctrl+F search, Ctrl+1..5 tabs, Alt+Up/Down cycle, Esc clear/close)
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
                self.switch_tab(Tab::Clock);
            } else if i.modifiers.ctrl && i.key_pressed(egui::Key::Num3) {
                self.switch_tab(Tab::Library);
            } else if i.modifiers.ctrl && i.key_pressed(egui::Key::Num4) {
                self.switch_tab(Tab::Transitions);
            } else if i.modifiers.ctrl && i.key_pressed(egui::Key::Num5) {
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

        // Poll background Duplicate Image Finder scan
        if let Some(ref rx) = self.dup_rx {
            match rx.try_recv() {
                Ok(groups) => {
                    let dup_files: usize = groups.iter().map(|g| g.files.len().saturating_sub(1)).sum();
                    self.dup_status = if groups.is_empty() {
                        ui_tr(
                            self.cfg.language,
                            "No exact duplicate images found.",
                            "لم يتم العثور على صور مكررة.",
                        )
                    } else {
                        ui_tr(
                            self.cfg.language,
                            &format!("Found {} group(s) ({dup_files} extra copy/copies).", groups.len()),
                            &format!("تم العثور على {} مجموعة ({dup_files} نسخة مكررة).", groups.len()),
                        )
                    };
                    self.dup_groups = groups;
                    self.dup_scanning = false;
                    self.dup_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => needs_repaint = true,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.dup_scanning = false;
                    self.dup_rx = None;
                }
            }
        }

        // Paint solid opaque window backdrop underneath panels (flat OLED/Light or subtle Dark aura)
        let screen = ctx.screen_rect();
        let bg_painter = ctx.layer_painter(egui::LayerId::background());
        paint_window_backdrop(&bg_painter, screen, self.cfg.settings_theme, pal);

        let page_t = if self.cfg.reduce_motion {
            self.page_spring.snap(1.0);
            1.0
        } else {
            self.page_spring.step(dt);
            if !self.page_spring.is_settled() {
                needs_repaint = true;
            }
            self.page_spring.pos.clamp(0.0, 1.0)
        };

        let recently_saved = self
            .last_saved_at
            .is_some_and(|t| t.elapsed().as_secs_f32() < 1.6);
        if recently_saved && self.window_visible {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }

        // Sleek left icon sidebar
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(Spacing::SIDEBAR_W)
            .frame(
                egui::Frame::none()
                    .fill(pal.sidebar)
                    .stroke(egui::Stroke::new(1.0_f32, pal.border_subtle))
                    .inner_margin(egui::Margin::symmetric(Spacing::LG, Spacing::CARD_PAD)),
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
                            ui.spacing_mut().interact_size.y = Spacing::BADGE_H;
                            ui.spacing_mut().button_padding = egui::vec2(7.0, 2.0);
                            ui.add(
                                egui::Button::new(
                                    egui::RichText::new(format!("v{APP_VERSION}"))
                                        .size(TypeScale::MICRO)
                                        .strong()
                                        .color(pal.accent),
                                )
                                .fill(pal.accent_soft)
                                .stroke(egui::Stroke::new(
                                    1.0_f32,
                                    pal.accent.linear_multiply(0.45),
                                ))
                                .rounding(egui::Rounding::same(Radius::BADGE))
                                .min_size(egui::vec2(48.0, Spacing::BADGE_H))
                                .sense(egui::Sense::hover()),
                            );
                            let toggle_lbl = if lang.is_arabic() {
                                "EN".to_string()
                            } else {
                                ui_tr(AppLanguage::Arabic, "AR", "عربي")
                            };
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(toggle_lbl)
                                            .size(TypeScale::MICRO)
                                            .color(pal.text),
                                    )
                                    .fill(pal.well)
                                    .stroke(egui::Stroke::new(1.0_f32, pal.border))
                                    .rounding(egui::Rounding::same(Radius::BADGE))
                                    .min_size(egui::vec2(40.0, Spacing::BADGE_H)),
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

                ui.add_space(Spacing::LG);

                // Quick settings search box (Ctrl+F) — compact crisp pill height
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
                    .inner_margin(egui::Margin::symmetric(10.0, 5.0))
                    .show(ui, |ui| {
                        ui.spacing_mut().interact_size.y = Spacing::SEARCH_H - 10.0;
                        ui.horizontal(|ui| {
                            let (icon_rect, _) =
                                ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                            draw_search_icon(ui.painter(), icon_rect, pal.muted);
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.search_query)
                                    .id(search_id)
                                    .frame(false)
                                    .hint_text(ui_tr(lang, "Search (Ctrl+F)", "بحث (Ctrl+F)"))
                                    .desired_width(142.0),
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

        // Main scrollable content panel over the solid theme backdrop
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
                                Tab::Clock => {
                                    dirty |= self.ui_clock(ui, pal, "", dt, &mut needs_repaint)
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
                        ui.add_space(Spacing::XL);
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
            if self.cfg.clock != prev_clock
                || (self.cfg.clock.enabled && self.cfg.language != prev_lang)
            {
                crate::desktop_clock::sync_clock_process(self.cfg.clock.enabled);
            }
            if self.cfg.auto_switch_minutes != prev_auto_min
                || self.cfg.use_day_night_folders != prev_day_night
            {
                notify_daemon_reload_hotkeys();
            }
            // Immediately apply visual & DWM theme changes on the next frame (60+ fps slider response)
            let next_key = theme_key_from_cfg(&self.cfg);
            if self.applied_theme_key != Some(next_key) {
                let next_pal = ThemePalette::for_cfg(&self.cfg);
                apply_theme_visuals(ctx, next_pal);
                self.applied_theme_key = Some(next_key);
                needs_repaint = true;
            }
            let next_dwm_key = self.cfg.settings_theme;
            if self.dwm_synced_key != Some(next_dwm_key) {
                if apply_settings_window_dwm_theme(self.cfg.settings_theme) {
                    self.dwm_synced_key = Some(next_dwm_key);
                }
                needs_repaint = true;
            }
        }
        if needs_repaint && self.window_visible {
            ctx.request_repaint();
        }
    }
}

impl SettingsApp {
    fn switch_tab(&mut self, next: Tab) {
        if self.tab != next {
            self.tab = next;
            if self.cfg.reduce_motion {
                self.page_spring.snap(1.0);
            } else {
                self.page_spring.pos = 0.0;
                self.page_spring.vel = 0.0;
                self.page_spring.set_target(1.0);
            }
            self.tile_hover_started.clear();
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
        let _ = tab.icon();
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
            egui::Rounding::same(Radius::PILL - 3.0),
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
        let r = resp.response.rect;
        let painter = ui.painter();
        let inset = CARD_RADIUS * 0.72;
        if r.width() > inset * 2.0 + 8.0 {
            // Crisp 1 px subtle top highlight along the card edge
            painter.line_segment(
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
                    .size(TypeScale::PAGE_TITLE)
                    .color(pal.text),
            );
            ui.label(
                egui::RichText::new(subtitle)
                    .size(TypeScale::BODY)
                    .color(pal.muted),
            );
        });
        ui.add_space(Spacing::SM);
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
                    .size(TypeScale::CARD_TITLE)
                    .color(pal.text),
            );
            if !desc.is_empty() {
                ui.label(
                    egui::RichText::new(desc)
                        .size(TypeScale::CAPTION)
                        .color(pal.muted),
                );
            }
        });
        ui.add_space(Spacing::XS);
    }

    fn sub_label(ui: &mut egui::Ui, pal: ThemePalette, lang: AppLanguage, text: &str) {
        let align = if lang.is_arabic() {
            egui::Align::Max
        } else {
            egui::Align::Min
        };
        ui.with_layout(egui::Layout::top_down(align), |ui| {
            ui.label(
                egui::RichText::new(text)
                    .size(TypeScale::SUB_LABEL)
                    .color(pal.muted),
            );
        });
    }

    fn action_button(
        ui: &mut egui::Ui,
        pal: ThemePalette,
        label: &str,
        min_w: f32,
    ) -> egui::Response {
        ui.add(
            egui::Button::new(egui::RichText::new(label).size(TypeScale::BODY).color(pal.text))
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
                .margin(egui::Margin::symmetric(Spacing::MD, 10.0)),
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
        let spring = self
            .toggle_anim
            .entry(key)
            .or_insert_with(|| Spring1D::new(target, Motion::TOGGLE_SPRING_OMEGA));
        if self.cfg.reduce_motion {
            spring.snap(target);
        } else {
            spring.set_target(target);
            spring.step(dt);
            if !spring.is_settled() {
                *needs_repaint = true;
            }
        }
        let t = spring.pos.clamp(0.0, 1.0);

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

    /// Clean horizontal studio slider row with live value pill and double-click reset to default.
    #[allow(clippy::too_many_arguments)]
    fn slider_row(
        ui: &mut egui::Ui,
        pal: ThemePalette,
        lang: AppLanguage,
        label: &str,
        value: &mut f32,
        min: f32,
        max: f32,
        default_val: f32,
        step: f32,
        value_text: &str,
    ) -> bool {
        let mut changed = false;
        let rtl = lang.is_arabic();
        let row_w = ui.available_width();
        let row_h = 36.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(row_w, row_h), egui::Sense::hover());

        let label_w = 152.0_f32.min(row_w * 0.34);
        let pill_w = 56.0;
        let pad = 10.0;

        let (label_x, label_align, track_left, track_right, pill_cx) = if rtl {
            (
                rect.right() - 4.0,
                egui::Align2::RIGHT_CENTER,
                rect.left() + pill_w + pad + 4.0,
                rect.right() - label_w - pad,
                rect.left() + pill_w * 0.5 + 2.0,
            )
        } else {
            (
                rect.left() + 4.0,
                egui::Align2::LEFT_CENTER,
                rect.left() + label_w + pad,
                rect.right() - pill_w - pad - 4.0,
                rect.right() - pill_w * 0.5 - 2.0,
            )
        };

        let track_rect = egui::Rect::from_min_max(
            egui::pos2(track_left, rect.top() + 4.0),
            egui::pos2(track_right.max(track_left + 60.0), rect.bottom() - 4.0),
        );
        let resp = ui.interact(
            track_rect,
            ui.id().with(("slider_row", hash_key(label))),
            egui::Sense::click_and_drag(),
        );

        let span = (max - min).max(0.0001);
        if resp.double_clicked() {
            let next = default_val.clamp(min, max);
            if (next - *value).abs() > 0.0005 {
                *value = next;
                changed = true;
            }
        } else if resp.dragged() || resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let frac = ((pos.x - track_rect.left()) / track_rect.width()).clamp(0.0, 1.0);
                let mut next = min + frac * span;
                if step > 0.0 {
                    next = (next / step).round() * step;
                }
                next = next.clamp(min, max);
                if (next - *value).abs() > 0.0005 {
                    *value = next;
                    changed = true;
                }
            }
        }

        let frac = ((*value - min) / span).clamp(0.0, 1.0);
        let hovered = resp.hovered();
        let active = resp.dragged();
        let painter = ui.painter();

        // Label
        painter.text(
            egui::pos2(label_x, rect.center().y),
            label_align,
            label,
            egui::FontId::proportional(13.2),
            if hovered || active { pal.text } else { pal.muted },
        );

        // Track rail
        let cy = track_rect.center().y;
        let rail = egui::Rect::from_min_max(
            egui::pos2(track_rect.left(), cy - 3.0),
            egui::pos2(track_rect.right(), cy + 3.0),
        );
        painter.rect(
            rail,
            egui::Rounding::same(3.0),
            pal.well,
            egui::Stroke::new(1.0_f32, pal.border_subtle),
        );

        // Filled spectral progress segment
        let thumb_x = egui::lerp(rail.left()..=rail.right(), frac);
        if thumb_x > rail.left() + 1.0 {
            let fill_r = egui::Rect::from_min_max(rail.min, egui::pos2(thumb_x, rail.max.y));
            painter.rect_filled(fill_r, egui::Rounding::same(3.0), pal.accent);
        }

        // Tactile circular thumb with specular ring
        let thumb_c = egui::pos2(thumb_x, cy);
        if hovered || active {
            painter.circle_filled(
                thumb_c,
                if active { 11.5 } else { 9.5 },
                egui::Color32::from_rgba_unmultiplied(
                    pal.accent.r(),
                    pal.accent.g(),
                    pal.accent.b(),
                    52,
                ),
            );
        }
        let thumb_fill = if pal.is_light {
            egui::Color32::WHITE
        } else {
            egui::Color32::from_rgb(248, 250, 255)
        };
        painter.circle_filled(thumb_c, if active { 7.2 } else { 6.5 }, thumb_fill);
        painter.circle_stroke(
            thumb_c,
            if active { 7.2 } else { 6.5 },
            egui::Stroke::new(1.8_f32, pal.accent),
        );

        // Live percentage/value pill
        let pill = egui::Rect::from_center_size(
            egui::pos2(pill_cx, rect.center().y),
            egui::vec2(pill_w, 24.0),
        );
        painter.rect(
            pill,
            egui::Rounding::same(7.0),
            if active { pal.accent_soft } else { pal.keycap_bg },
            egui::Stroke::new(
                1.0_f32,
                if active { pal.accent } else { pal.keycap_border },
            ),
        );
        painter.text(
            pill.center(),
            egui::Align2::CENTER_CENTER,
            value_text,
            egui::FontId::new(11.5, egui::FontFamily::Name("semibold".into())),
            if active { pal.text } else { pal.muted },
        );

        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        changed
    }

    fn hover_phase(&mut self, id_key: u64, active: bool, needs_repaint: &mut bool) -> f32 {
        if !active || !self.window_visible || self.cfg.reduce_motion {
            self.tile_hover_started.remove(&id_key);
            return 0.0;
        }
        let start = *self
            .tile_hover_started
            .entry(id_key)
            .or_insert_with(Instant::now);
        *needs_repaint = true;
        (start.elapsed().as_secs_f32() % 2.2) / 2.2
    }

    /// Seamless transition preview loop phase `(progress, reset_fade, cycle_idx)`.
    /// Animates ONLY when hovered or selected AND window is visible AND reduce_motion is OFF.
    fn transition_preview_phase(
        &mut self,
        id_key: u64,
        active: bool,
        needs_repaint: &mut bool,
    ) -> (f32, f32, usize) {
        if !active || !self.window_visible || self.cfg.reduce_motion {
            self.tile_hover_started.remove(&id_key);
            return (0.56, 0.0, 0);
        }
        let start = *self
            .tile_hover_started
            .entry(id_key)
            .or_insert_with(Instant::now);
        *needs_repaint = true;
        seamless_transition_loop_phase(start.elapsed().as_secs_f32())
    }

    /// Interactive mini-window visual selector card for `Dark`, `OLED Dark`, and `Light`.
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
        let clip = painter.with_clip_rect(preview);
        painter.rect_filled(preview, egui::Rounding::same(8.0), tp.bg);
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
                egui::Stroke::new(2.0_f32, tp.text.linear_multiply(0.85)),
            );
            clip.line_segment(
                [
                    egui::pos2(cr.left() + 6.0, cr.center().y + 4.0),
                    egui::pos2(cr.left() + cr.width() * 0.34, cr.center().y + 4.0),
                ],
                egui::Stroke::new(1.5_f32, tp.muted.linear_multiply(0.7)),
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
        painter.rect_stroke(
            preview,
            egui::Rounding::same(8.0),
            egui::Stroke::new(1.0_f32, tp.border),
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
        chip_w: f32,
    ) -> bool {
        let label = shape_ar_for_egui(accent_preset_label(self.cfg.language, preset));
        let ([r1, g1, b1], [r2, g2, b2]) = if pal.is_light {
            preset.rgb_pair_light()
        } else {
            preset.rgb_pair()
        };
        let c1 = egui::Color32::from_rgb(r1, g1, b1);
        let c2 = egui::Color32::from_rgb(r2, g2, b2);

        let size = egui::vec2(chip_w, BTN_MIN_H);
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
        let rtl = self.cfg.language.is_arabic();
        let size = egui::vec2(tile_w, 104.0);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        let hovered = resp.hovered();
        let focused = resp.has_focus();
        let active = hovered || selected;
        let (progress, reset_fade, cycle_idx) = self.transition_preview_phase(
            hash_key(&format!("tr_{}", kind.name())),
            active,
            needs_repaint,
        );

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
            egui::Stroke::new(1.1_f32, pal.accent.linear_multiply(0.68))
        } else {
            egui::Stroke::new(1.0_f32, pal.border)
        };

        let painter = ui.painter();
        painter.rect(rect, egui::Rounding::same(12.0), bg, border);

        // Subtle top specular highlight on hover/selection
        if active && !pal.is_light {
            painter.line_segment(
                [
                    egui::pos2(rect.left() + 12.0, rect.top() + 1.0),
                    egui::pos2(rect.right() - 12.0, rect.top() + 1.0),
                ],
                egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(if selected { 36 } else { 22 })),
            );
        }

        let canvas = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 8.0, rect.top() + 8.0),
            egui::pos2(rect.right() - 8.0, rect.bottom() - 30.0),
        );
        draw_transition_preview(
            painter,
            canvas,
            pal,
            kind,
            TransitionPreviewParams {
                progress,
                reset_fade,
                cycle_idx,
                selected,
                rtl,
            },
        );

        // Selected status indicator dot on the trailing top corner (RTL-aware)
        if selected {
            let dot_x = if rtl {
                canvas.left() + 9.0
            } else {
                canvas.right() - 9.0
            };
            let dot_c = egui::pos2(dot_x, canvas.top() + 9.0);
            painter.circle_filled(dot_c, 5.0, egui::Color32::from_black_alpha(130));
            painter.circle_filled(dot_c, 3.2, pal.accent);
        }

        painter.text(
            egui::pos2(rect.center().x, rect.bottom() - 15.0),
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
        let rtl = self.cfg.language.is_arabic();
        let size = egui::vec2(tile_w, 108.0);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        let hovered = resp.hovered();
        let focused = resp.has_focus();
        let active = hovered || selected;
        let phase =
            self.hover_phase(hash_key(&format!("st_{}", style.name())), active, needs_repaint);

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
            egui::Stroke::new(1.1_f32, pal.accent.linear_multiply(0.68))
        } else {
            egui::Stroke::new(1.0_f32, pal.border)
        };

        let painter = ui.painter();
        painter.rect(rect, egui::Rounding::same(12.0), bg, border);
        if active && !pal.is_light {
            painter.line_segment(
                [
                    egui::pos2(rect.left() + 12.0, rect.top() + 1.0),
                    egui::pos2(rect.right() - 12.0, rect.top() + 1.0),
                ],
                egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(if selected { 36 } else { 22 })),
            );
        }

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
        if selected {
            let dot_x = if rtl {
                canvas.left() + 9.0
            } else {
                canvas.right() - 9.0
            };
            let dot_c = egui::pos2(dot_x, canvas.top() + 9.0);
            painter.circle_filled(dot_c, 5.0, egui::Color32::from_black_alpha(120));
            painter.circle_filled(dot_c, 3.2, pal.accent);
        }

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
                    "Instant preview of your picker layout, card edges, and active theme.",
                    "معاينة فورية لتخطيط العجلة وحواف البطاقات والسمة النشطة.",
                    68,
                ),
            );
            let avail_w = ui.available_width();
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(avail_w, 128.0), egui::Sense::hover());
            let painter = ui.painter();

            let bg_fill = match self.cfg.settings_theme {
                SettingsTheme::Dark => egui::Color32::from_rgb(11, 12, 15),
                SettingsTheme::OledDark => egui::Color32::from_rgb(0, 0, 0),
                SettingsTheme::Light => egui::Color32::from_rgb(236, 240, 246),
            };
            painter.rect(
                rect,
                egui::Rounding::same(Radius::TILE),
                bg_fill,
                egui::Stroke::new(1.0_f32, pal.border),
            );
            let clip = painter.with_clip_rect(rect);

            // Subtle calm stage horizon band (zero harsh banded circles)
            let horizon = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 1.0, rect.center().y + 10.0),
                egui::pos2(rect.right() - 1.0, rect.bottom() - 10.0),
            );
            clip.rect_filled(
                horizon,
                egui::Rounding::ZERO,
                if pal.is_light {
                    egui::Color32::from_rgb(229, 234, 243)
                } else {
                    egui::Color32::from_rgb(15, 17, 23)
                },
            );

            // Taskbar strip (always visible and clean)
            let tb = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 1.0, rect.bottom() - 10.0),
                egui::pos2(rect.right() - 1.0, rect.bottom() - 1.0),
            );
            clip.rect_filled(
                tb,
                egui::Rounding::same(2.0),
                if pal.is_light {
                    egui::Color32::from_rgb(220, 226, 236)
                } else {
                    egui::Color32::from_rgb(8, 10, 15)
                },
            );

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
                settings_theme_label(lang, self.cfg.settings_theme)
            ));
            painter.text(
                egui::pos2(rect.right() - 12.0, rect.top() + 14.0),
                egui::Align2::RIGHT_CENTER,
                summary,
                egui::FontId::proportional(11.5),
                if pal.is_light {
                    egui::Color32::from_rgb(76, 86, 106)
                } else {
                    egui::Color32::from_rgb(176, 186, 206)
                },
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
        dirty |= self.ui_clock(ui, pal, query, dt, needs_repaint);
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
                            "Try searching for \"theme\", \"clock\", \"oled\", \"wallpaper engine\", \"ripple\", or \"history\".",
                            "جرب البحث عن \"ثيم\" أو \"ساعة\" أو \"أوليد\" أو \"شاشات\" أو \"انتقال\" أو \"سجل\".",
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
                    "Theme, spectral accent, and picker layout.",
                    "السمة واللون الطيفي وتخطيط العجلة.",
                    68,
                ),
            );
            self.draw_live_look_card(ui, pal);
        }

        if settings_card_matches(
            query,
            "theme dark oled light appearance studio color سمة ثيم داكن فاتح أوليد مظهر لون",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Theme", "السمة"),
                    &ui_tr_wrap(
                        lang,
                        "Switch instantly between Obsidian Dark, pitch-black OLED, and crisp Light surfaces.",
                        "بدل فورا بين الداكن، أوليد الأسود النقي، والوضع الفاتح الهادئ.",
                        66,
                    ),
                );
                let cols = SettingsTheme::ALL.len();
                let gap = 10.0;
                let tile_w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32)
                    .max(140.0);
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
                let accent_gap = Spacing::SM;
                let accent_cols = AccentPreset::ALL.len();
                let accent_w = ((ui.available_width() - accent_gap * (accent_cols as f32 - 1.0))
                    / accent_cols as f32)
                    .max(106.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = accent_gap;
                    for &preset in AccentPreset::ALL {
                        if self.accent_swatch_chip(
                            ui,
                            pal,
                            preset,
                            self.cfg.accent_preset == preset,
                            accent_w,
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
            "palette colors json windows terminal scheme export swatches لوحة ألوان تيرمنال تصدير",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Wallpaper palette export", "تصدير لوحة ألوان الخلفية"),
                    &ui_tr_wrap(
                        lang,
                        "Extract a cohesive color scheme from your active wallpaper as JSON or a Windows Terminal scheme (backs up existing settings first).",
                        "استخرج لوحة ألوان متناغمة من خلفيتك الحالية كملف JSON أو كثيم لـ Windows Terminal (مع نسخة احتياطية تلقائية قبل التعديل).",
                        66,
                    ),
                );
                let mut pal_on = self.cfg.feature_palette_export;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Enable palette extraction & export", "تفعيل استخراج وتصدير الألوان"),
                    &ui_tr(
                        lang,
                        "Off by default. Extracts colors only on demand — zero background cost.",
                        "مغلق افتراضيا. يستخرج الألوان عند الطلب فقط بدون أي استهلاك بالخلفية.",
                    ),
                    &mut pal_on,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.feature_palette_export = pal_on;
                    dirty = true;
                }

                if self.cfg.feature_palette_export {
                    let wp_path = if !self.cfg.last_wallpaper.is_empty()
                        && Path::new(&self.cfg.last_wallpaper).is_file()
                    {
                        self.cfg.last_wallpaper.clone()
                    } else {
                        enum_monitors()
                            .into_iter()
                            .find(|m| m.is_primary)
                            .and_then(|m| crate::win_util::get_wallpaper_for_monitor(m.bounds))
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    };

                    if !wp_path.is_empty()
                        && self
                            .palette_cache
                            .as_ref()
                            .is_none_or(|(cached_p, _)| !cached_p.eq_ignore_ascii_case(&wp_path))
                    {
                        if let Ok(extracted) =
                            crate::win_util::extract_palette_from_file(Path::new(&wp_path))
                        {
                            self.palette_cache = Some((wp_path.clone(), extracted));
                        }
                    }

                    if let Some((_, ref extracted)) = self.palette_cache {
                        ui.add_space(4.0);
                        // Visual swatch strip: Background + 5 wallpaper swatches + Foreground
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = Spacing::SM;
                            let mut preview_hexes: Vec<(&str, &str)> = Vec::with_capacity(7);
                            preview_hexes.push(("BG", &extracted.background));
                            for (idx, sw) in extracted.swatches.iter().enumerate() {
                                let tag = match idx {
                                    0 => "AC",
                                    1 => "S2",
                                    2 => "S3",
                                    3 => "S4",
                                    _ => "S5",
                                };
                                preview_hexes.push((tag, sw));
                            }
                            preview_hexes.push(("FG", &extracted.foreground));

                            for (_tag, hex) in preview_hexes {
                                let c32 = parse_hex_color(hex).unwrap_or(pal.accent);
                                let (r, resp) = ui.allocate_exact_size(
                                    egui::vec2(78.0, 32.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect(
                                    r,
                                    egui::Rounding::same(Radius::BADGE),
                                    pal.well,
                                    egui::Stroke::new(1.0_f32, pal.border),
                                );
                                let sw_r = egui::Rect::from_min_size(
                                    egui::pos2(r.left() + 6.0, r.center().y - 7.0),
                                    egui::vec2(14.0, 14.0),
                                );
                                ui.painter().rect(
                                    sw_r,
                                    egui::Rounding::same(4.0),
                                    c32,
                                    egui::Stroke::new(1.0_f32, pal.border),
                                );
                                ui.painter().text(
                                    egui::pos2(sw_r.right() + 6.0, r.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    hex,
                                    egui::FontId::monospace(10.5),
                                    pal.muted,
                                );
                                resp.on_hover_text(hex);
                            }
                        });

                        ui.add_space(6.0);
                        let extracted_clone = extracted.clone();
                        ui.horizontal_wrapped(|ui| {
                            if Self::action_button(
                                ui,
                                pal,
                                &ui_tr(lang, "Export JSON", "تصدير JSON"),
                                136.0,
                            )
                            .clicked()
                            {
                                if let Some(dest) = rfd::FileDialog::new()
                                    .set_file_name("tayf-palette.json")
                                    .add_filter("Palette JSON", &["json"])
                                    .save_file()
                                {
                                    match crate::win_util::export_palette_json_to_path(
                                        &extracted_clone,
                                        &dest,
                                    ) {
                                        Ok(()) => {
                                            self.palette_ok = Some(true);
                                            self.palette_status = ui_tr(
                                                lang,
                                                "Palette JSON exported successfully.",
                                                "تم تصدير ملف الألوان JSON بنجاح.",
                                            );
                                        }
                                        Err(e) => {
                                            self.palette_ok = Some(false);
                                            self.palette_status = e;
                                        }
                                    }
                                }
                            }

                            if Self::action_button(
                                ui,
                                pal,
                                &ui_tr(
                                    lang,
                                    "Export to Windows Terminal",
                                    "تصدير إلى Windows Terminal",
                                ),
                                212.0,
                            )
                            .clicked()
                            {
                                let wt_target =
                                    crate::win_util::detect_windows_terminal_settings_path()
                                        .or_else(|| {
                                            rfd::FileDialog::new()
                                                .set_title("Select Windows Terminal settings.json")
                                                .add_filter("JSON", &["json"])
                                                .pick_file()
                                        });
                                if let Some(wt_path) = wt_target {
                                    match crate::win_util::install_windows_terminal_scheme(
                                        &wt_path,
                                        &extracted_clone,
                                    ) {
                                        Ok(bak) => {
                                            let bak_name = bak
                                                .file_name()
                                                .and_then(|s| s.to_str())
                                                .unwrap_or("backup");
                                            self.palette_ok = Some(true);
                                            self.palette_status = ui_tr(
                                                lang,
                                                &format!(
                                                    "Added \"Tayf Wallpaper\" scheme to Windows Terminal (backup saved: {bak_name})."
                                                ),
                                                &format!(
                                                    "تمت إضافة ثيم \"Tayf Wallpaper\" إلى Windows Terminal (النسخة الاحتياطية: {bak_name})."
                                                ),
                                            );
                                        }
                                        Err(e) => {
                                            self.palette_ok = Some(false);
                                            self.palette_status = e;
                                        }
                                    }
                                } else {
                                    self.palette_ok = Some(false);
                                    self.palette_status = ui_tr(
                                        lang,
                                        "Windows Terminal settings.json not found.",
                                        "لم يتم العثور على ملف settings.json الخاص بـ Windows Terminal.",
                                    );
                                }
                            }

                            if Self::action_button(
                                ui,
                                pal,
                                &ui_tr(lang, "Refresh", "تحديث"),
                                92.0,
                            )
                            .clicked()
                            {
                                self.palette_cache = None;
                                self.palette_status.clear();
                            }
                        });
                    } else {
                        ui.label(
                            egui::RichText::new(ui_tr(
                                lang,
                                "Apply a local wallpaper first to preview and export its color palette.",
                                "طبّق خلفية محلية أولاً لمعاينة وتصدير لوحة ألوانها.",
                            ))
                            .size(TypeScale::CAPTION)
                            .color(pal.muted),
                        );
                    }

                    if !self.palette_status.is_empty() {
                        let col = match self.palette_ok {
                            Some(true) => pal.ok,
                            Some(false) => pal.err,
                            None => pal.muted,
                        };
                        ui.label(
                            egui::RichText::new(&self.palette_status)
                                .size(TypeScale::CAPTION)
                                .color(col),
                        );
                    }
                }
            });
        }

        if settings_card_matches(
            query,
            "profiles profile folder transition accent workspace presets switch بروفايل ملف تعريف مجلد انتقال لون",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Profiles", "ملفات التعريف"),
                    &ui_tr_wrap(
                        lang,
                        "Bundle a wallpaper folder, transition effect, and spectral accent into one-click profiles.",
                        "اجمع مجلد الخلفيات وتأثير الانتقال واللون الطيفي في ملفات تعريف سريعة بضغطة زر.",
                        66,
                    ),
                );
                let mut prof_on = self.cfg.feature_profiles;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Enable wallpaper profiles", "تفعيل ملفات التعريف"),
                    &ui_tr(
                        lang,
                        "Off by default. Switch profiles here or via the picker Command Palette.",
                        "مغلق افتراضيا. بدّل الملفات من هنا أو من لوحة أوامر طيف.",
                    ),
                    &mut prof_on,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.feature_profiles = prof_on;
                    dirty = true;
                }

                if self.cfg.feature_profiles {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let fw = (ui.available_width() - 166.0).max(160.0);
                        let resp = Self::text_field(
                            ui,
                            &mut self.new_profile_name,
                            &ui_tr(lang, "Profile name (e.g. Work, Night)...", "اسم الملف (مثل: عمل، ليل)..."),
                            fw,
                        );
                        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if Self::action_button(
                            ui,
                            pal,
                            &ui_tr(lang, "Save current", "حفظ الحالي"),
                            148.0,
                        )
                        .clicked()
                            || enter
                        {
                            let nm = self.new_profile_name.trim().to_string();
                            if self.cfg.upsert_profile_from_current(&nm) {
                                self.new_profile_name.clear();
                                dirty = true;
                            }
                        }
                    });

                    if self.cfg.profiles.is_empty() {
                        ui.label(
                            egui::RichText::new(ui_tr(
                                lang,
                                "No profiles saved yet. Name your current folder + transition + accent above.",
                                "لا توجد ملفات تعريف محفوظة بعد. احفظ إعدادك الحالي بالأعلى.",
                            ))
                            .size(TypeScale::CAPTION)
                            .color(pal.muted),
                        );
                    } else {
                        ui.add_space(6.0);
                        let profiles_snap = self.cfg.profiles.clone();
                        let mut to_apply: Option<String> = None;
                        let mut to_delete: Option<String> = None;
                        for prof in &profiles_snap {
                            let is_active = self.cfg.active_profile.eq_ignore_ascii_case(&prof.name);
                            let ([r, g, b], _) = if pal.is_light {
                                prof.accent_preset.rgb_pair_light()
                            } else {
                                prof.accent_preset.rgb_pair()
                            };
                            let sw_col = egui::Color32::from_rgb(r, g, b);
                            let short_dir = Path::new(&prof.folder)
                                .file_name()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_else(|| prof.folder.clone());
                            egui::Frame::none()
                                .fill(if is_active { pal.accent_soft } else { pal.well })
                                .stroke(egui::Stroke::new(
                                    if is_active { 1.3_f32 } else { 1.0_f32 },
                                    if is_active { pal.accent } else { pal.border },
                                ))
                                .rounding(egui::Rounding::same(CONTROL_RADIUS))
                                .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (dot_r, _) = ui.allocate_exact_size(
                                            egui::vec2(12.0, 12.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().circle_filled(dot_r.center(), 5.0, sw_col);
                                        ui.vertical(|ui| {
                                            ui.label(
                                                egui::RichText::new(shape_ar_for_egui(&prof.name))
                                                    .family(egui::FontFamily::Name("semibold".into()))
                                                    .size(13.5)
                                                    .color(pal.text),
                                            );
                                            let meta = format!(
                                                "{short_dir} · {} · {}",
                                                transition_label(lang, prof.transition),
                                                accent_preset_label(lang, prof.accent_preset),
                                            );
                                            ui.label(
                                                egui::RichText::new(shape_ar_for_egui(&meta))
                                                    .size(11.5)
                                                    .color(pal.muted),
                                            );
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if Self::action_button(ui, pal, "×", 36.0).clicked() {
                                                    to_delete = Some(prof.name.clone());
                                                }
                                                let apply_lbl = if is_active {
                                                    ui_tr(lang, "Active", "نشط")
                                                } else {
                                                    ui_tr(lang, "Apply", "تطبيق")
                                                };
                                                if Self::choice_chip(ui, pal, is_active, &apply_lbl)
                                                    .clicked()
                                                {
                                                    to_apply = Some(prof.name.clone());
                                                }
                                            },
                                        );
                                    });
                                });
                            ui.add_space(4.0);
                        }
                        if let Some(name) = to_apply {
                            if self.cfg.apply_profile(&name) {
                                dirty = true;
                            }
                        }
                        if let Some(name) = to_delete {
                            if self.cfg.remove_profile(&name) {
                                dirty = true;
                            }
                        }
                    }
                }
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
                    &ui_tr(lang, "Cards & accents", "البطاقات والألوان"),
                    &ui_tr_wrap(
                        lang,
                        "Card edge framing, dynamic accent color, and subtle interactive cues.",
                        "حواف البطاقات، اللون الديناميكي، واللمسات التفاعلية الخفيفة.",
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

    fn clock_preset_tile(
        &self,
        ui: &mut egui::Ui,
        pal: ThemePalette,
        preset: ClockPreset,
        selected: bool,
        tile_w: f32,
    ) -> bool {
        let size = egui::vec2(tile_w, 92.0);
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
            egui::Stroke::new(1.5_f32, pal.accent)
        } else if hovered {
            egui::Stroke::new(1.0_f32, pal.accent.linear_multiply(0.65))
        } else {
            egui::Stroke::new(1.0_f32, pal.border)
        };
        let painter = ui.painter();
        painter.rect(rect, egui::Rounding::same(12.0), bg, border);

        let canvas = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 7.0, rect.top() + 7.0),
            egui::pos2(rect.right() - 7.0, rect.bottom() - 28.0),
        );
        draw_clock_preset_mini(painter, canvas, pal, preset, selected);

        painter.text(
            egui::pos2(rect.center().x, rect.bottom() - 14.0),
            egui::Align2::CENTER_CENTER,
            shape_ar_for_egui(clock_preset_label(self.cfg.language, preset)),
            egui::FontId::new(
                12.2,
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

    fn ui_clock(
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
                &ui_tr(lang, "Clock", "الساعة"),
                &ui_tr_wrap(
                    lang,
                    "An adaptive Rainmeter-style desktop clock behind your windows. Uses 0 MB when off.",
                    "ساعة تفاعلية أنيقة على سطح المكتب خلف النوافذ المفتوحة. تستهلك 0 ميجا عند الإيقاف.",
                    68,
                ),
            );
        }

        // 1. Live Clock Preview Card
        if settings_card_matches(
            query,
            "clock desktop enable widget preview live rainmeter mond ساعة سطح المكتب تفعيل معاينة",
        ) {
            Self::show_card(ui, pal, |ui| {
                let mut enabled = self.cfg.clock.enabled;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Enable Desktop Clock", "تفعيل ساعة سطح المكتب"),
                    &ui_tr(
                        lang,
                        "Show an adaptive desktop clock behind open windows. Uses 0 MB when off.",
                        "عرض ساعة تفاعلية على سطح المكتب خلف النوافذ. تستهلك 0 ميجا عند الإيقاف.",
                    ),
                    &mut enabled,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.clock.enabled = enabled;
                    dirty = true;
                }

                ui.add_space(4.0);
                let avail_w = ui.available_width();
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(avail_w, 140.0), egui::Sense::hover());
                draw_live_clock_canvas(ui.painter(), rect, pal, lang, &self.cfg.clock);
                // Tick preview smoothly at 1 s when seconds are shown, or 15 s otherwise — stopped when hidden.
                if self.window_visible {
                    ui.ctx().request_repaint_after(Duration::from_millis(
                        if self.cfg.clock.show_seconds { 1000 } else { 15_000 },
                    ));
                }
            });
        }

        // 2. Clock Style Presets Card
        if settings_card_matches(
            query,
            "clock preset style mond classic editorial glass pill stacked bold minimal line ساعة تصميم ستايل موند كبسولة",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Clock Style Presets", "تصاميم الساعة"),
                    &ui_tr_wrap(
                        lang,
                        "Pick a curated desktop clock silhouette inspired by Mond and modern editorial layouts.",
                        "اختر تصميما منتقى لساعة سطح المكتب مستوحى من موند والتصاميم الحديثة.",
                        66,
                    ),
                );
                let cols = ClockPreset::ALL.len();
                let gap = 8.0;
                let tile_w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32)
                    .max(96.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for &preset in ClockPreset::ALL {
                        if self.clock_preset_tile(
                            ui,
                            pal,
                            preset,
                            self.cfg.clock.preset == preset,
                            tile_w,
                        ) {
                            self.cfg.clock.preset = preset;
                            dirty = true;
                        }
                    }
                });
            });
        }

        // 3. Content & Format Card
        if settings_card_matches(
            query,
            "clock content format weekday date time 24h seconds language follow app english arabic ساعة يوم تاريخ وقت ثواني لغة",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Content & Format", "المحتوى والتنسيق"),
                    &ui_tr_wrap(
                        lang,
                        "Choose which time elements appear and whether the clock follows your app language.",
                        "اختر عناصر الوقت التي تظهر ولغة عرض اليوم والتاريخ.",
                        66,
                    ),
                );
                let mut show_wd = self.cfg.clock.show_weekday;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Show Weekday", "إظهار اسم اليوم"),
                    &ui_tr(
                        lang,
                        "Display the current day of the week headline.",
                        "عرض عنوان اسم اليوم الحالي.",
                    ),
                    &mut show_wd,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.clock.show_weekday = show_wd;
                    if !self.cfg.clock.show_weekday
                        && !self.cfg.clock.show_date
                        && !self.cfg.clock.show_time
                    {
                        self.cfg.clock.show_time = true;
                    }
                    dirty = true;
                }

                let mut show_dt = self.cfg.clock.show_date;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Show Date", "إظهار التاريخ"),
                    &ui_tr(
                        lang,
                        "Display the calendar day, month, and year.",
                        "عرض اليوم والشهر والسنة.",
                    ),
                    &mut show_dt,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.clock.show_date = show_dt;
                    if !self.cfg.clock.show_weekday
                        && !self.cfg.clock.show_date
                        && !self.cfg.clock.show_time
                    {
                        self.cfg.clock.show_time = true;
                    }
                    dirty = true;
                }

                let mut show_tm = self.cfg.clock.show_time;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Show Time", "إظهار الوقت"),
                    &ui_tr(
                        lang,
                        "Display the live hours and minutes readout.",
                        "عرض الساعات والدقائق بشكل مباشر.",
                    ),
                    &mut show_tm,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.clock.show_time = show_tm;
                    if !self.cfg.clock.show_weekday
                        && !self.cfg.clock.show_date
                        && !self.cfg.clock.show_time
                    {
                        self.cfg.clock.show_weekday = true;
                    }
                    dirty = true;
                }

                let mut t24 = self.cfg.clock.time_24h;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "24-Hour Time", "نظام 24 ساعة"),
                    &ui_tr(
                        lang,
                        "Display 14:30 instead of 02:30 PM.",
                        "عرض 14:30 بدلا من 02:30 م.",
                    ),
                    &mut t24,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.clock.time_24h = t24;
                    dirty = true;
                }

                let mut secs = self.cfg.clock.show_seconds;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Show Seconds", "إظهار الثواني"),
                    &ui_tr(
                        lang,
                        "Refresh every second (when off, wakes only once per minute).",
                        "تحديث كل ثانية (عند الإيقاف يتحدث مرة واحدة كل دقيقة).",
                    ),
                    &mut secs,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.clock.show_seconds = secs;
                    dirty = true;
                }

                ui.add_space(6.0);
                Self::sub_label(ui, pal, lang, &ui_tr(lang, "Clock Language", "لغة الساعة"));
                ui.horizontal_wrapped(|ui| {
                    for &cl in ClockLanguage::ALL {
                        let lbl = shape_ar_for_egui(clock_lang_label(lang, cl));
                        if Self::choice_chip(ui, pal, self.cfg.clock.clock_lang == cl, &lbl)
                            .clicked()
                        {
                            self.cfg.clock.clock_lang = cl;
                            dirty = true;
                        }
                    }
                });
            });
        }

        // 4. Placement & Monitors Card
        if settings_card_matches(
            query,
            "clock placement monitor display all primary specific alignment left center right lock position drag sync reset موقع شاشة محاذاة قفل",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Placement & Monitors", "الموقع والشاشات"),
                    &ui_tr_wrap(
                        lang,
                        "Choose which displays host the clock. Drag the clock directly on your desktop when unlocked.",
                        "اختر الشاشات التي تعرض الساعة. اسحب الساعة مباشرة على سطح المكتب عند فتح القفل.",
                        66,
                    ),
                );
                let mon_n = self.monitors.len().max(1);
                Self::sub_label(
                    ui,
                    pal,
                    lang,
                    &ui_tr(
                        lang,
                        &format!("Displays ({mon_n} connected)"),
                        &format!("الشاشات ({mon_n} متصلة)"),
                    ),
                );
                ui.horizontal_wrapped(|ui| {
                    for &mode in ClockMonitorMode::ALL {
                        let lbl = shape_ar_for_egui(clock_monitor_mode_label(lang, mode));
                        if Self::choice_chip(ui, pal, self.cfg.clock.monitor_mode == mode, &lbl)
                            .clicked()
                        {
                            self.cfg.clock.monitor_mode = mode;
                            dirty = true;
                        }
                    }
                });

                if self.cfg.clock.monitor_mode == ClockMonitorMode::Specific {
                    ui.add_space(4.0);
                    Self::sub_label(
                        ui,
                        pal,
                        lang,
                        &ui_tr(lang, "Select Display", "اختر الشاشة"),
                    );
                    ui.horizontal_wrapped(|ui| {
                        for idx in 0..mon_n {
                            let lbl = if let Some(&(mw, mh)) = self.monitors.get(idx) {
                                format!("{} ({mw}×{mh})", idx + 1)
                            } else {
                                format!("{}", idx + 1)
                            };
                            if Self::choice_chip(
                                ui,
                                pal,
                                self.cfg.clock.monitor_index == idx,
                                &lbl,
                            )
                            .clicked()
                            {
                                self.cfg.clock.monitor_index = idx;
                                dirty = true;
                            }
                        }
                    });
                }

                ui.add_space(6.0);
                Self::sub_label(ui, pal, lang, &ui_tr(lang, "Alignment", "المحاذاة"));
                ui.horizontal_wrapped(|ui| {
                    for &al in ClockAlign::ALL {
                        let lbl = shape_ar_for_egui(clock_align_label(lang, al));
                        if Self::choice_chip(ui, pal, self.cfg.clock.alignment == al, &lbl)
                            .clicked()
                        {
                            self.cfg.clock.alignment = al;
                            dirty = true;
                        }
                    }
                });

                ui.add_space(4.0);
                let mut locked = self.cfg.clock.locked;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Lock Position", "قفل الموقع"),
                    &ui_tr(
                        lang,
                        "Disable dragging so clicks pass straight through to desktop icons.",
                        "قفل الموقع لتمرير النقرات لأيقونات سطح المكتب.",
                    ),
                    &mut locked,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.clock.locked = locked;
                    dirty = true;
                }

                if self.monitors.len() > 1 {
                    let mut sync_pos = self.cfg.clock.sync_positions;
                    if self.toggle_row(
                        ui,
                        pal,
                        &ui_tr(lang, "Sync Position Across Monitors", "مزامنة الموقع بين الشاشات"),
                        &ui_tr(
                            lang,
                            "Mirror the same clock position across every display.",
                            "تطبيق نفس موقع الساعة تلقائيا على كل الشاشات.",
                        ),
                        &mut sync_pos,
                        dt,
                        needs_repaint,
                    ) {
                        self.cfg.clock.sync_positions = sync_pos;
                        dirty = true;
                    }
                }

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if Self::action_button(
                        ui,
                        pal,
                        &ui_tr(lang, "Reset Position to Center", "إعادة الموقع للمنتصف"),
                        192.0,
                    )
                    .clicked()
                    {
                        self.cfg.clock.offset_x = 0;
                        self.cfg.clock.offset_y = -140;
                        self.cfg.clock.per_monitor_offsets.clear();
                        dirty = true;
                    }
                    ui.label(
                        egui::RichText::new(ui_tr(
                            lang,
                            &format!(
                                "Offset: X {} · Y {}",
                                self.cfg.clock.offset_x, self.cfg.clock.offset_y
                            ),
                            &format!(
                                "الإزاحة: X {} · Y {}",
                                self.cfg.clock.offset_x, self.cfg.clock.offset_y
                            ),
                        ))
                        .size(12.0)
                        .color(pal.muted),
                    );
                });
            });
        }

        // 5. Typography & Color Card
        if settings_card_matches(
            query,
            "clock typography font anurati segoe quicksand bahnschrift consolas georgia scale size letter spacing opacity shadow color hex adaptive white ivory highlight first letter mond خط حجم تباعد شفافية ظل لون",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Typography & Color", "الخطوط والألوان"),
                    &ui_tr_wrap(
                        lang,
                        "Fine-tune typeface, scale, tracking, opacity, shadow depth, and adaptive accent tinting.",
                        "اضبط الخط والحجم وتباعد الأحرف والشفافية والظل ولون التمييز التفاعلي.",
                        66,
                    ),
                );
                Self::sub_label(ui, pal, lang, &ui_tr(lang, "Font Family", "نوع الخط"));
                ui.horizontal_wrapped(|ui| {
                    for font_name in [
                        "Auto",
                        "Anurati",
                        "Segoe UI Light",
                        "Quicksand",
                        "Bahnschrift",
                        "Consolas",
                        "Georgia",
                    ] {
                        let lbl = if font_name == "Auto" {
                            ui_tr(lang, "Auto", "تلقائي")
                        } else {
                            font_name.to_string()
                        };
                        let selected = self.cfg.clock.font_family.eq_ignore_ascii_case(font_name);
                        if Self::choice_chip(ui, pal, selected, &lbl).clicked() {
                            self.cfg.clock.font_family = font_name.to_string();
                            dirty = true;
                        }
                    }
                });
                let font_w = ui.available_width().min(360.0);
                if Self::text_field(
                    ui,
                    &mut self.cfg.clock.font_family,
                    &ui_tr(
                        lang,
                        "Or type any installed Windows font name...",
                        "أو اكتب اسم أي خط مثبت في ويندوز...",
                    ),
                    font_w,
                )
                .changed()
                {
                    dirty = true;
                }

                ui.add_space(6.0);
                let scale_pct = format!("{}%", (self.cfg.clock.scale * 100.0).round() as i32);
                if Self::slider_row(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Size Scale", "حجم الساعة"),
                    &mut self.cfg.clock.scale,
                    0.60,
                    1.80,
                    1.00,
                    0.02,
                    &scale_pct,
                ) {
                    dirty = true;
                }
                let spacing_pct =
                    format!("{}%", (self.cfg.clock.letter_spacing * 100.0).round() as i32);
                if Self::slider_row(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Letter Spacing", "تباعد الأحرف"),
                    &mut self.cfg.clock.letter_spacing,
                    0.00,
                    2.00,
                    1.00,
                    0.05,
                    &spacing_pct,
                ) {
                    dirty = true;
                }
                let opacity_pct = format!("{}%", (self.cfg.clock.opacity * 100.0).round() as i32);
                if Self::slider_row(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Opacity", "الشفافية"),
                    &mut self.cfg.clock.opacity,
                    0.30,
                    1.00,
                    0.94,
                    0.01,
                    &opacity_pct,
                ) {
                    dirty = true;
                }
                let shadow_pct =
                    format!("{}%", (self.cfg.clock.shadow_strength * 100.0).round() as i32);
                if Self::slider_row(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Shadow Strength", "قوة الظل"),
                    &mut self.cfg.clock.shadow_strength,
                    0.00,
                    1.00,
                    0.65,
                    0.01,
                    &shadow_pct,
                ) {
                    dirty = true;
                }

                ui.add_space(6.0);
                Self::sub_label(ui, pal, lang, &ui_tr(lang, "Color Mode", "وضع اللون"));
                ui.horizontal_wrapped(|ui| {
                    for &cm in ClockColorMode::ALL {
                        let lbl = shape_ar_for_egui(clock_color_mode_label(lang, cm));
                        if Self::choice_chip(ui, pal, self.cfg.clock.color_mode == cm, &lbl)
                            .clicked()
                        {
                            self.cfg.clock.color_mode = cm;
                            dirty = true;
                        }
                    }
                });

                if self.cfg.clock.color_mode == ClockColorMode::Custom {
                    ui.add_space(4.0);
                    let parsed = parse_hex_color(&self.cfg.clock.custom_color_hex);
                    ui.horizontal(|ui| {
                        let (sw_rect, _) = ui
                            .allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::hover());
                        ui.painter().rect(
                            sw_rect,
                            egui::Rounding::same(8.0),
                            parsed.unwrap_or(egui::Color32::WHITE),
                            egui::Stroke::new(1.2_f32, pal.border),
                        );
                        if Self::text_field(
                            ui,
                            &mut self.cfg.clock.custom_color_hex,
                            "#FFFFFF",
                            148.0,
                        )
                        .changed()
                        {
                            dirty = true;
                        }
                        ui.label(
                            egui::RichText::new(if parsed.is_some() {
                                ui_tr(lang, "Valid", "صالح")
                            } else {
                                ui_tr(lang, "Use #RRGGBB", "استخدم #RRGGBB")
                            })
                            .size(12.2)
                            .color(if parsed.is_some() { pal.ok } else { pal.err }),
                        );
                    });
                }

                ui.add_space(4.0);
                let mut acc_first = self.cfg.clock.accent_first_letter;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Highlight First Letter", "تمييز الحرف الأول"),
                    &ui_tr(
                        lang,
                        "Mond-inspired spectral accent on the first weekday character.",
                        "تمييز الحرف الأول من اليوم باللون الطيفي بأسلوب موند.",
                    ),
                    &mut acc_first,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.clock.accent_first_letter = acc_first;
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
            "history recent wallpapers previous undo back سجل خلفيات سابقة حديثة",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Wallpaper history", "سجل الخلفيات"),
                    &ui_tr_wrap(
                        lang,
                        "Remember up to 40 recently applied wallpapers so you can return to any of them (press H in Tayf or apply below).",
                        "يحفظ آخر 40 خلفية تم تطبيقها للعودة لأي منها بسهولة (اضغط H داخل طيف أو طبقها أدناه).",
                        66,
                    ),
                );
                let mut f_hist = self.cfg.feature_history;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Enable wallpaper history", "تفعيل سجل الخلفيات"),
                    &ui_tr(
                        lang,
                        "Tracks applied wallpapers locally on this PC (never uploaded).",
                        "يحفظ سجل الخلفيات محلياً على جهازك فقط.",
                    ),
                    &mut f_hist,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.feature_history = f_hist;
                    dirty = true;
                }
                if self.cfg.feature_history {
                    if self.cfg.wallpaper_history.is_empty() {
                        ui.label(
                            egui::RichText::new(ui_tr(
                                lang,
                                "No history entries yet. Apply any wallpaper to populate this list.",
                                "لا توجد عناصر في السجل بعد. طبق أي خلفية لتظهر هنا.",
                            ))
                            .size(12.5)
                            .color(pal.muted),
                        );
                    } else {
                        ui.add_space(4.0);
                        let mut apply_p: Option<String> = None;
                        for path_s in self.cfg.wallpaper_history.iter().take(10) {
                            let name = Path::new(path_s)
                                .file_name()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_else(|| path_s.clone());
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(shape_ar_for_egui(&name))
                                        .size(12.5)
                                        .color(pal.text),
                                )
                                .on_hover_text(path_s);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if Self::action_button(
                                            ui,
                                            pal,
                                            &ui_tr(lang, "Apply", "تطبيق"),
                                            76.0,
                                        )
                                        .clicked()
                                        {
                                            apply_p = Some(path_s.clone());
                                        }
                                    },
                                );
                            });
                        }
                        if let Some(p) = apply_p {
                            spawn_self_args(&["--apply", &p]);
                        }
                        ui.add_space(4.0);
                        if Self::action_button(
                            ui,
                            pal,
                            &ui_tr(lang, "Clear history", "مسح السجل"),
                            126.0,
                        )
                        .clicked()
                        {
                            self.cfg.wallpaper_history.clear();
                            dirty = true;
                        }
                    }
                }
            });
        }

        if settings_card_matches(
            query,
            "duplicate finder clean recycle bin copies scan مكرر تكرار سلة المحذوفات تنظيف",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Duplicate image finder", "الباحث عن الصور المكررة"),
                    &ui_tr_wrap(
                        lang,
                        "Finds byte-identical copies in your wallpaper folder. Never deletes without confirmation and always uses the Windows Recycle Bin.",
                        "يكتشف النسخ المتطابقة في مجلد الخلفيات. لا يحذف أبداً دون تأكيد ويستخدم سلة محذوفات ويندوز دائماً.",
                        66,
                    ),
                );
                ui.horizontal(|ui| {
                    let scan_lbl = if self.dup_scanning {
                        ui_tr(lang, "Scanning...", "جاري الفحص...")
                    } else {
                        ui_tr(lang, "Scan for duplicates", "فحص التكرارات")
                    };
                    if Self::action_button(ui, pal, &scan_lbl, 172.0).clicked() && !self.dup_scanning {
                        self.dup_scanning = true;
                        self.dup_confirm_path = None;
                        self.dup_status.clear();
                        let folder = self.cfg.wallpaper_folder.clone();
                        let (tx, rx) = mpsc::channel();
                        self.dup_rx = Some(rx);
                        std::thread::spawn(move || {
                            let groups = find_exact_duplicate_images(&folder);
                            let _ = tx.send(groups);
                        });
                    }
                    if !self.dup_status.is_empty() {
                        ui.label(
                            egui::RichText::new(&self.dup_status)
                                .size(12.5)
                                .color(pal.muted),
                        );
                    }
                });

                if let Some(confirm_p) = self.dup_confirm_path.clone() {
                    ui.add_space(6.0);
                    let fname = confirm_p
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| confirm_p.to_string_lossy().into_owned());
                    egui::Frame::none()
                        .fill(pal.well)
                        .stroke(egui::Stroke::new(1.2_f32, pal.err))
                        .rounding(egui::Rounding::same(10.0))
                        .inner_margin(egui::Margin::same(10.0))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(ui_tr(
                                    lang,
                                    &format!("Move \"{fname}\" to Windows Recycle Bin?"),
                                    &format!("نقل \"{fname}\" إلى سلة محذوفات ويندوز؟"),
                                ))
                                .size(13.0)
                                .color(pal.text),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if Self::action_button(
                                    ui,
                                    pal,
                                    &ui_tr(lang, "Confirm Recycle", "تأكيد النقل للسلة"),
                                    148.0,
                                )
                                .clicked()
                                {
                                    match move_file_to_recycle_bin(&confirm_p) {
                                        Ok(()) => {
                                            for g in &mut self.dup_groups {
                                                g.files.retain(|f| f != &confirm_p);
                                            }
                                            self.dup_groups.retain(|g| g.files.len() >= 2);
                                            self.dup_status = ui_tr(
                                                lang,
                                                "Moved to Recycle Bin.",
                                                "تم النقل إلى سلة المحذوفات.",
                                            );
                                        }
                                        Err(e) => {
                                            self.dup_status = e;
                                        }
                                    }
                                    self.dup_confirm_path = None;
                                }
                                if Self::action_button(
                                    ui,
                                    pal,
                                    &ui_tr(lang, "Cancel", "إلغاء"),
                                    88.0,
                                )
                                .clicked()
                                {
                                    self.dup_confirm_path = None;
                                }
                            });
                        });
                }

                if !self.dup_groups.is_empty() {
                    ui.add_space(6.0);
                    let mut ask_recycle: Option<std::path::PathBuf> = None;
                    for (gi, grp) in self.dup_groups.iter().take(12).enumerate() {
                        let mb = grp.size_bytes as f64 / (1024.0 * 1024.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "#{} · {:.2} MB · {} files",
                                gi + 1,
                                mb,
                                grp.files.len()
                            ))
                            .family(egui::FontFamily::Name("semibold".into()))
                            .size(12.5)
                            .color(pal.accent),
                        );
                        for (fi, path) in grp.files.iter().enumerate() {
                            let short = path
                                .file_name()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_else(|| path.to_string_lossy().into_owned());
                            ui.horizontal(|ui| {
                                let badge = if fi == 0 {
                                    ui_tr(lang, "[Keep]", "[إبقاء]")
                                } else {
                                    ui_tr(lang, "[Copy]", "[مكرر]")
                                };
                                ui.label(
                                    egui::RichText::new(format!("{badge}  {short}"))
                                        .size(12.5)
                                        .color(if fi == 0 { pal.ok } else { pal.text }),
                                )
                                .on_hover_text(path.to_string_lossy().as_ref());
                                if fi > 0
                                    && Self::action_button(
                                        ui,
                                        pal,
                                        &ui_tr(lang, "Recycle", "للسلة"),
                                        80.0,
                                    )
                                    .clicked()
                                {
                                    ask_recycle = Some(path.clone());
                                }
                            });
                        }
                    }
                    if let Some(p) = ask_recycle {
                        self.dup_confirm_path = Some(p);
                    }
                }
            });
        }

        if settings_card_matches(
            query,
            "collections tags organize favorites labels مجموعات وسوم تصنيفات",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Collections & tags", "المجموعات والوسوم"),
                    &ui_tr_wrap(
                        lang,
                        "Organize wallpapers beyond favorites. In Tayf press G to filter by collection, Shift+G to tag, or search #tag.",
                        "نظم خلفياتك خارج المفضلة. داخل طيف اضغط G للتصفية، Shift+G لإضافة وسم، أو ابحث بـ #الوسم.",
                        66,
                    ),
                );
                let mut f_col = self.cfg.feature_collections;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Enable collections & tags", "تفعيل المجموعات والوسوم"),
                    &ui_tr(
                        lang,
                        "Adds collection filtering (G), tagging (Shift+G), and #tag search.",
                        "يضيف تصفية المجموعات (G) والوسم (Shift+G) والبحث بـ #وسم.",
                    ),
                    &mut f_col,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.feature_collections = f_col;
                    dirty = true;
                }
                if self.cfg.feature_collections {
                    ui.add_space(4.0);
                    let field_w = (ui.available_width() - 108.0).max(180.0);
                    ui.horizontal(|ui| {
                        let resp = Self::text_field(
                            ui,
                            &mut self.new_collection_input,
                            &ui_tr(lang, "New collection name (e.g. Minimal, OLED)...", "اسم مجموعة جديدة..."),
                            field_w,
                        );
                        let enter_add = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if (Self::action_button(ui, pal, &ui_tr(lang, "Add", "إضافة"), 92.0).clicked() || enter_add)
                            && self.cfg.add_collection(&self.new_collection_input)
                        {
                            self.new_collection_input.clear();
                            dirty = true;
                        }
                    });
                    if !self.cfg.collections.is_empty() {
                        ui.add_space(6.0);
                        let mut remove_col: Option<String> = None;
                        ui.horizontal_wrapped(|ui| {
                            for col in &self.cfg.collections {
                                let count = self.cfg.collection_item_count(col);
                                let lbl = format!("#{col} ({count})  ×");
                                if Self::choice_chip(ui, pal, count > 0, &shape_ar_for_egui(&lbl)).clicked() {
                                    remove_col = Some(col.clone());
                                }
                            }
                        });
                        if let Some(rc) = remove_col {
                            self.cfg.remove_collection(&rc);
                            dirty = true;
                        }
                    }
                }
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
        let rtl = lang.is_arabic();
        if query.is_empty() {
            if rtl {
                ui.horizontal(|ui| {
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
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.vertical(|ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                ui.label(
                                    egui::RichText::new(ui_tr(lang, "Transitions", "الانتقالات"))
                                        .family(egui::FontFamily::Name("semibold".into()))
                                        .size(23.0)
                                        .color(pal.text),
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                ui.label(
                                    egui::RichText::new(ui_tr(
                                        lang,
                                        "Selected and hovered tiles preview their live shader motion.",
                                        "المربع المحدد أو تحت المؤشر يعرض معاينة حقيقية للتأثير.",
                                    ))
                                    .size(13.0)
                                    .color(pal.muted),
                                );
                            });
                        });
                    });
                });
            } else {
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
                                "Selected and hovered tiles preview their live shader motion.",
                                "المربع المحدد أو تحت المؤشر يعرض معاينة حقيقية للتأثير.",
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
            }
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
                let mut pause_bat = self.cfg.pause_on_battery;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Pause on battery", "إيقاف مؤقت على البطارية"),
                    &ui_tr(
                        lang,
                        "Skip scheduled switches when running on laptop battery power.",
                        "تخطي التبديل التلقائي عند التشغيل على طاقة البطارية.",
                    ),
                    &mut pause_bat,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.pause_on_battery = pause_bat;
                    dirty = true;
                }
                let mut pause_fx = self.cfg.pause_effects_in_game_battery;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(
                        lang,
                        "Quiet effects in games / battery",
                        "تخفيف التأثيرات أثناء الألعاب / البطارية",
                    ),
                    &ui_tr(
                        lang,
                        "Use minimal motion when fullscreen apps are active or on battery.",
                        "تقليل التأثيرات البصرية تلقائيا أثناء الألعاب أو على البطارية.",
                    ),
                    &mut pause_fx,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.pause_effects_in_game_battery = pause_fx;
                    dirty = true;
                }
            });
        }

        if settings_card_matches(
            query,
            "picker features peek space full preview command palette ctrl k undo z monitor throw 1 2 color mood dots surprise me r accent sync windows restore ميزات معاينة أوامر تراجع ألوان",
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
                let mut f_full_preview = self.cfg.feature_full_preview;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Full preview before applying", "معاينة كاملة قبل التطبيق"),
                    &ui_tr(
                        lang,
                        "Enter previews full screen first; press Enter again to apply or Esc to restore.",
                        "يفتح Enter معاينة بملء الشاشة أولاً؛ اضغط Enter مجدداً للتطبيق أو Esc للاستعادة.",
                    ),
                    &mut f_full_preview,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.feature_full_preview = f_full_preview;
                    dirty = true;
                }
                let mut f_cmd_pal = self.cfg.feature_command_palette;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Command palette (Ctrl+K)", "لوحة الأوامر (Ctrl+K)"),
                    &ui_tr(
                        lang,
                        "Press Ctrl+K or Ctrl+P inside Tayf to search and run any action instantly.",
                        "اضغط Ctrl+K أو Ctrl+P داخل طيف للبحث عن أي أمر وتنفيذه فوراً.",
                    ),
                    &mut f_cmd_pal,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.feature_command_palette = f_cmd_pal;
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
                let mut f_col_search = self.cfg.feature_color_search;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Search by accent color", "البحث حسب اللون المستخرج"),
                    &ui_tr(
                        lang,
                        "Type #RRGGBB, color:blue, or لون:أزرق in picker search to rank by closest accent.",
                        "اكتب #RRGGBB أو color:blue أو لون:أزرق في البحث لترتيب الخلفيات حسب أقرب لون.",
                    ),
                    &mut f_col_search,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.feature_color_search = f_col_search;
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
                let mut f_dnd = self.cfg.feature_drag_drop;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Drag & drop into picker", "السحب والإفلات داخل العجلة"),
                    &ui_tr(
                        lang,
                        "Drop any image to apply it or drop a folder to load it directly into Tayf.",
                        "أسقط أي صورة لتطبيقها أو مجلداً لتحميله مباشرة داخل طيف.",
                    ),
                    &mut f_dnd,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.feature_drag_drop = f_dnd;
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
                    let fmt_hour = |h: u8| -> String {
                        let h24 = h % 24;
                        let (h12, ap) = match h24 {
                            0 => (12, if lang.is_arabic() { "ص" } else { "AM" }),
                            1..=11 => (h24, if lang.is_arabic() { "ص" } else { "AM" }),
                            12 => (12, if lang.is_arabic() { "م" } else { "PM" }),
                            _ => (h24 - 12, if lang.is_arabic() { "م" } else { "PM" }),
                        };
                        format!("{h12:02}:00 {ap}")
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(ui_tr(lang, "Day starts:", "بداية النهار:"))
                                .size(13.0)
                                .color(pal.muted),
                        );
                        if Self::action_button(ui, pal, "-", 34.0).clicked() {
                            self.cfg.day_start_hour = (self.cfg.day_start_hour + 23) % 24;
                            dirty = true;
                        }
                        ui.label(
                            egui::RichText::new(shape_ar_for_egui(&fmt_hour(
                                self.cfg.day_start_hour,
                            )))
                            .family(egui::FontFamily::Name("semibold".into()))
                            .size(13.0)
                            .color(pal.text),
                        );
                        if Self::action_button(ui, pal, "+", 34.0).clicked() {
                            self.cfg.day_start_hour = (self.cfg.day_start_hour + 1) % 24;
                            dirty = true;
                        }
                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new(ui_tr(lang, "Night starts:", "بداية الليل:"))
                                .size(13.0)
                                .color(pal.muted),
                        );
                        if Self::action_button(ui, pal, "-", 34.0).clicked() {
                            self.cfg.night_start_hour = (self.cfg.night_start_hour + 23) % 24;
                            dirty = true;
                        }
                        ui.label(
                            egui::RichText::new(shape_ar_for_egui(&fmt_hour(
                                self.cfg.night_start_hour,
                            )))
                            .family(egui::FontFamily::Name("semibold".into()))
                            .size(13.0)
                            .color(pal.text),
                        );
                        if Self::action_button(ui, pal, "+", 34.0).clicked() {
                            self.cfg.night_start_hour = (self.cfg.night_start_hour + 1) % 24;
                            dirty = true;
                        }
                    });
                    ui.add_space(4.0);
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
            "hotkeys shortcuts global keybind conflict alt w random picker اختصارات مفاتيح تعارض",
        ) {
            Self::show_card(ui, pal, |ui| {
                Self::card_header(
                    ui,
                    pal,
                    lang,
                    &ui_tr(lang, "Global hotkeys", "الاختصارات العالمية"),
                    &ui_tr_wrap(
                        lang,
                        "Customize global shortcuts with automatic syntax, duplicate, Windows-reserved, and live app conflict detection.",
                        "خصص الاختصارات العالمية مع كشف تلقائي لأخطاء الصيغة والتكرار واختصارات النظام المحجوزة وتعارض التطبيقات.",
                        66,
                    ),
                );
                let mut custom_hk = self.cfg.feature_custom_hotkeys;
                if self.toggle_row(
                    ui,
                    pal,
                    &ui_tr(lang, "Custom hotkeys & conflict check", "تخصيص الاختصارات وفحص التعارض"),
                    &ui_tr(
                        lang,
                        "Defaults: Alt+W (Open picker) and Alt+Shift+W (Random wallpaper).",
                        "الافتراضي: Alt+W (فتح طيف) و Alt+Shift+W (خلفية عشوائية).",
                    ),
                    &mut custom_hk,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.feature_custom_hotkeys = custom_hk;
                    self.hotkey_probe_picker = None;
                    self.hotkey_probe_random = None;
                    dirty = true;
                }

                if self.cfg.feature_custom_hotkeys {
                    use crate::win_util::{
                        check_hotkey_validation, probe_os_hotkey_available, HotkeyStatus,
                    };

                    let mut hk_changed = false;
                    let mut picker_st =
                        check_hotkey_validation(&self.cfg.hotkey_picker, &self.cfg.hotkey_random);
                    if picker_st == HotkeyStatus::Ok && self.hotkey_probe_picker == Some(false) {
                        picker_st = HotkeyStatus::InUseByAnotherApp;
                    }
                    let mut random_st =
                        check_hotkey_validation(&self.cfg.hotkey_random, &self.cfg.hotkey_picker);
                    if random_st == HotkeyStatus::Ok && self.hotkey_probe_random == Some(false) {
                        random_st = HotkeyStatus::InUseByAnotherApp;
                    }

                    let status_text = |st: &HotkeyStatus| -> (String, egui::Color32) {
                        match st {
                            HotkeyStatus::Ok => (ui_tr(lang, "Available", "متاح"), pal.ok),
                            HotkeyStatus::InvalidSyntax => (
                                ui_tr(lang, "Invalid (need modifier + key)", "غير صالح (يلزم مفتاح تعديل + حرف)"),
                                pal.err,
                            ),
                            HotkeyStatus::DuplicateBinding => (
                                ui_tr(lang, "Conflict: matches other Tayf hotkey", "تعارض: مطابق لاختصار طيف الآخر"),
                                pal.err,
                            ),
                            HotkeyStatus::ReservedSystem(why) => (
                                ui_tr(
                                    lang,
                                    &format!("Reserved: {why}"),
                                    &format!("محجوز للنظام: {why}"),
                                ),
                                pal.err,
                            ),
                            HotkeyStatus::InUseByAnotherApp => (
                                ui_tr(lang, "Conflict: used by another app", "تعارض: مستخدم من تطبيق آخر"),
                                pal.err,
                            ),
                        }
                    };

                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [132.0, BTN_MIN_H],
                            egui::Label::new(ui_tr(lang, "Open picker", "فتح طيف")),
                        );
                        if Self::text_field(ui, &mut self.cfg.hotkey_picker, "Alt+W", 180.0).changed() {
                            dirty = true;
                            hk_changed = true;
                            if check_hotkey_validation(&self.cfg.hotkey_picker, &self.cfg.hotkey_random)
                                == HotkeyStatus::Ok
                                && !self
                                    .cfg
                                    .hotkey_picker
                                    .eq_ignore_ascii_case(&self.baseline_cfg.hotkey_picker)
                            {
                                self.hotkey_probe_picker =
                                    Some(probe_os_hotkey_available(&self.cfg.hotkey_picker));
                            } else {
                                self.hotkey_probe_picker = None;
                            }
                        }
                        let (lbl, col) = status_text(&picker_st);
                        ui.label(egui::RichText::new(lbl).size(12.2).color(col));
                    });

                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [132.0, BTN_MIN_H],
                            egui::Label::new(ui_tr(lang, "Random wallpaper", "خلفية عشوائية")),
                        );
                        if Self::text_field(ui, &mut self.cfg.hotkey_random, "Alt+Shift+W", 180.0)
                            .changed()
                        {
                            dirty = true;
                            hk_changed = true;
                            if check_hotkey_validation(&self.cfg.hotkey_random, &self.cfg.hotkey_picker)
                                == HotkeyStatus::Ok
                                && !self
                                    .cfg
                                    .hotkey_random
                                    .eq_ignore_ascii_case(&self.baseline_cfg.hotkey_random)
                            {
                                self.hotkey_probe_random =
                                    Some(probe_os_hotkey_available(&self.cfg.hotkey_random));
                            } else {
                                self.hotkey_probe_random = None;
                            }
                        }
                        let (lbl, col) = status_text(&random_st);
                        ui.label(egui::RichText::new(lbl).size(12.2).color(col));
                    });

                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        if Self::action_button(
                            ui,
                            pal,
                            &ui_tr(lang, "Check OS conflicts", "فحص تعارض النظام"),
                            154.0,
                        )
                        .clicked()
                        {
                            self.hotkey_probe_picker = if self
                                .cfg
                                .hotkey_picker
                                .eq_ignore_ascii_case(&self.baseline_cfg.hotkey_picker)
                            {
                                Some(true)
                            } else {
                                Some(probe_os_hotkey_available(&self.cfg.hotkey_picker))
                            };
                            self.hotkey_probe_random = if self
                                .cfg
                                .hotkey_random
                                .eq_ignore_ascii_case(&self.baseline_cfg.hotkey_random)
                            {
                                Some(true)
                            } else {
                                Some(probe_os_hotkey_available(&self.cfg.hotkey_random))
                            };
                        }
                        if Self::action_button(
                            ui,
                            pal,
                            &ui_tr(lang, "Reset defaults", "استعادة الافتراضي"),
                            140.0,
                        )
                        .clicked()
                        {
                            self.cfg.hotkey_picker = "Alt+W".into();
                            self.cfg.hotkey_random = "Alt+Shift+W".into();
                            self.hotkey_probe_picker = None;
                            self.hotkey_probe_random = None;
                            dirty = true;
                            hk_changed = true;
                        }
                    });

                    let picker_ok = check_hotkey_validation(&self.cfg.hotkey_picker, &self.cfg.hotkey_random)
                        == HotkeyStatus::Ok
                        && self.hotkey_probe_picker != Some(false);
                    let random_ok = check_hotkey_validation(&self.cfg.hotkey_random, &self.cfg.hotkey_picker)
                        == HotkeyStatus::Ok
                        && self.hotkey_probe_random != Some(false);
                    if hk_changed && picker_ok && random_ok {
                        self.cfg.save_diff(&mut self.baseline_cfg);
                        notify_daemon_reload_hotkeys();
                    }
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
                    &ui_tr(lang, "Settings export, cache & files", "تصدير الإعدادات والكاش والملفات"),
                    &ui_tr_wrap(
                        lang,
                        "Back up or share your Tayf settings cleanly — Wallhaven API keys are never exported or overwritten.",
                        "انسخ أو شارك إعدادات طيف بأمان — مفاتيح Wallhaven API لا تُصدّر ولا تُستبدل أبداً.",
                        66,
                    ),
                );
                ui.horizontal_wrapped(|ui| {
                    if Self::action_button(
                        ui,
                        pal,
                        &ui_tr(lang, "Export settings", "تصدير الإعدادات"),
                        144.0,
                    )
                    .clicked()
                    {
                        if let Some(p) = rfd::FileDialog::new()
                            .set_file_name("tayf-settings.json")
                            .add_filter("Tayf Settings JSON", &["json"])
                            .save_file()
                        {
                            if let Ok(text) = self.cfg.export_sanitized_json() {
                                if fs::write(&p, text).is_ok() {
                                    self.cache_status = ui_tr(
                                        lang,
                                        "Settings exported cleanly (no API keys included).",
                                        "تم تصدير الإعدادات بأمان (بدون أي مفاتيح API).",
                                    );
                                }
                            }
                        }
                    }
                    if Self::action_button(
                        ui,
                        pal,
                        &ui_tr(lang, "Import settings", "استيراد الإعدادات"),
                        144.0,
                    )
                    .clicked()
                    {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Tayf Settings / Preset JSON", &["json"])
                            .pick_file()
                        {
                            if let Ok(text) = fs::read_to_string(&p) {
                                match self.cfg.import_sanitized_json(&text) {
                                    Ok(_) => {
                                        dirty = true;
                                        notify_daemon_reload_hotkeys();
                                        self.cache_status = ui_tr(
                                            lang,
                                            "Settings imported cleanly (your API key was preserved).",
                                            "تم استيراد وتطبيق الإعدادات بنجاح (مع حفظ مفتاح API الخاص بك).",
                                        );
                                    }
                                    Err(_) => {
                                        self.cache_status = ui_tr(
                                            lang,
                                            "Could not parse settings file.",
                                            "تعذر قراءة ملف الإعدادات.",
                                        );
                                    }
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

/// Paints the clean solid opaque window background canvas (zero visual banding).
fn paint_window_backdrop(
    painter: &egui::Painter,
    rect: egui::Rect,
    _theme: SettingsTheme,
    pal: ThemePalette,
) {
    painter.rect_filled(rect, egui::Rounding::ZERO, pal.bg);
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
        Tab::Clock => {
            // Clean minimalist analog clock glyph
            let c = r.center();
            let rad = r.width() * 0.43;
            painter.circle_stroke(c, rad, stroke);
            painter.line_segment([c, egui::pos2(c.x, c.y - rad * 0.56)], stroke);
            painter.line_segment([c, egui::pos2(c.x + rad * 0.46, c.y + rad * 0.18)], stroke);
            painter.circle_filled(c, 1.3, col);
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

/// Seamless 2.6-second transition loop timing:
/// `0.00..0.52` smooth forward shader reveal (`0 -> 1`),
/// `0.52..0.72` calm hold on the new wallpaper (`1.0`),
/// `0.72..0.92` soft crossfade back to old wallpaper (`reset_fade: 0 -> 1`, zero snap/pop),
/// `0.92..1.00` calm beat before next cycle.
fn seamless_transition_loop_phase(elapsed_secs: f32) -> (f32, f32, usize) {
    const CYCLE_SECS: f32 = 2.6;
    let total = elapsed_secs.max(0.0);
    let cycle_idx = (total / CYCLE_SECS).floor() as usize;
    let u = (total % CYCLE_SECS) / CYCLE_SECS;
    if u < 0.52 {
        let p = (u / 0.52).clamp(0.0, 1.0);
        (p, 0.0, cycle_idx)
    } else if u < 0.72 {
        (1.0, 0.0, cycle_idx)
    } else if u < 0.92 {
        let rf = ease_out_cubic(((u - 0.72) / 0.20).clamp(0.0, 1.0));
        (1.0, rf, cycle_idx)
    } else {
        (0.0, 0.0, cycle_idx)
    }
}

/// Paints a miniature twilight "Old" wallpaper scene inside `r` so transition previews look like
/// real wallpaper-to-wallpaper shaders rather than flat geometric shapes.
fn paint_preview_old_scene(painter: &egui::Painter, r: egui::Rect, pal: ThemePalette, scale: f32) {
    let sky_top = if pal.is_light {
        egui::Color32::from_rgb(198, 208, 224)
    } else {
        egui::Color32::from_rgb(18, 22, 34)
    };
    let sky_bot = if pal.is_light {
        egui::Color32::from_rgb(220, 228, 240)
    } else {
        egui::Color32::from_rgb(29, 36, 54)
    };
    let ridge_far = if pal.is_light {
        egui::Color32::from_rgb(165, 178, 200)
    } else {
        egui::Color32::from_rgb(24, 30, 44)
    };
    let ridge_near = if pal.is_light {
        egui::Color32::from_rgb(138, 152, 178)
    } else {
        egui::Color32::from_rgb(14, 18, 27)
    };

    painter.rect_filled(r, egui::Rounding::ZERO, sky_top);
    let mid_r = egui::Rect::from_min_max(
        egui::pos2(r.left(), r.top() + r.height() * 0.45),
        r.max,
    );
    painter.rect_filled(mid_r, egui::Rounding::ZERO, sky_bot);

    let c = r.center();
    let sw = r.width() * scale;
    let sh = r.height() * scale;
    let pt = |fx: f32, fy: f32| egui::pos2(c.x + (fx - 0.5) * sw, c.y + (fy - 0.5) * sh);

    // Subtle moon/star dot in old dusk scene
    painter.circle_filled(
        pt(0.24, 0.28),
        (r.height() * 0.075 * scale).max(2.0),
        if pal.is_light {
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 190)
        } else {
            egui::Color32::from_rgba_unmultiplied(210, 224, 248, 120)
        },
    );

    // Distant twilight ridge
    painter.add(egui::Shape::convex_polygon(
        vec![
            pt(-0.08, 1.08),
            pt(-0.08, 0.68),
            pt(0.28, 0.50),
            pt(0.62, 0.64),
            pt(1.08, 0.48),
            pt(1.08, 1.08),
        ],
        ridge_far,
        egui::Stroke::NONE,
    ));
    // Foreground slate peak
    painter.add(egui::Shape::convex_polygon(
        vec![
            pt(-0.08, 1.08),
            pt(-0.08, 0.80),
            pt(0.42, 0.62),
            pt(0.76, 0.78),
            pt(1.08, 0.72),
            pt(1.08, 1.08),
        ],
        ridge_near,
        egui::Stroke::NONE,
    ));
}

/// Computes the rich spectral "New" wallpaper color palette for transition previews.
fn preview_new_colors(pal: ThemePalette, selected: bool) -> (egui::Color32, egui::Color32, egui::Color32) {
    let base_sky = if pal.is_light {
        mix_opaque(egui::Color32::from_rgb(212, 224, 246), pal.accent, if selected { 0.48 } else { 0.36 })
    } else {
        mix_opaque(egui::Color32::from_rgb(26, 36, 62), pal.accent, if selected { 0.56 } else { 0.42 })
    };
    let horizon = mix_opaque(base_sky, pal.accent_alt, 0.44);
    let ridge = if pal.is_light {
        mix_opaque(egui::Color32::from_rgb(92, 112, 152), pal.accent, 0.28)
    } else {
        mix_opaque(egui::Color32::from_rgb(18, 24, 42), pal.accent, 0.24)
    };
    (base_sky, horizon, ridge)
}

struct TransitionPreviewParams {
    progress: f32,
    reset_fade: f32,
    cycle_idx: usize,
    selected: bool,
    rtl: bool,
}

fn draw_transition_preview(
    painter: &egui::Painter,
    canvas: egui::Rect,
    pal: ThemePalette,
    kind: TransitionKind,
    params: TransitionPreviewParams,
) {
    let TransitionPreviewParams {
        progress,
        reset_fade,
        cycle_idx,
        selected,
        rtl,
    } = params;
    let effective_kind = if kind == TransitionKind::Random {
        const DEMO: [TransitionKind; 4] = [
            TransitionKind::Ripple,
            TransitionKind::Wave,
            TransitionKind::Diagonal,
            TransitionKind::Burn,
        ];
        DEMO[cycle_idx % DEMO.len()]
    } else {
        kind
    };

    let raw_p = progress.clamp(0.0, 1.0);
    let p_ease = if effective_kind == TransitionKind::Expand {
        expand_bezier(raw_p)
    } else {
        ease_out_cubic(raw_p)
    };
    let wave_env = (raw_p * std::f32::consts::PI).sin().max(0.0);
    let new_alpha = (1.0 - reset_fade).clamp(0.0, 1.0);

    let (new_sky_raw, new_hor_raw, new_ridge_raw) = preview_new_colors(pal, selected);
    let fade_col = |c: egui::Color32| {
        egui::Color32::from_rgba_unmultiplied(
            c.r(),
            c.g(),
            c.b(),
            (c.a() as f32 * new_alpha).round() as u8,
        )
    };
    let new_sky = fade_col(new_sky_raw);
    let new_hor = fade_col(new_hor_raw);
    let new_ridge = fade_col(new_ridge_raw);
    let hi_col = fade_col(if selected {
        pal.accent
    } else {
        pal.text.linear_multiply(0.85)
    });

    let clipped = painter.with_clip_rect(canvas);
    let c = canvas.center();
    let (w, h) = (canvas.width(), canvas.height());
    let max_rad = (w * w + h * h).sqrt() * 0.55;

    // 1. Always paint the "Old" wallpaper scene underneath (with Zoom recede if Zoom active)
    let old_scale = if effective_kind == TransitionKind::Zoom && reset_fade <= 0.01 {
        1.0 - 0.12 * p_ease
    } else {
        1.0
    };
    paint_preview_old_scene(&clipped, canvas, pal, old_scale);

    // Helper: paints subtle aurora horizon + alpine silhouette inside a clipped sub-rect for New scene
    let paint_new_accents = |sub_clip: &egui::Painter, rect: egui::Rect, sc: f32| {
        let rc = rect.center();
        let sw = rect.width() * sc;
        let sh = rect.height() * sc;
        let pt = |fx: f32, fy: f32| egui::pos2(rc.x + (fx - 0.5) * sw, rc.y + (fy - 0.5) * sh);
        sub_clip.circle_filled(pt(0.74, 0.30), (rect.height() * 0.24 * sc).max(3.0), new_hor.linear_multiply(0.55));
        sub_clip.add(egui::Shape::convex_polygon(
            vec![
                pt(-0.08, 1.08),
                pt(-0.08, 0.72),
                pt(0.32, 0.54),
                pt(0.68, 0.68),
                pt(1.08, 0.52),
                pt(1.08, 1.08),
            ],
            new_ridge,
            egui::Stroke::NONE,
        ));
    };

    if new_alpha > 0.01 && raw_p > 0.001 {
        match effective_kind {
            TransitionKind::Expand => {
                // Match Expand storyboard: subtle flanking cards drift outward & fade while hero card morphs
                let side_alpha = (1.0 - (p_ease * 1.65).min(1.0)) * new_alpha * 0.55;
                if side_alpha > 0.02 {
                    let drift = p_ease * w * 0.26;
                    let sw_s = w * 0.18;
                    let sh_s = h * 0.46;
                    let sc = egui::Color32::from_rgba_unmultiplied(
                        pal.text.r(),
                        pal.text.g(),
                        pal.text.b(),
                        (side_alpha * 110.0) as u8,
                    );
                    for dir in [-1.0_f32, 1.0] {
                        let sr = egui::Rect::from_center_size(
                            egui::pos2(c.x + dir * (w * 0.27 + drift), c.y),
                            egui::vec2(sw_s, sh_s),
                        );
                        clipped.rect_filled(sr, egui::Rounding::same(3.5), sc);
                    }
                }
                let cw = egui::lerp((w * 0.28)..=w, p_ease);
                let ch = egui::lerp((h * 0.62)..=h, p_ease);
                let r = egui::Rect::from_center_size(c, egui::vec2(cw, ch));
                let card_rad = (1.0 - p_ease) * 6.0;
                clipped.rect_filled(r, egui::Rounding::same(card_rad), new_sky);
                let sub = clipped.with_clip_rect(r);
                paint_new_accents(&sub, r, 1.0);
                clipped.rect_stroke(
                    r,
                    egui::Rounding::same(card_rad),
                    egui::Stroke::new(1.1_f32, hi_col.linear_multiply(1.0 - p_ease * 0.65)),
                );
            }
            TransitionKind::Ripple => {
                // Match mode==1: circular reveal + 3 concentric refractive caustic shockwave rings
                let rad = p_ease * (max_rad + 6.0);
                clipped.circle_filled(c, rad, new_sky);
                if rad > 4.0 {
                    clipped.circle_filled(
                        egui::pos2(c.x + w * 0.14, c.y - h * 0.10),
                        (rad * 0.42).min(h * 0.30),
                        new_hor.linear_multiply(0.45),
                    );
                }
                let caustic = fade_col(egui::Color32::from_rgb(218, 238, 255));
                for (dr, stroke_w, alpha_k) in [
                    (0.0_f32, 1.7_f32, 0.88_f32),
                    (6.5_f32, 1.2_f32, 0.55_f32),
                    (12.5_f32, 0.9_f32, 0.30_f32),
                ] {
                    let rr = rad - dr;
                    if rr > 1.5 {
                        clipped.circle_stroke(
                            c,
                            rr,
                            egui::Stroke::new(stroke_w, caustic.linear_multiply(alpha_k * wave_env.max(0.25))),
                        );
                    }
                }
            }
            TransitionKind::Circle => {
                // Match mode==0: razor-clean circular iris bloom with soft luminous rim
                let rad = p_ease * (max_rad + 4.0);
                clipped.circle_filled(c, rad, new_sky);
                if rad > 5.0 {
                    clipped.circle_filled(
                        egui::pos2(c.x + w * 0.16, c.y - h * 0.12),
                        (rad * 0.38).min(h * 0.28),
                        new_hor.linear_multiply(0.42),
                    );
                }
                clipped.circle_stroke(
                    c,
                    rad,
                    egui::Stroke::new(1.3_f32, hi_col.linear_multiply(0.45 + 0.55 * wave_env)),
                );
            }
            TransitionKind::Wave => {
                // Match mode==2: smooth double-sine S-curve liquid wave curtain with crest sheen
                let steps = 24usize;
                let amp = w * 0.115 * wave_env.max(0.18);
                let mut front_pts = Vec::with_capacity(steps + 1);
                for i in 0..=steps {
                    let fy = i as f32 / steps as f32;
                    let wv = ((fy * 7.5 + p_ease * 8.5).sin() * 0.68
                        + (fy * 15.0 - p_ease * 11.0).sin() * 0.32)
                        * amp;
                    let base_x = if rtl {
                        canvas.right() - p_ease * (w + amp * 2.2) + amp - wv
                    } else {
                        canvas.left() + p_ease * (w + amp * 2.2) - amp + wv
                    };
                    front_pts.push(egui::pos2(base_x, canvas.top() + fy * h));
                }
                // Fill horizontal strips cleanly (concave wave boundary safe — convex_polygon would clip!)
                let anchor_x = if rtl { canvas.right() } else { canvas.left() };
                for i in 0..steps {
                    let p0 = front_pts[i];
                    let p1 = front_pts[i + 1];
                    let quad = if rtl {
                        vec![
                            egui::pos2(p0.x.min(anchor_x), p0.y),
                            egui::pos2(anchor_x, p0.y),
                            egui::pos2(anchor_x, p1.y),
                            egui::pos2(p1.x.min(anchor_x), p1.y),
                        ]
                    } else {
                        vec![
                            egui::pos2(anchor_x, p0.y),
                            egui::pos2(p0.x.max(anchor_x), p0.y),
                            egui::pos2(p1.x.max(anchor_x), p1.y),
                            egui::pos2(anchor_x, p1.y),
                        ]
                    };
                    clipped.add(egui::Shape::convex_polygon(quad, new_sky, egui::Stroke::NONE));
                }
                let crest_col = fade_col(egui::Color32::from_rgb(212, 236, 255))
                    .linear_multiply(0.35 + 0.65 * wave_env);
                clipped.add(egui::Shape::line(front_pts, egui::Stroke::new(1.6_f32, crest_col)));
            }
            TransitionKind::Diagonal => {
                // Match mode==3: sharp 45° glass blade with white specular sheen
                let slant = h * 0.47;
                let span = w + slant + 4.0;
                let (poly, blade) = if rtl {
                    let x_top = canvas.right() - p_ease * span + slant * 0.4;
                    let x_bot = x_top + slant;
                    (
                        vec![
                            egui::pos2(x_top, canvas.top()),
                            egui::pos2(canvas.right() + 2.0, canvas.top()),
                            egui::pos2(canvas.right() + 2.0, canvas.bottom()),
                            egui::pos2(x_bot, canvas.bottom()),
                        ],
                        [egui::pos2(x_top, canvas.top()), egui::pos2(x_bot, canvas.bottom())],
                    )
                } else {
                    let x_top = canvas.left() + p_ease * span;
                    let x_bot = x_top - slant;
                    (
                        vec![
                            egui::pos2(canvas.left() - 2.0, canvas.top()),
                            egui::pos2(x_top, canvas.top()),
                            egui::pos2(x_bot, canvas.bottom()),
                            egui::pos2(canvas.left() - 2.0, canvas.bottom()),
                        ],
                        [egui::pos2(x_top, canvas.top()), egui::pos2(x_bot, canvas.bottom())],
                    )
                };
                clipped.add(egui::Shape::convex_polygon(poly, new_sky, egui::Stroke::NONE));
                let blade_col = fade_col(egui::Color32::from_rgb(236, 245, 255))
                    .linear_multiply(0.45 + 0.55 * wave_env);
                clipped.line_segment(blade, egui::Stroke::new(2.0_f32, blade_col));
            }
            TransitionKind::Zoom => {
                // Match mode==4: dramatic depth zoom-in of New over receding Old
                let box_sc = egui::lerp(0.34..=1.02, p_ease);
                let img_sc = egui::lerp(1.24..=1.0, p_ease);
                let r = egui::Rect::from_center_size(c, egui::vec2(w * box_sc, h * box_sc));
                let rad = (1.0 - p_ease) * 6.0;
                clipped.rect_filled(r, egui::Rounding::same(rad), new_sky);
                let sub = clipped.with_clip_rect(r);
                paint_new_accents(&sub, r, img_sc);
                clipped.rect_stroke(
                    r,
                    egui::Rounding::same(rad),
                    egui::Stroke::new(1.1_f32, hi_col.linear_multiply(0.85 * (1.0 - p_ease * 0.5))),
                );
            }
            TransitionKind::Burn => {
                // Match mode==5: jagged organic volcanic contour + charred margin + glowing embers
                let base_r = p_ease * (max_rad + 6.0);
                let segs = 36usize;
                let mut outer = Vec::with_capacity(segs + 1);
                let mut inner = Vec::with_capacity(segs + 1);
                for i in 0..=segs {
                    let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
                    // Multi-harmonic organic noise matching fbm contour feel
                    let jag = 1.0
                        + 0.14 * (a * 3.0 + p_ease * 2.4).sin()
                        + 0.09 * (a * 7.0 - p_ease * 3.1).cos()
                        + 0.05 * (a * 13.0 + 1.2).sin();
                    let rr = (base_r * jag).max(0.5);
                    let ri = (rr - 2.2).max(0.2);
                    outer.push(egui::pos2(c.x + a.cos() * rr, c.y + a.sin() * rr));
                    inner.push(egui::pos2(c.x + a.cos() * ri, c.y + a.sin() * ri));
                }
                // Fill organic burn region via triangle fan from center (concave-safe!)
                for i in 0..segs {
                    clipped.add(egui::Shape::convex_polygon(
                        vec![c, outer[i], outer[i + 1]],
                        new_sky,
                        egui::Stroke::NONE,
                    ));
                }
                let char_c = fade_col(egui::Color32::from_rgba_unmultiplied(18, 8, 4, 210));
                let ember_c = fade_col(egui::Color32::from_rgb(255, 88, 16))
                    .linear_multiply(0.50 + 0.50 * wave_env);
                let hot_c = fade_col(egui::Color32::from_rgb(255, 240, 148))
                    .linear_multiply(0.45 + 0.55 * wave_env);
                clipped.add(egui::Shape::line(outer.clone(), egui::Stroke::new(3.6_f32, char_c)));
                clipped.add(egui::Shape::line(outer, egui::Stroke::new(2.2_f32, ember_c)));
                clipped.add(egui::Shape::line(inner, egui::Stroke::new(1.0_f32, hot_c)));
            }
            TransitionKind::Random => unreachable!(),
        }
    }

    // Rounded corner frame mask + clean subtle border matching the rounded card chrome
    painter.rect_stroke(
        canvas,
        egui::Rounding::same(8.0),
        egui::Stroke::new(
            1.0_f32,
            if selected {
                pal.accent.linear_multiply(0.55)
            } else {
                pal.border_subtle
            },
        ),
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

fn parse_hex_color(raw: &str) -> Option<egui::Color32> {
    let hex = raw.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(egui::Color32::from_rgb(r, g, b))
}

fn with_alpha(c: egui::Color32, alpha: f32) -> egui::Color32 {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    egui::Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

#[allow(clippy::too_many_arguments)]
fn draw_text_shadowed(
    painter: &egui::Painter,
    pos: egui::Pos2,
    align: egui::Align2,
    text: &str,
    font: egui::FontId,
    col: egui::Color32,
    shadow_col: egui::Color32,
    shadow_dy: f32,
) {
    if shadow_col.a() > 2 {
        painter.text(
            egui::pos2(pos.x, pos.y + shadow_dy),
            align,
            text,
            font.clone(),
            shadow_col,
        );
    }
    painter.text(pos, align, text, font, col);
}

struct LiveClockParts {
    weekday: String,
    date: String,
    time: String,
    is_arabic: bool,
}

fn format_live_clock_parts(app_lang: AppLanguage, clk: &DesktopClockConfig) -> LiveClockParts {
    let st = unsafe { GetLocalTime() };
    let lang = clk.clock_lang.resolve(app_lang);
    let is_arabic = lang.is_arabic();

    let weekday_raw = if is_arabic {
        match st.wDayOfWeek {
            0 => "الأحد",
            1 => "الإثنين",
            2 => "الثلاثاء",
            3 => "الأربعاء",
            4 => "الخميس",
            5 => "الجمعة",
            _ => "السبت",
        }
    } else {
        match st.wDayOfWeek {
            0 => "SUNDAY",
            1 => "MONDAY",
            2 => "TUESDAY",
            3 => "WEDNESDAY",
            4 => "THURSDAY",
            5 => "FRIDAY",
            _ => "SATURDAY",
        }
    };

    let weekday = if is_arabic {
        shape_ar_for_egui(weekday_raw)
    } else {
        let gap = if clk.letter_spacing >= 1.35 {
            "  "
        } else if clk.letter_spacing >= 0.35 {
            " "
        } else {
            ""
        };
        if gap.is_empty() {
            weekday_raw.to_string()
        } else {
            let mut spaced = String::with_capacity(weekday_raw.len() * (1 + gap.len()));
            for (idx, ch) in weekday_raw.chars().enumerate() {
                if idx > 0 {
                    spaced.push_str(gap);
                }
                spaced.push(ch);
            }
            spaced
        }
    };

    let month = if is_arabic {
        match st.wMonth {
            1 => "يناير",
            2 => "فبراير",
            3 => "مارس",
            4 => "أبريل",
            5 => "مايو",
            6 => "يونيو",
            7 => "يوليو",
            8 => "أغسطس",
            9 => "سبتمبر",
            10 => "أكتوبر",
            11 => "نوفمبر",
            _ => "ديسمبر",
        }
    } else {
        match st.wMonth {
            1 => "JAN",
            2 => "FEB",
            3 => "MAR",
            4 => "APR",
            5 => "MAY",
            6 => "JUN",
            7 => "JUL",
            8 => "AUG",
            9 => "SEP",
            10 => "OCT",
            11 => "NOV",
            _ => "DEC",
        }
    };
    let date = shape_ar_for_egui(&format!("{:02} {} {}", st.wDay, month, st.wYear));

    let sec_part = if clk.show_seconds {
        format!(":{:02}", st.wSecond)
    } else {
        String::new()
    };
    let time = if clk.time_24h {
        format!("{:02}:{:02}{sec_part}", st.wHour, st.wMinute)
    } else {
        let (h12, ampm) = match st.wHour {
            0 => (12, if is_arabic { "ص" } else { "AM" }),
            1..=11 => (st.wHour, if is_arabic { "ص" } else { "AM" }),
            12 => (12, if is_arabic { "م" } else { "PM" }),
            _ => (st.wHour - 12, if is_arabic { "م" } else { "PM" }),
        };
        shape_ar_for_egui(&format!("{h12:02}:{:02}{sec_part} {ampm}", st.wMinute))
    };

    LiveClockParts {
        weekday,
        date,
        time,
        is_arabic,
    }
}

fn draw_live_clock_canvas(
    painter: &egui::Painter,
    rect: egui::Rect,
    pal: ThemePalette,
    app_lang: AppLanguage,
    clk: &DesktopClockConfig,
) {
    // Simulated atmospheric desktop wallpaper + taskbar strip
    let clip = painter.with_clip_rect(rect);
    let mut bg_mesh = egui::Mesh::default();
    bg_mesh.colored_vertex(rect.left_top(), egui::Color32::from_rgb(12, 18, 36));
    bg_mesh.colored_vertex(rect.right_top(), egui::Color32::from_rgb(20, 28, 54));
    bg_mesh.colored_vertex(rect.right_bottom(), egui::Color32::from_rgb(11, 20, 38));
    bg_mesh.colored_vertex(rect.left_bottom(), egui::Color32::from_rgb(9, 13, 24));
    bg_mesh.add_triangle(0, 1, 2);
    bg_mesh.add_triangle(0, 2, 3);
    clip.add(egui::Shape::mesh(bg_mesh));

    // Soft wallpaper horizon aurora glow
    clip.circle_filled(
        egui::pos2(rect.left() + rect.width() * 0.24, rect.top() + rect.height() * 0.25),
        84.0,
        egui::Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 30),
    );
    clip.circle_filled(
        egui::pos2(rect.right() - rect.width() * 0.22, rect.bottom() - 26.0),
        78.0,
        egui::Color32::from_rgba_unmultiplied(
            pal.accent_alt.r(),
            pal.accent_alt.g(),
            pal.accent_alt.b(),
            26,
        ),
    );
    // Subtle minimalist dual-peak horizon silhouette (two clean convex triangles)
    let hill_left = vec![
        egui::pos2(rect.left(), rect.bottom() - 12.0),
        egui::pos2(rect.left() + rect.width() * 0.24, rect.bottom() - 36.0),
        egui::pos2(rect.left() + rect.width() * 0.56, rect.bottom() - 12.0),
    ];
    let hill_right = vec![
        egui::pos2(rect.left() + rect.width() * 0.42, rect.bottom() - 12.0),
        egui::pos2(rect.left() + rect.width() * 0.76, rect.bottom() - 42.0),
        egui::pos2(rect.right(), rect.bottom() - 12.0),
    ];
    clip.add(egui::Shape::convex_polygon(
        hill_left,
        egui::Color32::from_rgba_unmultiplied(8, 12, 22, 130),
        egui::Stroke::NONE,
    ));
    clip.add(egui::Shape::convex_polygon(
        hill_right,
        egui::Color32::from_rgba_unmultiplied(6, 10, 19, 155),
        egui::Stroke::NONE,
    ));

    // Sleek Windows 11 translucent taskbar strip at bottom
    let tb = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 1.0, rect.bottom() - 13.0),
        egui::pos2(rect.right() - 1.0, rect.bottom() - 1.0),
    );
    clip.rect_filled(
        tb,
        egui::Rounding::ZERO,
        egui::Color32::from_rgba_unmultiplied(8, 10, 18, 220),
    );
    clip.line_segment(
        [egui::pos2(tb.left(), tb.top()), egui::pos2(tb.right(), tb.top())],
        egui::Stroke::new(1.0_f32, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 26)),
    );
    for k in -2i32..=2 {
        let icon_r = egui::Rect::from_center_size(
            egui::pos2(tb.center().x + k as f32 * 10.0, tb.center().y),
            egui::vec2(5.5, 5.5),
        );
        let col = if k == 0 {
            pal.accent
        } else {
            egui::Color32::from_rgba_unmultiplied(210, 222, 245, 115)
        };
        clip.rect_filled(icon_r, egui::Rounding::same(1.5), col);
    }

    // Live clock rendering stage
    let stage = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 26.0, rect.top() + 24.0),
        egui::pos2(rect.right() - 26.0, rect.bottom() - 18.0),
    );
    let parts = format_live_clock_parts(app_lang, clk);
    let op = clk.opacity.clamp(0.30, 1.0);
    let sh = clk.shadow_strength.clamp(0.0, 1.0);
    let (base_rgb, accent_rgb) = match clk.color_mode {
        ClockColorMode::AdaptiveAccent => (egui::Color32::from_rgb(244, 248, 255), pal.accent),
        ClockColorMode::PureWhite => (egui::Color32::WHITE, pal.accent),
        ClockColorMode::WarmIvory => (
            egui::Color32::from_rgb(252, 244, 226),
            egui::Color32::from_rgb(246, 198, 134),
        ),
        ClockColorMode::Custom => (
            parse_hex_color(&clk.custom_color_hex).unwrap_or(egui::Color32::WHITE),
            pal.accent,
        ),
    };
    let main_col = with_alpha(base_rgb, op);
    let sub_col = with_alpha(base_rgb, op * 0.80);
    let accent_col = with_alpha(accent_rgb, op);
    let shadow_col = egui::Color32::from_rgba_unmultiplied(
        0,
        0,
        0,
        (sh * 195.0 * op).round().clamp(0.0, 210.0) as u8,
    );
    let shadow_dy = 1.2 + sh * 1.8;

    let ps = 0.74 + ((clk.scale.clamp(0.60, 1.80) - 0.60) / 1.20) * 0.44;
    let (anchor_x, align2) = match clk.alignment {
        ClockAlign::Left => (stage.left() + 6.0, egui::Align2::LEFT_CENTER),
        ClockAlign::Center => (stage.center().x, egui::Align2::CENTER_CENTER),
        ClockAlign::Right => (stage.right() - 6.0, egui::Align2::RIGHT_CENTER),
    };
    let cy = stage.center().y;

    let draw_weekday_mond = |y: f32, font_sz: f32| {
        let font = egui::FontId::new(font_sz, egui::FontFamily::Name("semibold".into()));
        if clk.accent_first_letter && !parts.is_arabic {
            let mut chars = parts.weekday.chars();
            if let Some(first_ch) = chars.next() {
                let g1 = clip.layout_no_wrap(first_ch.to_string(), font.clone(), accent_col);
                let g2 = clip.layout_no_wrap(chars.as_str().to_string(), font, main_col);
                let g1_w = g1.size().x;
                let total_w = g1_w + g2.size().x;
                let max_h = g1.size().y.max(g2.size().y);
                let x0 = match clk.alignment {
                    ClockAlign::Left => anchor_x,
                    ClockAlign::Center => anchor_x - total_w * 0.5,
                    ClockAlign::Right => anchor_x - total_w,
                };
                let y0 = y - max_h * 0.5;
                if shadow_col.a() > 2 {
                    clip.galley_with_override_text_color(
                        egui::pos2(x0, y0 + shadow_dy),
                        g1.clone(),
                        shadow_col,
                    );
                    clip.galley_with_override_text_color(
                        egui::pos2(x0 + g1_w, y0 + shadow_dy),
                        g2.clone(),
                        shadow_col,
                    );
                }
                clip.galley(egui::pos2(x0, y0), g1, accent_col);
                clip.galley(egui::pos2(x0 + g1_w, y0), g2, main_col);
                return;
            }
        }
        draw_text_shadowed(
            &clip,
            egui::pos2(anchor_x, y),
            align2,
            &parts.weekday,
            font,
            main_col,
            shadow_col,
            shadow_dy,
        );
        if clk.accent_first_letter && parts.is_arabic {
            let g = clip.layout_no_wrap(
                parts.weekday.clone(),
                egui::FontId::new(font_sz, egui::FontFamily::Name("semibold".into())),
                main_col,
            );
            let dot_x = match clk.alignment {
                ClockAlign::Left => anchor_x + g.size().x + 8.0,
                ClockAlign::Center => anchor_x + g.size().x * 0.5 + 8.0,
                ClockAlign::Right => anchor_x + 6.0,
            };
            clip.circle_filled(egui::pos2(dot_x, y), 3.0, accent_col);
        }
    };

    match clk.preset {
        ClockPreset::MondClassic => {
            let mut y = cy
                - match (clk.show_weekday, clk.show_date, clk.show_time) {
                    (true, true, true) => 24.0 * ps,
                    (true, true, false) | (true, false, true) | (false, true, true) => 12.0 * ps,
                    _ => 0.0,
                };
            if clk.show_weekday {
                draw_weekday_mond(y, 21.0 * ps);
                y += 23.0 * ps;
            }
            if clk.show_date {
                draw_text_shadowed(
                    &clip,
                    egui::pos2(anchor_x, y),
                    align2,
                    &parts.date,
                    egui::FontId::proportional(10.8 * ps),
                    sub_col,
                    shadow_col,
                    shadow_dy,
                );
                y += 18.0 * ps;
            }
            if clk.show_time {
                let decorated = format!("·  {}  ·", parts.time);
                draw_text_shadowed(
                    &clip,
                    egui::pos2(anchor_x, y),
                    align2,
                    &decorated,
                    egui::FontId::proportional(12.2 * ps),
                    main_col,
                    shadow_col,
                    shadow_dy,
                );
            }
        }
        ClockPreset::Editorial => {
            if clk.show_weekday {
                draw_text_shadowed(
                    &clip,
                    egui::pos2(anchor_x, cy - 26.0 * ps),
                    align2,
                    &parts.weekday,
                    egui::FontId::proportional(10.2 * ps),
                    if clk.accent_first_letter {
                        accent_col
                    } else {
                        sub_col
                    },
                    shadow_col,
                    shadow_dy,
                );
            }
            if clk.show_time {
                draw_text_shadowed(
                    &clip,
                    egui::pos2(anchor_x, cy - 2.0 * ps),
                    align2,
                    &parts.time,
                    egui::FontId::proportional(26.0 * ps),
                    main_col,
                    shadow_col,
                    shadow_dy,
                );
            }
            // Editorial accent divider hairline
            let rule_w = 42.0 * ps;
            let rule_x0 = match clk.alignment {
                ClockAlign::Left => anchor_x,
                ClockAlign::Center => anchor_x - rule_w * 0.5,
                ClockAlign::Right => anchor_x - rule_w,
            };
            clip.line_segment(
                [
                    egui::pos2(rule_x0, cy + 16.0 * ps),
                    egui::pos2(rule_x0 + rule_w, cy + 16.0 * ps),
                ],
                egui::Stroke::new(1.5_f32, accent_col),
            );
            if clk.show_date {
                draw_text_shadowed(
                    &clip,
                    egui::pos2(anchor_x, cy + 27.0 * ps),
                    align2,
                    &parts.date,
                    egui::FontId::proportional(10.4 * ps),
                    sub_col,
                    shadow_col,
                    shadow_dy,
                );
            }
        }
        ClockPreset::GlassPill => {
            let pill_w = (232.0 * ps).min(stage.width() - 8.0);
            let pill_h = (64.0 * ps).min(stage.height() - 8.0);
            let pill_x0 = match clk.alignment {
                ClockAlign::Left => stage.left() + 4.0,
                ClockAlign::Center => stage.center().x - pill_w * 0.5,
                ClockAlign::Right => stage.right() - pill_w - 4.0,
            };
            let pill_r = egui::Rect::from_min_size(
                egui::pos2(pill_x0, cy - pill_h * 0.5),
                egui::vec2(pill_w, pill_h),
            );
            clip.rect(
                pill_r,
                egui::Rounding::same(pill_h * 0.48),
                egui::Color32::from_rgba_unmultiplied(18, 28, 52, (118.0 * op) as u8),
                egui::Stroke::new(
                    1.1_f32,
                    egui::Color32::from_rgba_unmultiplied(220, 236, 255, (92.0 * op) as u8),
                ),
            );
            clip.line_segment(
                [
                    egui::pos2(pill_r.left() + 22.0, pill_r.top() + 1.0),
                    egui::pos2(pill_r.right() - 22.0, pill_r.top() + 1.0),
                ],
                egui::Stroke::new(
                    1.0_f32,
                    egui::Color32::from_rgba_unmultiplied(255, 255, 255, (110.0 * op) as u8),
                ),
            );
            let tx = pill_r.center().x;
            if clk.show_time {
                draw_text_shadowed(
                    &clip,
                    egui::pos2(tx, pill_r.center().y - if clk.show_weekday || clk.show_date { 9.0 * ps } else { 0.0 }),
                    egui::Align2::CENTER_CENTER,
                    &parts.time,
                    egui::FontId::new(20.0 * ps, egui::FontFamily::Name("semibold".into())),
                    main_col,
                    shadow_col,
                    shadow_dy,
                );
            }
            let meta = match (clk.show_weekday, clk.show_date) {
                (true, true) => format!("{}  ·  {}", parts.weekday, parts.date),
                (true, false) => parts.weekday.clone(),
                (false, true) => parts.date.clone(),
                (false, false) => String::new(),
            };
            if !meta.is_empty() {
                draw_text_shadowed(
                    &clip,
                    egui::pos2(tx, pill_r.center().y + if clk.show_time { 12.5 * ps } else { 0.0 }),
                    egui::Align2::CENTER_CENTER,
                    &meta,
                    egui::FontId::proportional(10.0 * ps),
                    if clk.accent_first_letter {
                        with_alpha(mix_opaque(base_rgb, accent_rgb, 0.32), op)
                    } else {
                        sub_col
                    },
                    shadow_col,
                    shadow_dy,
                );
            }
        }
        ClockPreset::StackedBold => {
            if clk.show_time {
                draw_text_shadowed(
                    &clip,
                    egui::pos2(anchor_x, cy - 10.0 * ps),
                    align2,
                    &parts.time,
                    egui::FontId::new(29.0 * ps, egui::FontFamily::Name("semibold".into())),
                    main_col,
                    shadow_col,
                    shadow_dy,
                );
            }
            let sub = match (clk.show_weekday, clk.show_date) {
                (true, true) => format!("{}  ·  {}", parts.weekday, parts.date),
                (true, false) => parts.weekday.clone(),
                (false, true) => parts.date.clone(),
                (false, false) => String::new(),
            };
            if !sub.is_empty() {
                draw_text_shadowed(
                    &clip,
                    egui::pos2(anchor_x, cy + 19.0 * ps),
                    align2,
                    &sub,
                    egui::FontId::new(11.0 * ps, egui::FontFamily::Name("semibold".into())),
                    if clk.accent_first_letter {
                        accent_col
                    } else {
                        sub_col
                    },
                    shadow_col,
                    shadow_dy,
                );
            }
        }
        ClockPreset::MinimalLine => {
            let mut segs: Vec<String> = Vec::new();
            if clk.show_weekday {
                segs.push(parts.weekday.clone());
            }
            if clk.show_date {
                segs.push(parts.date.clone());
            }
            if clk.show_time {
                segs.push(parts.time.clone());
            }
            let line = segs.join("   ·   ");
            draw_text_shadowed(
                &clip,
                egui::pos2(anchor_x, cy),
                align2,
                &line,
                egui::FontId::proportional(14.0 * ps),
                main_col,
                shadow_col,
                shadow_dy,
            );
            if clk.accent_first_letter {
                let bar_w = 54.0 * ps;
                let bx0 = match clk.alignment {
                    ClockAlign::Left => anchor_x,
                    ClockAlign::Center => anchor_x - bar_w * 0.5,
                    ClockAlign::Right => anchor_x - bar_w,
                };
                clip.line_segment(
                    [egui::pos2(bx0, cy + 13.0 * ps), egui::pos2(bx0 + bar_w, cy + 13.0 * ps)],
                    egui::Stroke::new(1.6_f32, accent_col),
                );
            }
        }
    }

    // Status indicator pill in top-left corner of preview canvas
    let status_lbl = if clk.enabled {
        ui_tr(
            app_lang,
            &format!("Active · {}", clk.preset.name()),
            &format!("مفعل · {}", clock_preset_label(app_lang, clk.preset)),
        )
    } else {
        ui_tr(
            app_lang,
            &format!("Off · {}", clk.preset.name()),
            &format!("متوقف · {}", clock_preset_label(app_lang, clk.preset)),
        )
    };
    let dot_col = if clk.enabled { pal.ok } else { pal.muted };
    painter.circle_filled(egui::pos2(rect.left() + 14.0, rect.top() + 14.0), 3.5, dot_col);
    painter.text(
        egui::pos2(rect.left() + 24.0, rect.top() + 14.0),
        egui::Align2::LEFT_CENTER,
        status_lbl,
        egui::FontId::proportional(11.0),
        egui::Color32::from_rgb(194, 206, 228),
    );

    painter.rect_stroke(
        rect,
        egui::Rounding::same(12.0),
        egui::Stroke::new(1.0_f32, pal.border),
    );
}

fn draw_clock_preset_mini(
    painter: &egui::Painter,
    canvas: egui::Rect,
    pal: ThemePalette,
    preset: ClockPreset,
    selected: bool,
) {
    let bg = if pal.is_light {
        egui::Color32::from_rgb(28, 34, 48)
    } else {
        egui::Color32::from_rgb(12, 16, 28)
    };
    painter.rect_filled(canvas, egui::Rounding::same(7.0), bg);
    let clip = painter.with_clip_rect(canvas);
    let c = canvas.center();
    let fg = egui::Color32::from_rgb(236, 242, 255);
    let sub = egui::Color32::from_rgb(154, 168, 196);
    let hi = if selected {
        pal.accent
    } else {
        pal.accent.linear_multiply(0.85)
    };

    match preset {
        ClockPreset::MondClassic => {
            // Spaced headline with accent first char + short date + dot time
            let y1 = c.y - 11.0;
            clip.line_segment(
                [egui::pos2(c.x - 24.0, y1), egui::pos2(c.x - 18.0, y1)],
                egui::Stroke::new(2.8_f32, hi),
            );
            clip.line_segment(
                [egui::pos2(c.x - 14.0, y1), egui::pos2(c.x + 24.0, y1)],
                egui::Stroke::new(2.2_f32, fg),
            );
            clip.line_segment(
                [egui::pos2(c.x - 15.0, c.y + 1.0), egui::pos2(c.x + 15.0, c.y + 1.0)],
                egui::Stroke::new(1.4_f32, sub),
            );
            clip.text(
                egui::pos2(c.x, c.y + 12.0),
                egui::Align2::CENTER_CENTER,
                "· 10:42 ·",
                egui::FontId::proportional(8.8),
                fg.linear_multiply(0.88),
            );
        }
        ClockPreset::Editorial => {
            clip.line_segment(
                [egui::pos2(c.x - 16.0, c.y - 14.0), egui::pos2(c.x + 16.0, c.y - 14.0)],
                egui::Stroke::new(1.2_f32, hi),
            );
            clip.text(
                egui::pos2(c.x, c.y - 1.0),
                egui::Align2::CENTER_CENTER,
                "10:42",
                egui::FontId::proportional(14.5),
                fg,
            );
            clip.line_segment(
                [egui::pos2(c.x - 12.0, c.y + 10.0), egui::pos2(c.x + 12.0, c.y + 10.0)],
                egui::Stroke::new(1.2_f32, hi),
            );
            clip.line_segment(
                [egui::pos2(c.x - 18.0, c.y + 16.0), egui::pos2(c.x + 18.0, c.y + 16.0)],
                egui::Stroke::new(1.1_f32, sub),
            );
        }
        ClockPreset::GlassPill => {
            let pill = egui::Rect::from_center_size(c, egui::vec2(canvas.width() * 0.78, 28.0));
            clip.rect(
                pill,
                egui::Rounding::same(14.0),
                egui::Color32::from_rgba_unmultiplied(40, 56, 92, 130),
                egui::Stroke::new(1.0_f32, hi.linear_multiply(0.85)),
            );
            clip.text(
                egui::pos2(c.x, c.y - 4.0),
                egui::Align2::CENTER_CENTER,
                "10:42",
                egui::FontId::new(11.0, egui::FontFamily::Name("semibold".into())),
                fg,
            );
            clip.line_segment(
                [egui::pos2(c.x - 16.0, c.y + 6.5), egui::pos2(c.x + 16.0, c.y + 6.5)],
                egui::Stroke::new(1.2_f32, sub),
            );
        }
        ClockPreset::StackedBold => {
            clip.text(
                egui::pos2(c.x, c.y - 5.0),
                egui::Align2::CENTER_CENTER,
                "10:42",
                egui::FontId::new(16.0, egui::FontFamily::Name("semibold".into())),
                fg,
            );
            clip.line_segment(
                [egui::pos2(c.x - 20.0, c.y + 11.0), egui::pos2(c.x + 20.0, c.y + 11.0)],
                egui::Stroke::new(2.0_f32, hi),
            );
        }
        ClockPreset::MinimalLine => {
            clip.text(
                egui::pos2(c.x, c.y - 1.0),
                egui::Align2::CENTER_CENTER,
                "SAT · 10:42",
                egui::FontId::proportional(9.5),
                fg,
            );
            clip.line_segment(
                [egui::pos2(c.x - 18.0, c.y + 9.0), egui::pos2(c.x + 18.0, c.y + 9.0)],
                egui::Stroke::new(1.4_f32, hi),
            );
        }
    }

    painter.rect_stroke(
        canvas,
        egui::Rounding::same(7.0),
        egui::Stroke::new(1.0_f32, pal.border_subtle),
    );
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
        assert_eq!(Tab::ALL.len(), 5);
        assert_eq!(Tab::Appearance.next(), Tab::Clock);
        assert_eq!(Tab::Clock.next(), Tab::Library);
        assert_eq!(Tab::Library.next(), Tab::Transitions);
        assert_eq!(Tab::Transitions.next(), Tab::General);
        assert_eq!(Tab::General.next(), Tab::Appearance);
        assert_eq!(Tab::Appearance.prev(), Tab::General);
        assert_eq!(Tab::Clock.prev(), Tab::Appearance);
    }

    #[test]
    fn all_three_themes_build_distinct_opaque_palettes() {
        let dark = ThemePalette::from_config(SettingsTheme::Dark, AccentPreset::SpectralIndigo);
        let oled = ThemePalette::from_config(SettingsTheme::OledDark, AccentPreset::SpectralIndigo);
        let light = ThemePalette::from_config(SettingsTheme::Light, AccentPreset::SpectralIndigo);

        assert_eq!(oled.bg, egui::Color32::from_rgb(0, 0, 0));
        assert!(light.is_light && !dark.is_light);
        assert_eq!(dark.bg.a(), 255);
        assert_eq!(oled.bg.a(), 255);
        assert_eq!(light.bg.a(), 255);
        assert_eq!(dark.surface.a(), 255);
        assert_ne!(dark.bg, oled.bg);
        assert_ne!(dark.bg, light.bg);
    }

    #[test]
    fn parse_hex_color_validates_six_digit_rgb() {
        assert_eq!(parse_hex_color("#7AA2F7"), Some(egui::Color32::from_rgb(0x7A, 0xA2, 0xF7)));
        assert_eq!(parse_hex_color("ffffff"), Some(egui::Color32::WHITE));
        assert_eq!(parse_hex_color("#FFF"), None);
        assert_eq!(parse_hex_color("#ZZZZZZ"), None);
    }

    #[test]
    fn seamless_transition_loop_ramps_holds_fades_and_cycles() {
        let (p0, rf0, c0) = seamless_transition_loop_phase(0.0);
        assert_eq!((p0, rf0, c0), (0.0, 0.0, 0));
        let (pm, rfm, _) = seamless_transition_loop_phase(0.65);
        assert!(pm > 0.4 && pm < 0.6 && rfm == 0.0);
        let (ph, rfh, _) = seamless_transition_loop_phase(1.60);
        assert_eq!((ph, rfh), (1.0, 0.0));
        let (pf, rff, _) = seamless_transition_loop_phase(2.15);
        assert_eq!(pf, 1.0);
        assert!(rff > 0.2 && rff < 0.99);
        let (p_next, rf_next, c1) = seamless_transition_loop_phase(2.61);
        assert_eq!(c1, 1);
        assert!(p_next < 0.05 && rf_next == 0.0);
    }
}
