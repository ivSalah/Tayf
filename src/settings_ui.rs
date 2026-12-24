use crate::brand_icon::generate_brand_icon_rgba;
use crate::config::{
    AppConfig, AppLanguage, BackdropMode, CardEdges, OriginKind, PickerStyle, TransitionKind,
    WallFlowPreset,
};
use crate::daemon::{notify_daemon_reload_hotkeys, spawn_self};
use crate::i18n::{
    backdrop_label, card_edges_label, origin_label, shape_ar_for_egui, style_label,
    transition_label, ui_tr, ui_tr_wrap, wh_sort_label,
};
use crate::motion::ease_out_cubic;
use crate::updater::{check_github_update, UpdateCheckResult, APP_VERSION};
use crate::wallhaven::search_wallhaven;
use crate::win_util::{enum_monitors, is_startup_enabled, set_startup_enabled};
use eframe::egui;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Instant;

// Calm Precision Fluent palette (existing WallFlow tokens + quiet sidebar tier)
const COL_BG: egui::Color32 = egui::Color32::from_rgb(11, 12, 15);           // #0B0C0F
const COL_SIDEBAR: egui::Color32 = egui::Color32::from_rgb(16, 18, 22);      // #101216
const COL_SURFACE: egui::Color32 = egui::Color32::from_rgb(23, 25, 30);      // #17191E
const COL_SURFACE_HOVER: egui::Color32 = egui::Color32::from_rgb(30, 33, 40);// #1E2128
const COL_BORDER: egui::Color32 = egui::Color32::from_rgb(38, 42, 50);       // #262A32
const COL_BORDER_SUBTLE: egui::Color32 = egui::Color32::from_rgb(31, 35, 42);
const COL_TEXT: egui::Color32 = egui::Color32::from_rgb(236, 238, 242);      // #ECEEF2
const COL_MUTED: egui::Color32 = egui::Color32::from_rgb(154, 161, 173);     // #9AA1AD
const COL_ACCENT: egui::Color32 = egui::Color32::from_rgb(122, 162, 247);    // #7AA2F7
const COL_ACCENT_SOFT: egui::Color32 = egui::Color32::from_rgb(29, 38, 56);
const COL_OK: egui::Color32 = egui::Color32::from_rgb(142, 208, 162);
const COL_ERR: egui::Color32 = egui::Color32::from_rgb(235, 132, 148);

const CARD_RADIUS: f32 = 16.0;
const CONTROL_RADIUS: f32 = 10.0;
const BTN_MIN_H: f32 = 44.0;
const PAGE_TRANSITION_SECS: f32 = 0.14;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Tab {
    Library,
    Transitions,
    General,
}

impl Tab {
    const ALL: [Tab; 3] = [Tab::Library, Tab::Transitions, Tab::General];

    fn label(self, lang: AppLanguage) -> String {
        match self {
            Tab::Library => ui_tr(lang, "Library", "المكتبة"),
            Tab::Transitions => ui_tr(lang, "Transitions", "الانتقالات"),
            Tab::General => ui_tr(lang, "General", "عام"),
        }
    }

    fn next(self) -> Tab {
        match self {
            Tab::Library => Tab::Transitions,
            Tab::Transitions => Tab::General,
            Tab::General => Tab::Library,
        }
    }

    fn prev(self) -> Tab {
        match self {
            Tab::Library => Tab::General,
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
    /// Cached Wallpaper Engine executable detection so Library tab never polls Registry/VDF per frame.
    we_detected_key: String,
    we_detected_exe: Option<std::path::PathBuf>,
    /// Tracks hover start time per tile ID so previews animate ONLY while hovered (0% idle cost).
    tile_hover_started: HashMap<u64, Instant>,
    /// Smooth non-bouncy pill toggle positions (keyed by label hash).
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
            .with_inner_size([940.0, 660.0])
            .with_min_inner_size([780.0, 540.0])
            .with_icon(window_icon)
            .with_title(init_title),
        ..Default::default()
    };

    let _ = eframe::run_native(
        init_title,
        native_options,
        Box::new(move |cc| {
            configure_fonts(&cc.egui_ctx);
            apply_calm_theme(&cc.egui_ctx);
            let brand_img = egui::ColorImage::from_rgba_unmultiplied([64, 64], &icon_rgba);
            let brand_tex = cc.egui_ctx.load_texture(
                "tayf_brand_mark",
                brand_img,
                egui::TextureOptions::LINEAR,
            );
            let baseline_cfg = cfg.clone();
            let we_detected_key = cfg.we_exe_path.clone();
            let we_detected_exe = crate::wallpaper_engine::find_wallpaper_engine_exe(&we_detected_key);
            let now = Instant::now();
            Ok(Box::new(SettingsApp {
                cfg,
                baseline_cfg,
                tab: Tab::Library,
                page_anim_start: now,
                search_query: String::new(),
                focus_search_next: false,
                startup: is_startup_enabled(),
                monitors,
                brand_tex,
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

fn apply_calm_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = COL_BG;
    visuals.panel_fill = COL_BG;
    visuals.extreme_bg_color = COL_BG;
    visuals.faint_bg_color = COL_SURFACE;
    visuals.override_text_color = Some(COL_TEXT);

    visuals.selection.bg_fill = COL_ACCENT_SOFT;
    visuals.selection.stroke = egui::Stroke::new(1.5_f32, COL_ACCENT);

    visuals.widgets.noninteractive.bg_fill = COL_SURFACE;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, COL_BORDER);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, COL_TEXT);
    visuals.widgets.noninteractive.rounding = egui::Rounding::same(CONTROL_RADIUS);

    visuals.widgets.inactive.bg_fill = COL_SURFACE;
    visuals.widgets.inactive.weak_bg_fill = COL_SURFACE;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, COL_BORDER);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, COL_TEXT);
    visuals.widgets.inactive.rounding = egui::Rounding::same(CONTROL_RADIUS);

    visuals.widgets.hovered.bg_fill = COL_SURFACE_HOVER;
    visuals.widgets.hovered.weak_bg_fill = COL_SURFACE_HOVER;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, COL_ACCENT);
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, COL_TEXT);
    visuals.widgets.hovered.rounding = egui::Rounding::same(CONTROL_RADIUS);

    visuals.widgets.active.bg_fill = COL_ACCENT_SOFT;
    visuals.widgets.active.weak_bg_fill = COL_ACCENT_SOFT;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.2_f32, COL_ACCENT);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, COL_TEXT);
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

        let mut dirty = false;
        let mut needs_repaint = false;

        // Global keyboard shortcuts (full keyboard usability):
        // Ctrl+F -> focus search, Ctrl+1/2/3 or Alt+Up/Down -> switch page, Esc -> clear search.
        let wants_kb = ctx.wants_keyboard_input();
        ctx.input(|i| {
            if (i.modifiers.ctrl && i.key_pressed(egui::Key::F)) || (!wants_kb && i.key_pressed(egui::Key::Slash)) { self.focus_search_next = true; }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::Num1) {
                self.switch_tab(Tab::Library);
            } else if i.modifiers.ctrl && i.key_pressed(egui::Key::Num2) {
                self.switch_tab(Tab::Transitions);
            } else if i.modifiers.ctrl && i.key_pressed(egui::Key::Num3) {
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

        // Poll background Wallhaven API test without blocking UI frames.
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
                Err(mpsc::TryRecvError::Empty) => {
                    needs_repaint = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.api_testing = false;
                    self.api_rx = None;
                }
            }
        }

        // Poll background GitHub release update check (opt-in only).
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
                Err(mpsc::TryRecvError::Empty) => {
                    needs_repaint = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.update_checking = false;
                    self.update_rx = None;
                }
            }
        }

        // Smooth non-bouncy page entry progress (140 ms ease-out, instant under Reduce motion)
        let page_t = if self.cfg.reduce_motion {
            1.0
        } else {
            let raw = (self.page_anim_start.elapsed().as_secs_f32() / PAGE_TRANSITION_SECS).clamp(0.0, 1.0);
            if raw < 1.0 {
                needs_repaint = true;
            }
            ease_out_cubic(raw)
        };

        // Saved badge stays softly highlighted for 1.6 s after autosave (no polling after).
        let recently_saved = self
            .last_saved_at
            .is_some_and(|t| t.elapsed().as_secs_f32() < 1.6);
        if recently_saved {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }

        // Sleek left icon sidebar (Precision Fluent)
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(232.0)
            .frame(
                egui::Frame::none()
                    .fill(COL_SIDEBAR)
                    .stroke(egui::Stroke::new(1.0_f32, COL_BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(16.0, 18.0)),
            )
            .show(ctx, |ui| {
                // Brand header — Tayf (طيف) v0.5.0
                let lang = self.cfg.language;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 11.0;
                    ui.add(
                        egui::Image::new((self.brand_tex.id(), egui::vec2(38.0, 38.0)))
                            .fit_to_exact_size(egui::vec2(38.0, 38.0)),
                    );
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(ui_tr(lang, "Tayf", "طيف"))
                                    .family(egui::FontFamily::Name("semibold".into()))
                                    .size(21.0)
                                    .color(COL_TEXT),
                            );
                            ui.label(
                                egui::RichText::new(ui_tr(lang, "طيف", "Tayf"))
                                    .size(13.0)
                                    .color(COL_MUTED),
                            );
                        });
                        ui.horizontal(|ui| {
                            egui::Frame::none()
                                .fill(COL_SURFACE)
                                .stroke(egui::Stroke::new(1.0_f32, COL_BORDER))
                                .rounding(egui::Rounding::same(5.0))
                                .inner_margin(egui::Margin::symmetric(6.0, 1.0))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(format!("v{APP_VERSION}"))
                                            .size(10.5)
                                            .color(COL_ACCENT),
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
                                            .color(COL_TEXT),
                                    )
                                    .fill(COL_SURFACE)
                                    .stroke(egui::Stroke::new(1.0_f32, COL_BORDER))
                                    .rounding(egui::Rounding::same(5.0))
                                    .min_size(egui::vec2(36.0, 20.0)),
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
                    .fill(COL_BG)
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        if self.search_query.is_empty() { COL_BORDER } else { COL_ACCENT },
                    ))
                    .rounding(egui::Rounding::same(CONTROL_RADIUS))
                    .inner_margin(egui::Margin::symmetric(10.0, 4.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (icon_rect, _) =
                                ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                            draw_search_icon(ui.painter(), icon_rect, COL_MUTED);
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
                                            egui::RichText::new("×").size(14.0).color(COL_MUTED),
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
                ui.label(
                    egui::RichText::new(ui_tr(lang, "SECTIONS", "الأقسام"))
                        .size(10.5)
                        .strong()
                        .color(COL_MUTED),
                );
                ui.add_space(4.0);

                let searching = !self.search_query.trim().is_empty();
                for (idx, t) in Tab::ALL.into_iter().enumerate() {
                    let selected = !searching && self.tab == t;
                    if self.sidebar_nav_item(ui, t, idx + 1, selected).clicked() {
                        self.search_query.clear();
                        self.switch_tab(t);
                    }
                }

                // Bottom footer: subtle autosave state + Open Tayf CTA
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    ui.add_space(2.0);
                    let open_lbl = ui_tr(
                        lang,
                        &format!("Open Tayf  ({})", self.cfg.hotkey_picker),
                        &format!("فتح طيف  ({})", self.cfg.hotkey_picker),
                    );
                    let open_btn = egui::Button::new(
                        egui::RichText::new(open_lbl)
                            .size(13.5)
                            .color(COL_BG)
                            .strong(),
                    )
                    .fill(COL_ACCENT)
                    .rounding(egui::Rounding::same(CONTROL_RADIUS))
                    .min_size(egui::vec2(200.0, BTN_MIN_H));
                    if ui
                        .add(open_btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.cfg.save_diff(&mut self.baseline_cfg);
                        spawn_self("--picker");
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let dot_col = if recently_saved { COL_OK } else { COL_MUTED };
                        let (dot_r, _) =
                            ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot_r.center(), 3.0, dot_col);
                        let lbl = if recently_saved {
                            ui_tr(lang, "Saved", "تم الحفظ")
                        } else {
                            ui_tr(lang, "Changes save automatically", "تحفظ التغييرات تلقائيا")
                        };
                        ui.label(egui::RichText::new(lbl).size(11.5).color(dot_col));
                    });
                });
            });

        // Main scrollable content panel with smooth non-bouncy page entry glide
        let query = self.search_query.trim().to_string();
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(COL_BG)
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
                            dirty |= self.ui_search_results(ui, &query, dt, &mut needs_repaint);
                        } else {
                            match self.tab {
                                Tab::Library => dirty |= self.ui_library(ui, "", dt, &mut needs_repaint),
                                Tab::Transitions => {
                                    dirty |= self.ui_transitions(ui, "", &mut needs_repaint)
                                }
                                Tab::General => {
                                    dirty |= self.ui_general(ui, "", dt, &mut needs_repaint)
                                }
                            }
                        }
                        ui.add_space(16.0);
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
        tab: Tab,
        shortcut_num: usize,
        selected: bool,
    ) -> egui::Response {
        let size = egui::vec2(200.0, BTN_MIN_H);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        let hovered = resp.hovered();
        let focused = resp.has_focus();

        let bg = if selected {
            COL_ACCENT_SOFT
        } else if hovered {
            COL_SURFACE_HOVER
        } else {
            egui::Color32::TRANSPARENT
        };
        let border = if focused {
            egui::Stroke::new(1.5_f32, COL_ACCENT)
        } else if selected {
            egui::Stroke::new(1.0_f32, COL_ACCENT.linear_multiply(0.55))
        } else {
            egui::Stroke::NONE
        };

        let painter = ui.painter();
        painter.rect(rect, egui::Rounding::same(CONTROL_RADIUS), bg, border);

        // 3 px Fluent left accent indicator pill on active tab
        if selected {
            let pill = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 4.0, rect.top() + 10.0),
                egui::pos2(rect.left() + 7.0, rect.bottom() - 10.0),
            );
            painter.rect_filled(pill, egui::Rounding::same(2.0), COL_ACCENT);
        }

        let fg = if selected || hovered { COL_TEXT } else { COL_MUTED };
        let icon_color = if selected { COL_ACCENT } else { fg };
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 26.0, rect.center().y),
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
        painter.text(
            egui::pos2(rect.left() + 44.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            tab.label(self.cfg.language),
            font,
            fg,
        );

        // Quiet keyboard hint badge on right
        painter.text(
            egui::pos2(rect.right() - 12.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            format!("^{shortcut_num}"),
            egui::FontId::proportional(10.5),
            COL_MUTED.linear_multiply(0.65),
        );

        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    fn card_frame() -> egui::Frame {
        egui::Frame::none()
            .fill(COL_SURFACE)
            .stroke(egui::Stroke::new(1.0_f32, COL_BORDER))
            .rounding(egui::Rounding::same(CARD_RADIUS))
            .inner_margin(egui::Margin::same(18.0))
    }

    fn show_card(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
        let resp = Self::card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            add_contents(ui);
        });
        // Subtle 1 px Raycast-style top-edge specular hairline inside each obsidian glass card
        let r = resp.response.rect;
        let inset = CARD_RADIUS * 0.72;
        if r.width() > inset * 2.0 + 8.0 {
            ui.painter().line_segment(
                [
                    egui::pos2(r.left() + inset, r.top() + 1.0),
                    egui::pos2(r.right() - inset, r.top() + 1.0),
                ],
                egui::Stroke::new(1.0_f32, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 17)),
            );
        }
    }

    fn section_heading(ui: &mut egui::Ui, lang: AppLanguage, title: &str, subtitle: &str) {
        let align = if lang.is_arabic() {
            egui::Align::Max
        } else {
            egui::Align::Min
        };
        ui.with_layout(egui::Layout::top_down(align), |ui| {
            ui.label(
                egui::RichText::new(title)
                    .family(egui::FontFamily::Name("semibold".into()))
                    .size(22.0)
                    .color(COL_TEXT),
            );
            ui.label(egui::RichText::new(subtitle).size(13.0).color(COL_MUTED));
        });
        ui.add_space(6.0);
    }

    fn card_header(ui: &mut egui::Ui, lang: AppLanguage, title: &str, desc: &str) {
        let align = if lang.is_arabic() {
            egui::Align::Max
        } else {
            egui::Align::Min
        };
        ui.with_layout(egui::Layout::top_down(align), |ui| {
            ui.label(
                egui::RichText::new(title)
                    .family(egui::FontFamily::Name("semibold".into()))
                    .size(15.0)
                    .color(COL_TEXT),
            );
            if !desc.is_empty() {
                ui.label(egui::RichText::new(desc).size(12.8).color(COL_MUTED));
            }
        });
        ui.add_space(4.0);
    }

    fn action_button(ui: &mut egui::Ui, label: &str, min_w: f32) -> egui::Response {
        ui.add(
            egui::Button::new(egui::RichText::new(label).size(13.5).color(COL_TEXT))
                .fill(COL_BG)
                .stroke(egui::Stroke::new(1.0_f32, COL_BORDER))
                .rounding(egui::Rounding::same(CONTROL_RADIUS))
                .min_size(egui::vec2(min_w, BTN_MIN_H)),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    fn choice_chip(ui: &mut egui::Ui, selected: bool, label: &str) -> egui::Response {
        let fill = if selected { COL_ACCENT_SOFT } else { COL_BG };
        let stroke = if selected {
            egui::Stroke::new(1.2_f32, COL_ACCENT)
        } else {
            egui::Stroke::new(1.0_f32, COL_BORDER)
        };
        let color = if selected { COL_TEXT } else { COL_MUTED };
        ui.add(
            egui::Button::new(egui::RichText::new(label).size(13.0).color(color))
                .fill(fill)
                .stroke(stroke)
                .rounding(egui::Rounding::same(CONTROL_RADIUS))
                .min_size(egui::vec2(86.0, BTN_MIN_H)),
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

    /// Clean Fluent pill toggle row (title + short description on left, smooth non-bouncy switch on right).
    fn toggle_row(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        desc: &str,
        value: &mut bool,
        dt: f32,
        needs_repaint: &mut bool,
    ) -> bool {
        let row_w = ui.available_width();
        let row_h = 46.0;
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
                if hovered { COL_SURFACE_HOVER } else { egui::Color32::TRANSPARENT },
                if focused {
                    egui::Stroke::new(1.5_f32, COL_ACCENT)
                } else {
                    egui::Stroke::NONE
                },
            );
        }

        // Text stack + Fluent pill switch (mirrored cleanly in Arabic RTL mode)
        let sw_w = 42.0;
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
            egui::pos2(text_x, rect.center().y - 8.0),
            text_align,
            title,
            egui::FontId::proportional(14.0),
            COL_TEXT,
        );
        painter.text(
            egui::pos2(text_x, rect.center().y + 9.5),
            text_align,
            desc,
            egui::FontId::proportional(12.2),
            COL_MUTED,
        );

        let sw_rect = egui::Rect::from_center_size(
            egui::pos2(sw_center_x, rect.center().y),
            egui::vec2(sw_w, sw_h),
        );
        let track_col = lerp_color(COL_BG, COL_ACCENT, t);
        let track_border = lerp_color(COL_BORDER, COL_ACCENT, t);
        painter.rect(
            sw_rect,
            egui::Rounding::same(sw_h * 0.5),
            track_col,
            egui::Stroke::new(1.0_f32, track_border),
        );
        let thumb_r = 8.0;
        let thumb_x = egui::lerp((sw_rect.left() + 12.0)..=(sw_rect.right() - 12.0), t);
        let thumb_col = lerp_color(COL_MUTED, COL_BG, t);
        painter.circle_filled(egui::pos2(thumb_x, sw_rect.center().y), thumb_r, thumb_col);

        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        changed
    }

    /// Hover-only animation phase `0.0..1.0` (strictly 0.0 and 0 repaints when not hovered).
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

    fn transition_tile(
        &mut self,
        ui: &mut egui::Ui,
        kind: TransitionKind,
        selected: bool,
        tile_w: f32,
        needs_repaint: &mut bool,
    ) -> bool {
        let size = egui::vec2(tile_w, 92.0);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        let hovered = resp.hovered();
        let focused = resp.has_focus();
        let phase = self.hover_phase(hash_key(&format!("tr_{}", kind.name())), hovered, needs_repaint);

        let bg = if selected {
            COL_ACCENT_SOFT
        } else if hovered {
            COL_SURFACE_HOVER
        } else {
            COL_BG
        };
        let border = if selected || focused {
            egui::Stroke::new(1.5_f32, COL_ACCENT)
        } else if hovered {
            egui::Stroke::new(1.0_f32, COL_ACCENT.linear_multiply(0.65))
        } else {
            egui::Stroke::new(1.0_f32, COL_BORDER)
        };

        let painter = ui.painter();
        painter.rect(rect, egui::Rounding::same(12.0), bg, border);

        // Mini preview canvas (animates smoothly ONLY on hover)
        let canvas = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 8.0, rect.top() + 8.0),
            egui::pos2(rect.right() - 8.0, rect.bottom() - 28.0),
        );
        draw_transition_preview(painter, canvas, kind, phase, selected);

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
            if selected || hovered { COL_TEXT } else { COL_MUTED },
        );

        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    fn style_tile(
        &mut self,
        ui: &mut egui::Ui,
        style: PickerStyle,
        selected: bool,
        tile_w: f32,
        needs_repaint: &mut bool,
    ) -> bool {
        let size = egui::vec2(tile_w, 108.0);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        let hovered = resp.hovered();
        let focused = resp.has_focus();
        let phase = self.hover_phase(hash_key(&format!("st_{}", style.name())), hovered, needs_repaint);

        let bg = if selected {
            COL_ACCENT_SOFT
        } else if hovered {
            COL_SURFACE_HOVER
        } else {
            COL_BG
        };
        let border = if selected || focused {
            egui::Stroke::new(1.5_f32, COL_ACCENT)
        } else if hovered {
            egui::Stroke::new(1.0_f32, COL_ACCENT.linear_multiply(0.65))
        } else {
            egui::Stroke::new(1.0_f32, COL_BORDER)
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
            if selected || hovered { COL_TEXT } else { COL_MUTED },
        );

        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    fn draw_live_look_card(&self, ui: &mut egui::Ui) {
        let lang = self.cfg.language;
        Self::show_card(ui, |ui| {
            Self::card_header(
                ui,
                lang,
                &ui_tr(lang, "Current look", "المظهر الحالي"),
                &ui_tr_wrap(
                    lang,
                    "Live preview of your picker layout, card edges, and backdrop.",
                    "معاينة مباشرة لتخطيط العجلة وحواف البطاقات والخلفية.",
                    68,
                ),
            );
            let avail_w = ui.available_width();
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(avail_w, 122.0), egui::Sense::hover());
            let painter = ui.painter();

            // Backdrop tier preview
            let bg_fill = match self.cfg.backdrop_mode {
                BackdropMode::Transparent => egui::Color32::from_rgb(18, 22, 30),
                BackdropMode::Blurred => egui::Color32::from_rgb(22, 27, 42),
                BackdropMode::Wallpaper => egui::Color32::from_rgb(26, 36, 54),
            };
            painter.rect(
                rect,
                egui::Rounding::same(12.0),
                bg_fill,
                egui::Stroke::new(1.0_f32, COL_BORDER),
            );

            // Subtle simulated desktop window in Transparent mode
            if self.cfg.backdrop_mode == BackdropMode::Transparent {
                let win = egui::Rect::from_min_max(
                    egui::pos2(rect.left() + 14.0, rect.top() + 12.0),
                    egui::pos2(rect.left() + rect.width() * 0.44, rect.bottom() - 18.0),
                );
                painter.rect(
                    win,
                    egui::Rounding::same(6.0),
                    egui::Color32::from_rgb(25, 29, 38),
                    egui::Stroke::new(1.0_f32, COL_BORDER),
                );
            } else if self.cfg.backdrop_mode == BackdropMode::Blurred {
                painter.circle_filled(
                    egui::pos2(rect.left() + rect.width() * 0.25, rect.center().y),
                    42.0,
                    COL_ACCENT.linear_multiply(0.14),
                );
                painter.circle_filled(
                    egui::pos2(rect.right() - rect.width() * 0.22, rect.center().y),
                    38.0,
                    egui::Color32::from_rgb(160, 120, 220).linear_multiply(0.12),
                );
            }

            // Simulated taskbar strip (always clear and visible)
            let tb = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 1.0, rect.bottom() - 10.0),
                egui::pos2(rect.right() - 1.0, rect.bottom() - 1.0),
            );
            painter.rect_filled(tb, egui::Rounding::same(2.0), COL_BG.linear_multiply(0.85));

            // Mini cards matching current picker style + card edges
            let stage = rect.shrink2(egui::vec2(36.0, 18.0));
            draw_style_preview(
                painter,
                stage,
                self.cfg.picker_style,
                self.cfg.card_edges,
                0.0,
                self.cfg.dynamic_accent,
            );

            // Quiet summary pills in top-right of preview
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
                COL_MUTED,
            );
        });
    }

    fn ui_search_results(
        &mut self,
        ui: &mut egui::Ui,
        query: &str,
        dt: f32,
        needs_repaint: &mut bool,
    ) -> bool {
        let lang = self.cfg.language;
        Self::section_heading(
            ui,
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
        dirty |= self.ui_library(ui, query, dt, needs_repaint);
        if ui.cursor().top() > before + 2.0 {
            any = true;
        }
        let before = ui.cursor().top();
        dirty |= self.ui_transitions(ui, query, needs_repaint);
        if ui.cursor().top() > before + 2.0 {
            any = true;
        }
        let before = ui.cursor().top();
        dirty |= self.ui_general(ui, query, dt, needs_repaint);
        if ui.cursor().top() > before + 2.0 {
            any = true;
        }

        if !any {
            Self::show_card(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(10.0);
                    ui.label(
                        egui::RichText::new(ui_tr(lang, "No matching settings", "لا توجد إعدادات مطابقة"))
                            .size(15.0)
                            .strong()
                            .color(COL_TEXT),
                    );
                    ui.label(
                        egui::RichText::new(ui_tr_wrap(
                            lang,
                            "Try searching for \"folder\", \"ripple\", \"backdrop\", \"peek\", or \"accent\".",
                            "جرب البحث عن \"مجلد\" أو \"انتقال\" أو \"خلفية\" أو \"لغة\" أو \"اختصار\".",
                            64,
                        ))
                        .size(12.5)
                        .color(COL_MUTED),
                    );
                    ui.add_space(8.0);
                    if Self::action_button(ui, &ui_tr(lang, "Clear search", "مسح البحث"), 130.0).clicked() {
                        self.search_query.clear();
                    }
                    ui.add_space(6.0);
                });
            });
        }
        dirty
    }

    fn ui_library(
        &mut self,
        ui: &mut egui::Ui,
        query: &str,
        dt: f32,
        needs_repaint: &mut bool,
    ) -> bool {
        let mut dirty = false;
        let lang = self.cfg.language;
        if query.is_empty() {
            Self::section_heading(
                ui,
                lang,
                &ui_tr(lang, "Library", "المكتبة"),
                &ui_tr_wrap(
                    lang,
                    "Manage your local folders, Wallhaven, and Wallpaper Engine.",
                    "أدر مجلداتك المحلية و Wallhaven و Wallpaper Engine.",
                    68,
                ),
            );
        }

        if settings_card_matches(query, "local folder wallpaper directory browse open pictures مجلد محلي خلفيات") {
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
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
                    if Self::action_button(ui, &ui_tr(lang, "Browse", "استعراض"), 90.0).clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_folder() {
                            let s = p.to_string_lossy().into_owned();
                            self.cfg.wallpaper_folder = s.clone();
                            self.cfg.remember_folder(&s);
                            dirty = true;
                        }
                    }
                    if Self::action_button(ui, &ui_tr(lang, "Open", "فتح"), 76.0).clicked() {
                        open_in_explorer(&self.cfg.wallpaper_folder);
                    }
                });
            });
        }

        if settings_card_matches(query, "saved folders quick switch tab collections directories مجلدات محفوظة") {
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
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
                        if Self::choice_chip(ui, is_active, &chip_lbl).clicked() && !is_active {
                            switch_to = Some(folder.clone());
                        }
                        ui.label(egui::RichText::new(shape_ar_for_egui(folder)).size(11.5).color(COL_MUTED));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if self.cfg.saved_folders.len() > 1
                                && !is_active
                                && Self::action_button(ui, &ui_tr(lang, "Remove", "إزالة"), 74.0).clicked()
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
                    && Self::action_button(ui, &ui_tr(lang, "Add folder...", "إضافة مجلد..."), 116.0).clicked()
                {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        let s = p.to_string_lossy().into_owned();
                        self.cfg.remember_folder(&s);
                        dirty = true;
                    }
                }
            });
        }

        if settings_card_matches(query, "wallhaven download folder save online images تحميلات تنزيل") {
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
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
                        &ui_tr(lang, "Choose where downloaded wallpapers go...", "اختر مجلد حفظ الخلفيات المحملة..."),
                        field_w,
                    )
                    .changed()
                    {
                        dirty = true;
                    }
                    if Self::action_button(ui, &ui_tr(lang, "Browse", "استعراض"), 90.0).clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_folder() {
                            self.cfg.wallhaven_download_folder = p.to_string_lossy().into_owned();
                            dirty = true;
                        }
                    }
                    if Self::action_button(ui, &ui_tr(lang, "Open", "فتح"), 76.0).clicked() {
                        open_in_explorer(&self.cfg.wallhaven_download_folder);
                    }
                });
            });
        }

        if settings_card_matches(query, "wallhaven api key test connection encrypted dpapi مفتاح اتصال") {
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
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
                        egui::RichText::new(btn_lbl)
                            .size(13.5)
                            .color(COL_TEXT),
                    )
                    .fill(COL_BG)
                    .stroke(egui::Stroke::new(1.0_f32, COL_BORDER))
                    .rounding(egui::Rounding::same(CONTROL_RADIUS))
                    .min_size(egui::vec2(108.0, BTN_MIN_H));
                    if ui.add_enabled(!self.api_testing, btn).clicked() {
                        self.api_testing = true;
                        self.api_ok = None;
                        self.api_status = ui_tr(lang, "Testing connection...", "جاري فحص الاتصال...");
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
                        Some(true) => COL_OK,
                        Some(false) => COL_ERR,
                        None => COL_MUTED,
                    };
                    ui.label(egui::RichText::new(&self.api_status).size(12.5).color(col));
                }
            });
        }

        if settings_card_matches(query, "wallhaven feed sorting categories toplist hot views random general anime people فرز تصنيفات") {
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
                    lang,
                    &ui_tr(lang, "Wallhaven feed", "تصفية نتائج Wallhaven"),
                    &ui_tr_wrap(
                        lang,
                        "Default sorting and categories when browsing online.",
                        "الفرز والتصنيفات الافتراضية عند التصفح أونلاين.",
                        66,
                    ),
                );
                ui.label(egui::RichText::new(ui_tr(lang, "Sorting", "الفرز")).size(12.5).color(COL_MUTED));
                ui.horizontal_wrapped(|ui| {
                    for id in ["toplist", "hot", "views", "random"] {
                        let lbl = shape_ar_for_egui(wh_sort_label(lang, id));
                        if Self::choice_chip(ui, self.cfg.wallhaven_sorting == id, &lbl).clicked() {
                            self.cfg.wallhaven_sorting = id.into();
                            dirty = true;
                        }
                    }
                });

                ui.add_space(4.0);
                ui.label(egui::RichText::new(ui_tr(lang, "Categories", "التصنيفات")).size(12.5).color(COL_MUTED));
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
                    if Self::choice_chip(ui, g, &ui_tr(lang, "General", "عام")).clicked() {
                        g = !g;
                        cat_changed = true;
                    }
                    if Self::choice_chip(ui, a, &ui_tr(lang, "Anime", "أنمي")).clicked() {
                        a = !a;
                        cat_changed = true;
                    }
                    if Self::choice_chip(ui, p, &ui_tr(lang, "People", "أشخاص")).clicked() {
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

        if settings_card_matches(query, "wallpaper engine steam workshop live animated quit stop pause play متحركة") {
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
                    lang,
                    "Wallpaper Engine",
                    &ui_tr_wrap(
                        lang,
                        "Browse Steam Workshop wallpapers in the WE tab. Never launched while browsing and exits to 0 MB when you return to a static image.",
                        "تصفح خلفيات Steam Workshop في تبويب WE. لا يعمل أثناء التصفح ويغلق تماما عند العودة لصورة عادية.",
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
                        COL_OK,
                    ),
                    None => (
                        ui_tr_wrap(
                            lang,
                            "Not auto-detected — browse for wallpaper64.exe below if installed elsewhere.",
                            "لم يتم اكتشافه تلقائيا — حدد مسار wallpaper64.exe أدناه إذا كان مثبتا بمكان آخر.",
                            66,
                        ),
                        COL_MUTED,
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
                    if Self::action_button(ui, &ui_tr(lang, "Browse", "استعراض"), 100.0).clicked() {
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

                let mut quit_we = self.cfg.we_quit_on_static;
                if self.toggle_row(
                    ui,
                    &ui_tr(lang, "Quit Wallpaper Engine on static wallpaper", "إغلاق Wallpaper Engine عند اختيار صورة عادية"),
                    &ui_tr(lang, "Exits WE completely (0 MB RAM, 0% GPU) on static images.", "يغلق البرنامج بالكامل (0 MB رام) عند العودة لخلفية ثابتة."),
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
                    &ui_tr(lang, "Include built-in default wallpapers", "تضمين الخلفيات الافتراضية المدمجة"),
                    &ui_tr(lang, "Show Wallpaper Engine's bundled defaults alongside Workshop items.", "عرض خلفيات البرنامج الافتراضية مع اشتراكات Workshop."),
                    &mut inc_def,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.we_include_defaults = inc_def;
                    dirty = true;
                }

                ui.add_space(4.0);
                ui.label(egui::RichText::new(ui_tr(lang, "Live reveal handoff", "توقيت الكشف المباشر")).size(12.5).color(COL_MUTED));
                ui.horizontal(|ui| {
                    for (ms, en, ar) in [
                        (220u32, "Fast", "سريع"),
                        (350, "Balanced", "متوازن"),
                        (550, "Smooth", "سلس"),
                    ] {
                        if Self::choice_chip(ui, self.cfg.we_reveal_delay_ms == ms, &ui_tr(lang, en, ar)).clicked()
                        {
                            self.cfg.we_reveal_delay_ms = ms;
                            dirty = true;
                        }
                    }
                });

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if Self::action_button(ui, &ui_tr(lang, "Pause", "إيقاف مؤقت"), 92.0).clicked() {
                        let exe = self.cfg.we_exe_path.clone();
                        std::thread::spawn(move || {
                            let _ = crate::wallpaper_engine::control_wallpaper_engine(&exe, "pause");
                        });
                    }
                    if Self::action_button(ui, &ui_tr(lang, "Resume", "استئناف"), 92.0).clicked() {
                        let exe = self.cfg.we_exe_path.clone();
                        std::thread::spawn(move || {
                            let _ = crate::wallpaper_engine::control_wallpaper_engine(&exe, "play");
                        });
                    }
                    if Self::action_button(ui, &ui_tr(lang, "Stop & Quit WE", "إيقاف وإغلاق WE"), 140.0).clicked() {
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

        dirty
    }

    fn ui_transitions(
        &mut self,
        ui: &mut egui::Ui,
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
                            .size(22.0)
                            .color(COL_TEXT),
                    );
                    ui.label(
                        egui::RichText::new(ui_tr(
                            lang,
                            "Hover any tile to preview its motion.",
                            "مرّر الماوس على أي تأثير لمعاينة حركته.",
                        ))
                        .size(13.0)
                        .color(COL_MUTED),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let preview = egui::Button::new(
                        egui::RichText::new(ui_tr(lang, "Preview Now", "معاينة الآن"))
                            .size(13.5)
                            .strong()
                            .color(COL_BG),
                    )
                    .fill(COL_ACCENT)
                    .rounding(egui::Rounding::same(CONTROL_RADIUS))
                    .min_size(egui::vec2(126.0, BTN_MIN_H));
                    if ui
                        .add(preview)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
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
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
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
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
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
                        if Self::choice_chip(ui, selected, &ui_tr(lang, en, ar)).clicked() {
                            self.cfg.duration_secs = secs;
                            dirty = true;
                        }
                    }
                });
            });
        }

        if settings_card_matches(query, "start point origin cursor center corner نقطة البداية مؤشر") {
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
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
                        if Self::choice_chip(ui, self.cfg.origin == o, &lbl).clicked() {
                            self.cfg.origin = o;
                            dirty = true;
                        }
                    }
                });
            });
        }

        if settings_card_matches(query, "monitor display multi screen target شاشة شاشات") {
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
                    lang,
                    &ui_tr(lang, "Target monitor", "الشاشة المستهدفة"),
                    &ui_tr_wrap(
                        lang,
                        "Choose whether wallpapers update across all displays or one monitor.",
                        "اختر تحديث الخلفية على كل الشاشات أو شاشة واحدة محددة.",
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
                    if Self::choice_chip(ui, self.cfg.target_monitor < 0, &all_lbl).clicked() {
                        self.cfg.target_monitor = -1;
                        dirty = true;
                    }
                    for (i, &(mw, mh)) in self.monitors.iter().enumerate() {
                        let label = ui_tr(
                            lang,
                            &format!("Monitor {} ({} × {})", i + 1, mw, mh),
                            &format!("الشاشة {} ({} × {})", i + 1, mw, mh),
                        );
                        if Self::choice_chip(ui, self.cfg.target_monitor == i as i32, &label)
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
        query: &str,
        dt: f32,
        needs_repaint: &mut bool,
    ) -> bool {
        let mut dirty = false;
        let lang = self.cfg.language;
        if query.is_empty() {
            Self::section_heading(
                ui,
                lang,
                &ui_tr(lang, "General", "عام"),
                &ui_tr_wrap(
                    lang,
                    "Language, picker appearance, motion, startup, and updates.",
                    "اللغة ومظهر العجلة والحركة والتشغيل التلقائي والتحديثات.",
                    68,
                ),
            );
            self.draw_live_look_card(ui);
        }

        if settings_card_matches(query, "language arabic english لغة عربي انجليزي العربية") {
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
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
            "picker layout style coverflow cards orbit accordion film roll radial fan تخطيط عجلة ستايل",
        ) {
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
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
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
                    lang,
                    &ui_tr(lang, "Backdrop & cards", "الخلفية والبطاقات"),
                    &ui_tr_wrap(
                        lang,
                        "Press B in Tayf to cycle Transparent, Blurred, or Wallpaper.",
                        "اضغط B داخل طيف للتبديل بين شفاف ومضبب وخلفية كاملة.",
                        66,
                    ),
                );
                ui.label(egui::RichText::new(ui_tr(lang, "Card edges", "حواف البطاقات")).size(12.5).color(COL_MUTED));
                ui.horizontal(|ui| {
                    for &edge in CardEdges::ALL {
                        let lbl = shape_ar_for_egui(card_edges_label(lang, edge));
                        if Self::choice_chip(ui, self.cfg.card_edges == edge, &lbl).clicked() {
                            self.cfg.card_edges = edge;
                            dirty = true;
                        }
                    }
                });
                ui.add_space(4.0);
                ui.label(egui::RichText::new(ui_tr(lang, "Backdrop", "الخلفية")).size(12.5).color(COL_MUTED));
                ui.horizontal(|ui| {
                    for &bm in BackdropMode::ALL {
                        let lbl = shape_ar_for_egui(backdrop_label(lang, bm));
                        if Self::choice_chip(ui, self.cfg.backdrop_mode == bm, &lbl).clicked() {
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
                    &ui_tr(lang, "Dynamic card accent", "لون إطار ديناميكي"),
                    &ui_tr(lang, "Match the selected border and highlights to the active wallpaper color.", "مطابقة لون الإطار والتحديد مع لون الخلفية المختارة."),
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
                    &ui_tr(lang, "Subtle card depth & sheen", "ميلان ولمعة خفيفة للبطاقة"),
                    &ui_tr(lang, "Gentle mouse-follow tilt and soft light on the selected card.", "ميلان ناعم يتبع الماوس مع إضاءة خفيفة على البطاقة المحددة."),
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
                    &ui_tr(lang, "Show bottom shortcut hints", "إظهار شريط الاختصارات السفلي"),
                    &ui_tr(lang, "Display compact keycaps along the bottom (toggle anytime with ?).", "عرض اختصارات الأزرار بالأسفل (يمكن إخفاؤها بزر ?)."),
                    &mut hints_on,
                    dt,
                    needs_repaint,
                ) {
                    self.cfg.show_picker_hints = hints_on;
                    dirty = true;
                }
            });
        }

        if settings_card_matches(query, "instant mode performance reduce motion startup boot tray windows أداء سرعة تشغيل أصوات") {
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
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
                    &ui_tr(lang, "Instant mode", "الوضع الفوري"),
                    &ui_tr(lang, "Keep GPU helper warm for 5 min after use, then exit to ~3 MB idle.", "يبقي محرك GPU جاهزا 5 دقائق ثم يعود إلى ~3 MB بالخمول."),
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
                    &ui_tr(lang, "Reduce motion", "تقليل الحركة"),
                    &ui_tr(lang, "Use short calm fades instead of zooms, glides, and hover animations.", "استخدام تلاشي هادئ وقصير بدلا من الحركات والتكبير."),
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
                    &ui_tr(lang, "Quiet interface sounds", "أصوات واجهة هادئة"),
                    &ui_tr(lang, "Subtle tactile tick on scroll and soft chime on apply.", "نقرة خفيفة عند التمرير ونغمة هادئة عند تطبيق الخلفية."),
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
                    &ui_tr(lang, "Start with Windows", "التشغيل مع ويندوز"),
                    &ui_tr(lang, "Launch silently in the system tray when you sign in.", "يبدأ بصمت في شريط النظام عند تسجيل الدخول."),
                    &mut st_on,
                    dt,
                    needs_repaint,
                ) {
                    self.startup = st_on;
                    set_startup_enabled(self.startup);
                }
            });
        }

        if settings_card_matches(query, "auto switch schedule timer fullscreen pause game تبديل تلقائي مؤقت ألعاب") {
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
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
                        if Self::choice_chip(ui, self.cfg.auto_switch_minutes == m, &ui_tr(lang, en, ar)).clicked() {
                            self.cfg.auto_switch_minutes = m;
                            dirty = true;
                        }
                    }
                });
                ui.add_space(2.0);
                let mut pause_fs = self.cfg.pause_when_fullscreen;
                if self.toggle_row(
                    ui,
                    &ui_tr(lang, "Pause in fullscreen", "إيقاف مؤقت بملء الشاشة"),
                    &ui_tr(lang, "Skip scheduled switches while games or fullscreen apps are active.", "تخطي التبديل التلقائي أثناء الألعاب أو التطبيقات بملء الشاشة."),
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
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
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
                    &ui_tr(lang, "Peek (hold Space)", "معاينة سريعة (اضغط Space)"),
                    &ui_tr(lang, "Preview the selected wallpaper full screen until you release.", "عرض الخلفية بملء الشاشة مؤقتا طالما الزر مضغوط."),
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
                    &ui_tr(lang, "Undo (Z)", "تراجع (Z)"),
                    &ui_tr(lang, "Restore the previous wallpaper from inside the picker.", "استعادة الخلفية السابقة بضغطة زر داخل العجلة."),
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
                    &ui_tr(lang, "Monitor throw (1 / 2)", "إرسال لشاشة محددة (1 / 2)"),
                    &ui_tr(lang, "Send the selected wallpaper to a specific monitor only.", "تطبيق الخلفية المختارة على الشاشة 1 أو 2 فقط."),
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
                    &ui_tr(lang, "Color mood dots", "نقاط تصفية الألوان"),
                    &ui_tr(lang, "Filter wallpapers by dominant tone beside the search bar.", "تصفية الخلفيات حسب اللون السائد بجانب شريط البحث."),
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
                    &ui_tr(lang, "Surprise me (R)", "فاجئني (R)"),
                    &ui_tr(lang, "Spin smoothly through cards to a random pick.", "تدوير سلس للعجلة نحو اختيار عشوائي."),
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
                    &ui_tr(lang, "Windows accent sync", "مزامنة لون تمييز ويندوز"),
                    &ui_tr(lang, "Match Windows accent color to each applied wallpaper.", "مطابقة لون نظام ويندوز مع كل خلفية جديدة (قابل للاستعادة)."),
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
                    if Self::action_button(ui, &ui_tr(lang, "Restore Windows accent", "استعادة لون ويندوز الأصلي"), 196.0).clicked() {
                        self.restore_saved_accent();
                    }
                }
                if !self.accent_status.is_empty() {
                    ui.label(
                        egui::RichText::new(&self.accent_status)
                            .size(12.5)
                            .color(COL_OK),
                    );
                }
            });
        }

        if settings_card_matches(query, "day night folders daytime nighttime schedule نهار ليل مجلدات") {
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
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
                    &ui_tr(lang, "Enable day & night folders", "تفعيل مجلدات النهار والليل"),
                    &ui_tr(lang, "Auto-switch picks from the matching folder based on local time.", "يختار التبديل التلقائي من المجلد المناسب للوقت الحالي."),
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
                        ui.add_sized([52.0, BTN_MIN_H], egui::Label::new(ui_tr(lang, "Day", "النهار")));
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
                        if Self::action_button(ui, &ui_tr(lang, "Browse", "استعراض"), 90.0).clicked() {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                self.cfg.day_folder = p.to_string_lossy().into_owned();
                                dirty = true;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add_sized([52.0, BTN_MIN_H], egui::Label::new(ui_tr(lang, "Night", "الليل")));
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
                        if Self::action_button(ui, &ui_tr(lang, "Browse", "استعراض"), 90.0).clicked() {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                self.cfg.night_folder = p.to_string_lossy().into_owned();
                                dirty = true;
                            }
                        }
                    });
                }
            });
        }

        if settings_card_matches(query, "hotkeys shortcuts global keybind alt w random picker اختصارات مفاتيح") {
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
                    lang,
                    &ui_tr(lang, "Global hotkeys", "الاختصارات العالمية"),
                    &ui_tr_wrap(
                        lang,
                        "Format examples: Alt+W, Ctrl+Alt+W, Alt+Shift+Space, Ctrl+F9.",
                        "أمثلة الصيغة: Alt+W أو Ctrl+Alt+W أو Alt+Shift+Space.",
                        66,
                    ),
                );
                let picker_valid = crate::win_util::parse_hotkey_spec(&self.cfg.hotkey_picker).is_some();
                let random_valid = crate::win_util::parse_hotkey_spec(&self.cfg.hotkey_random).is_some();
                let mut hk_changed = false;
                ui.horizontal(|ui| {
                    ui.add_sized([124.0, BTN_MIN_H], egui::Label::new(ui_tr(lang, "Open picker", "فتح طيف")));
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
                        .color(if picker_valid { COL_OK } else { COL_ERR }),
                    );
                });
                ui.horizontal(|ui| {
                    ui.add_sized([124.0, BTN_MIN_H], egui::Label::new(ui_tr(lang, "Random wallpaper", "خلفية عشوائية")));
                    if Self::text_field(ui, &mut self.cfg.hotkey_random, "Alt+Shift+W", 200.0).changed() {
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
                        .color(if random_valid { COL_OK } else { COL_ERR }),
                    );
                });
                if hk_changed && picker_valid && random_valid {
                    self.cfg.save_diff(&mut self.baseline_cfg);
                    notify_daemon_reload_hotkeys();
                }
            });
        }

        if settings_card_matches(query, "cache thumbnail clear config json files preset export import intro كاش اعدادات") {
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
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
                    if Self::action_button(ui, &ui_tr(lang, "Export preset", "تصدير الإعدادات"), 136.0).clicked() {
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
                    if Self::action_button(ui, &ui_tr(lang, "Import preset", "استيراد الإعدادات"), 136.0).clicked() {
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
                    if Self::action_button(ui, &ui_tr(lang, "Clear thumbnail cache", "مسح كاش الصور"), 174.0).clicked() {
                        let dir = AppConfig::cache_dir().join("ThumbCache");
                        let _ = fs::remove_dir_all(&dir);
                        self.cache_status = ui_tr(
                            lang,
                            "Thumbnail cache cleared.",
                            "تم مسح كاش الصور المصغرة.",
                        );
                    }
                    if Self::action_button(ui, &ui_tr(lang, "Open config.json", "فتح config.json"), 146.0).clicked() {
                        self.cfg.save_diff(&mut self.baseline_cfg);
                        let _ = Command::new("cmd")
                            .args(["/C", "start", "", &AppConfig::config_path().to_string_lossy()])
                            .spawn();
                    }
                    if Self::action_button(ui, &ui_tr(lang, "Replay intro", "إعادة المقدمة"), 124.0).clicked() {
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
                            .color(COL_OK),
                    );
                }
            });
        }

        if settings_card_matches(query, "updates update version github release v0.5.0 about tayf تحديث اصدار") {
            Self::show_card(ui, |ui| {
                Self::card_header(
                    ui,
                    lang,
                    &ui_tr(lang, "Updates & About", "التحديثات وحول طيف"),
                    &ui_tr_wrap(
                        lang,
                        &format!("Tayf v{APP_VERSION} · Checks GitHub Releases only when you click below."),
                        &format!("طيف v{APP_VERSION} · يتحقق من إصدارات GitHub فقط عند ضغط الزر."),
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
                        egui::RichText::new(check_lbl).size(13.5).color(COL_TEXT),
                    )
                    .fill(COL_BG)
                    .stroke(egui::Stroke::new(1.0_f32, COL_BORDER))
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
                        self.update_status = ui_tr(lang, "Checking GitHub Releases...", "جاري فحص GitHub Releases...");
                        let (tx, rx) = mpsc::channel();
                        std::thread::spawn(move || {
                            let _ = tx.send(check_github_update());
                        });
                        self.update_rx = Some(rx);
                    }

                    if let Some(ref url) = self.update_url {
                        if Self::action_button(
                            ui,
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
                        Some(true) => COL_OK,
                        Some(false) => COL_ERR,
                        None => COL_MUTED,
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
    let c = egui::pos2(rect.left() + rect.width() * 0.42, rect.top() + rect.height() * 0.42);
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
        Tab::Library => {
            // Minimal layered gallery frame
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
            // Concentric motion rings
            painter.circle_stroke(r.center(), r.width() * 0.42, stroke);
            painter.circle_stroke(r.center(), r.width() * 0.18, stroke);
        }
        Tab::General => {
            // Minimal horizontal sliders (2 lines + 2 knobs)
            let y1 = r.top() + r.height() * 0.32;
            let y2 = r.top() + r.height() * 0.68;
            painter.line_segment([egui::pos2(r.left() + 1.0, y1), egui::pos2(r.right() - 1.0, y1)], stroke);
            painter.line_segment([egui::pos2(r.left() + 1.0, y2), egui::pos2(r.right() - 1.0, y2)], stroke);
            painter.circle_filled(egui::pos2(r.left() + r.width() * 0.34, y1), 2.4, col);
            painter.circle_filled(egui::pos2(r.left() + r.width() * 0.68, y2), 2.4, col);
        }
    }
}

/// Miniature vector transition preview inside a tile (static crisp rest frame when `phase == 0.0`,
/// smooth loop ONLY while hovered).
fn draw_transition_preview(
    painter: &egui::Painter,
    canvas: egui::Rect,
    kind: TransitionKind,
    phase: f32,
    selected: bool,
) {
    let p = if phase > 0.0 { ease_out_cubic(phase) } else { 0.48 };
    let old_col = egui::Color32::from_rgb(24, 28, 36);
    let new_col = if selected {
        COL_ACCENT.linear_multiply(0.52)
    } else {
        egui::Color32::from_rgb(58, 76, 114)
    };
    let hi_col = if selected { COL_ACCENT } else { COL_TEXT.linear_multiply(0.75) };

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
                clipped.circle_stroke(c, rad - 5.0, egui::Stroke::new(1.0_f32, hi_col.linear_multiply(0.45)));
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
                [egui::pos2(edge_x, canvas.top()), egui::pos2(edge_x, canvas.bottom())],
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
                [egui::pos2(x_top, canvas.top()), egui::pos2(x_bot, canvas.bottom())],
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
        egui::Stroke::new(1.0_f32, COL_BORDER_SUBTLE),
    );
}

/// Miniature picker-style preview (animates gently ONLY while hovered).
fn draw_style_preview(
    painter: &egui::Painter,
    canvas: egui::Rect,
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

    let draw_mini_card = |cx: f32, cy: f32, cw: f32, ch: f32, alpha: f32, is_hero: bool| {
        let r = egui::Rect::from_center_size(egui::pos2(cx, cy), egui::vec2(cw, ch));
        let fill = if is_hero {
            egui::Color32::from_rgb(66, 86, 128).linear_multiply(alpha)
        } else {
            egui::Color32::from_rgb(38, 44, 58).linear_multiply(alpha)
        };
        let stroke = if is_hero && accent_hero {
            egui::Stroke::new(1.2_f32, COL_ACCENT)
        } else if edges == CardEdges::Framed {
            egui::Stroke::new(1.0_f32, COL_BORDER.linear_multiply(alpha))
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
                let cx = c.x + off.signum() * (first * (0.5 * (open_w + slim_w) + gap) + rest * (slim_w + gap));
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
        assert_eq!(Tab::Library.next(), Tab::Transitions);
        assert_eq!(Tab::Transitions.next(), Tab::General);
        assert_eq!(Tab::General.next(), Tab::Library);
        assert_eq!(Tab::Library.prev(), Tab::General);
    }
}
