use crate::brand_icon::generate_brand_icon_rgba;
use crate::config::{AppConfig, BackdropMode, CardEdges, OriginKind, PickerStyle, TransitionKind};
use crate::daemon::spawn_self;
use crate::wallhaven::search_wallhaven;
use crate::win_util::{enum_monitors, is_startup_enabled, set_startup_enabled};
use eframe::egui;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

// Design tokens (calm dark surface, quiet borders, subtle accent, no glow)
const COL_BG: egui::Color32 = egui::Color32::from_rgb(11, 12, 15);        // #0B0C0F
const COL_SURFACE: egui::Color32 = egui::Color32::from_rgb(23, 25, 30);   // #17191E
const COL_SURFACE_HOVER: egui::Color32 = egui::Color32::from_rgb(31, 34, 41);
const COL_BORDER: egui::Color32 = egui::Color32::from_rgb(38, 42, 50);    // #262A32
const COL_TEXT: egui::Color32 = egui::Color32::from_rgb(236, 238, 242);   // #ECEEF2
const COL_MUTED: egui::Color32 = egui::Color32::from_rgb(154, 161, 173);  // #9AA1AD
const COL_ACCENT: egui::Color32 = egui::Color32::from_rgb(122, 162, 247); // #7AA2F7
const COL_ACCENT_SOFT: egui::Color32 = egui::Color32::from_rgb(29, 38, 56);
const COL_OK: egui::Color32 = egui::Color32::from_rgb(142, 208, 162);
const COL_ERR: egui::Color32 = egui::Color32::from_rgb(235, 132, 148);

const CARD_RADIUS: f32 = 16.0;
const CONTROL_RADIUS: f32 = 10.0;
const BTN_MIN_H: f32 = 44.0;

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    Library,
    Transitions,
    General,
}

struct SettingsApp {
    cfg: AppConfig,
    baseline_cfg: AppConfig,
    tab: Tab,
    startup: bool,
    monitors: Vec<String>,
    brand_tex: egui::TextureHandle,
    api_status: String,
    api_ok: Option<bool>,
    api_testing: bool,
    api_rx: Option<Receiver<Result<usize, String>>>,
    cache_status: String,
    accent_status: String,
}

pub fn run_settings_window() {
    let cfg = AppConfig::load();
    let monitors: Vec<String> = enum_monitors()
        .iter()
        .enumerate()
        .map(|(i, m)| format!("Monitor {} ({} × {})", i + 1, m.width(), m.height()))
        .collect();

    let icon_rgba = generate_brand_icon_rgba(64);
    let window_icon = Arc::new(egui::IconData {
        rgba: icon_rgba.clone(),
        width: 64,
        height: 64,
    });

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([880.0, 610.0])
            .with_min_inner_size([760.0, 520.0])
            .with_icon(window_icon)
            .with_title("WallFlow — Settings"),
        ..Default::default()
    };

    let _ = eframe::run_native(
        "WallFlow — Settings",
        native_options,
        Box::new(move |cc| {
            configure_fonts(&cc.egui_ctx);
            apply_calm_theme(&cc.egui_ctx);
            let brand_img = egui::ColorImage::from_rgba_unmultiplied([64, 64], &icon_rgba);
            let brand_tex = cc.egui_ctx.load_texture(
                "wallflow_brand_mark",
                brand_img,
                egui::TextureOptions::LINEAR,
            );
            let baseline_cfg = cfg.clone();
            Ok(Box::new(SettingsApp {
                cfg,
                baseline_cfg,
                tab: Tab::Library,
                startup: is_startup_enabled(),
                monitors,
                brand_tex,
                api_status: String::new(),
                api_ok: None,
                api_testing: false,
                api_rx: None,
                cache_status: String::new(),
                accent_status: String::new(),
            }))
        }),
    );
}

fn configure_fonts(ctx: &egui::Context) {
    let segoe_path = Path::new("C:\\Windows\\Fonts\\segoeui.ttf");
    let semibold_path = Path::new("C:\\Windows\\Fonts\\seguisb.ttf");
    let mut fonts = egui::FontDefinitions::default();
    let mut loaded_any = false;

    if let Ok(bytes) = fs::read(segoe_path) {
        fonts
            .font_data
            .insert("segoe_ui".into(), egui::FontData::from_owned(bytes));
        if let Some(prop) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            prop.insert(0, "segoe_ui".into());
        }
        loaded_any = true;
    }

    let mut sb_list = Vec::new();
    if let Ok(bytes) = fs::read(semibold_path) {
        fonts
            .font_data
            .insert("segoe_ui_semibold".into(), egui::FontData::from_owned(bytes));
        sb_list.push("segoe_ui_semibold".into());
        loaded_any = true;
    }
    if fonts.font_data.contains_key("segoe_ui") {
        sb_list.push("segoe_ui".into());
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
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, COL_ACCENT);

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
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, COL_ACCENT);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, COL_TEXT);
    visuals.widgets.active.rounding = egui::Rounding::same(CONTROL_RADIUS);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 12.0);
    style.spacing.button_padding = egui::vec2(14.0, 10.0);
    style.spacing.interact_size.y = BTN_MIN_H;
    ctx.set_style(style);
}

impl eframe::App for SettingsApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut dirty = false;

        // Poll background Wallhaven API test without blocking UI frames.
        if let Some(ref rx) = self.api_rx {
            match rx.try_recv() {
                Ok(Ok(n)) => {
                    self.api_status = format!("Connected. Found {n} wallpapers.");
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
                    ctx.request_repaint();
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.api_testing = false;
                    self.api_rx = None;
                }
            }
        }

        // Quiet left sidebar (Library, Transitions, General)
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(212.0)
            .frame(
                egui::Frame::none()
                    .fill(COL_BG)
                    .stroke(egui::Stroke::new(1.0_f32, COL_BORDER))
                    .inner_margin(egui::Margin::same(16.0)),
            )
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 11.0;
                    ui.add(
                        egui::Image::new((self.brand_tex.id(), egui::vec2(34.0, 34.0)))
                            .fit_to_exact_size(egui::vec2(34.0, 34.0)),
                    );
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            egui::RichText::new("WallFlow")
                                .family(egui::FontFamily::Name("semibold".into()))
                                .size(21.0)
                                .color(COL_TEXT),
                        );
                        ui.label(
                            egui::RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                                .size(11.5)
                                .color(COL_MUTED),
                        );
                    });
                });
                ui.add_space(18.0);

                let nav_items = [
                    (Tab::Library, "Library"),
                    (Tab::Transitions, "Transitions"),
                    (Tab::General, "General"),
                ];

                for (t, label) in nav_items {
                    let selected = self.tab == t;
                    let fill = if selected {
                        COL_ACCENT_SOFT
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    let stroke = if selected {
                        egui::Stroke::new(1.0_f32, COL_ACCENT)
                    } else {
                        egui::Stroke::NONE
                    };
                    let text_col = if selected { COL_TEXT } else { COL_MUTED };
                    let btn = egui::Button::new(
                        egui::RichText::new(label).size(14.0).color(text_col),
                    )
                    .fill(fill)
                    .stroke(stroke)
                    .rounding(egui::Rounding::same(CONTROL_RADIUS))
                    .min_size(egui::vec2(180.0, BTN_MIN_H));
                    if ui.add(btn).clicked() {
                        self.tab = t;
                    }
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    ui.add_space(2.0);
                    let open_btn = egui::Button::new(
                        egui::RichText::new("Open Picker (Alt+W)")
                            .size(13.5)
                            .color(COL_BG)
                            .strong(),
                    )
                    .fill(COL_ACCENT)
                    .rounding(egui::Rounding::same(CONTROL_RADIUS))
                    .min_size(egui::vec2(180.0, BTN_MIN_H));
                    if ui.add(open_btn).clicked() {
                        self.cfg.save_diff(&mut self.baseline_cfg);
                        spawn_self("--picker");
                    }
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Changes save automatically")
                            .size(11.5)
                            .color(COL_MUTED),
                    );
                });
            });

        // Main scrollable content panel
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(COL_BG)
                    .inner_margin(egui::Margin::same(24.0)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
                    Tab::Library => dirty |= self.ui_library(ui),
                    Tab::Transitions => dirty |= self.ui_transitions(ui),
                    Tab::General => dirty |= self.ui_general(ui),
                });
            });

        if dirty {
            self.cfg.save_diff(&mut self.baseline_cfg);
        }
    }
}

impl SettingsApp {
    fn card_frame() -> egui::Frame {
        egui::Frame::none()
            .fill(COL_SURFACE)
            .stroke(egui::Stroke::new(1.0_f32, COL_BORDER))
            .rounding(egui::Rounding::same(CARD_RADIUS))
            .inner_margin(egui::Margin::same(18.0))
    }

    fn show_card(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
        Self::card_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui);
        });
    }

    fn section_heading(ui: &mut egui::Ui, title: &str, subtitle: &str) {
        ui.label(
            egui::RichText::new(title)
                .size(20.0)
                .strong()
                .color(COL_TEXT),
        );
        ui.label(egui::RichText::new(subtitle).size(13.0).color(COL_MUTED));
        ui.add_space(8.0);
    }

    fn card_label(ui: &mut egui::Ui, title: &str) {
        ui.label(
            egui::RichText::new(title)
                .size(13.0)
                .strong()
                .color(COL_TEXT),
        );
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
    }

    fn choice_chip(ui: &mut egui::Ui, selected: bool, label: &str) -> egui::Response {
        let fill = if selected { COL_ACCENT_SOFT } else { COL_BG };
        let stroke = if selected {
            egui::Stroke::new(1.0_f32, COL_ACCENT)
        } else {
            egui::Stroke::new(1.0_f32, COL_BORDER)
        };
        let color = if selected { COL_TEXT } else { COL_MUTED };
        ui.add(
            egui::Button::new(egui::RichText::new(label).size(13.5).color(color))
                .fill(fill)
                .stroke(stroke)
                .rounding(egui::Rounding::same(CONTROL_RADIUS))
                .min_size(egui::vec2(88.0, BTN_MIN_H)),
        )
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

    fn ui_library(&mut self, ui: &mut egui::Ui) -> bool {
        let mut dirty = false;
        Self::section_heading(
            ui,
            "Library",
            "Choose your wallpaper folders and Wallhaven browse options.",
        );

        // Local wallpapers folder
        Self::show_card(ui, |ui| {
            Self::card_label(ui, "Local folder");
            ui.horizontal(|ui| {
                if Self::text_field(
                    ui,
                    &mut self.cfg.wallpaper_folder,
                    "Select a folder with images...",
                    380.0,
                )
                .changed()
                {
                    dirty = true;
                }
                if Self::action_button(ui, "Browse", 90.0).clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.cfg.wallpaper_folder = p.to_string_lossy().into_owned();
                        dirty = true;
                    }
                }
                if Self::action_button(ui, "Open", 76.0).clicked() {
                    open_in_explorer(&self.cfg.wallpaper_folder);
                }
            });
        });

        // Wallhaven download folder
        Self::show_card(ui, |ui| {
            Self::card_label(ui, "Wallhaven download folder");
            ui.label(
                egui::RichText::new("Downloaded Wallhaven wallpapers are saved to this folder.")
                    .size(12.5)
                    .color(COL_MUTED),
            );
            ui.horizontal(|ui| {
                if Self::text_field(
                    ui,
                    &mut self.cfg.wallhaven_download_folder,
                    "Choose where downloaded wallpapers go...",
                    380.0,
                )
                .changed()
                {
                    dirty = true;
                }
                if Self::action_button(ui, "Browse", 90.0).clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.cfg.wallhaven_download_folder = p.to_string_lossy().into_owned();
                        dirty = true;
                    }
                }
                if Self::action_button(ui, "Open", 76.0).clicked() {
                    open_in_explorer(&self.cfg.wallhaven_download_folder);
                }
            });
        });

        // Wallhaven API key, sorting & categories
        Self::show_card(ui, |ui| {
            Self::card_label(ui, "Wallhaven API key");
            ui.label(
                egui::RichText::new("Optional. Public SFW search works without a key.")
                    .size(12.5)
                    .color(COL_MUTED),
            );
            ui.horizontal(|ui| {
                if Self::text_field(
                    ui,
                    &mut self.cfg.wallhaven_api_key,
                    "Paste API key (optional)",
                    445.0,
                )
                .changed()
                {
                    dirty = true;
                }
                let btn = egui::Button::new(
                    egui::RichText::new(if self.api_testing { "Testing..." } else { "Test API" })
                        .size(13.5)
                        .color(COL_TEXT),
                )
                .fill(COL_BG)
                .stroke(egui::Stroke::new(1.0_f32, COL_BORDER))
                .rounding(egui::Rounding::same(CONTROL_RADIUS))
                .min_size(egui::vec2(106.0, BTN_MIN_H));
                if ui.add_enabled(!self.api_testing, btn).clicked() {
                    self.api_testing = true;
                    self.api_ok = None;
                    self.api_status = "Testing connection...".into();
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

            ui.add_space(6.0);
            Self::card_label(ui, "Sorting");
            ui.horizontal_wrapped(|ui| {
                for (id, label) in [
                    ("toplist", "Toplist"),
                    ("hot", "Hot"),
                    ("views", "Views"),
                    ("random", "Random"),
                ] {
                    if Self::choice_chip(ui, self.cfg.wallhaven_sorting == id, label).clicked() {
                        self.cfg.wallhaven_sorting = id.into();
                        dirty = true;
                    }
                }
            });

            ui.add_space(6.0);
            Self::card_label(ui, "Categories");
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
                if Self::choice_chip(ui, g, "General").clicked() {
                    g = !g;
                    cat_changed = true;
                }
                if Self::choice_chip(ui, a, "Anime").clicked() {
                    a = !a;
                    cat_changed = true;
                }
                if Self::choice_chip(ui, p, "People").clicked() {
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

        dirty
    }

    fn ui_transitions(&mut self, ui: &mut egui::Ui) -> bool {
        let mut dirty = false;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("Transitions")
                        .size(20.0)
                        .strong()
                        .color(COL_TEXT),
                );
                ui.label(
                    egui::RichText::new("Choose how wallpapers change on your desktop.")
                        .size(13.0)
                        .color(COL_MUTED),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let preview = egui::Button::new(
                    egui::RichText::new("Preview")
                        .size(13.5)
                        .strong()
                        .color(COL_BG),
                )
                .fill(COL_ACCENT)
                .rounding(egui::Rounding::same(CONTROL_RADIUS))
                .min_size(egui::vec2(116.0, BTN_MIN_H));
                if ui.add(preview).clicked() {
                    self.cfg.save_diff(&mut self.baseline_cfg);
                    spawn_self("--random");
                }
            });
        });
        ui.add_space(8.0);

        // Effect
        Self::show_card(ui, |ui| {
            Self::card_label(ui, "Effect");
            ui.horizontal_wrapped(|ui| {
                for &tr in TransitionKind::ALL {
                    if Self::choice_chip(ui, self.cfg.transition == tr, tr.name()).clicked() {
                        self.cfg.transition = tr;
                        dirty = true;
                    }
                }
            });
        });

        // Speed (0.4 / 0.65 / 1.0 s)
        Self::show_card(ui, |ui| {
            Self::card_label(ui, "Speed");
            ui.horizontal(|ui| {
                for (secs, label) in [
                    (0.40_f32, "Fast (0.4 s)"),
                    (0.65_f32, "Balanced (0.65 s)"),
                    (1.00_f32, "Calm (1.0 s)"),
                ] {
                    let selected = (self.cfg.duration_secs - secs).abs() < 0.08;
                    if Self::choice_chip(ui, selected, label).clicked() {
                        self.cfg.duration_secs = secs;
                        dirty = true;
                    }
                }
            });
        });

        // Start point & monitor
        Self::show_card(ui, |ui| {
            Self::card_label(ui, "Start point");
            ui.horizontal_wrapped(|ui| {
                for &o in OriginKind::ALL {
                    if Self::choice_chip(ui, self.cfg.origin == o, o.name()).clicked() {
                        self.cfg.origin = o;
                        dirty = true;
                    }
                }
            });

            ui.add_space(8.0);
            Self::card_label(ui, "Monitor");
            ui.horizontal_wrapped(|ui| {
                let all_lbl = format!("All Monitors ({})", self.monitors.len().max(1));
                if Self::choice_chip(ui, self.cfg.target_monitor < 0, &all_lbl).clicked() {
                    self.cfg.target_monitor = -1;
                    dirty = true;
                }
                for (i, label) in self.monitors.iter().enumerate() {
                    if Self::choice_chip(ui, self.cfg.target_monitor == i as i32, label).clicked() {
                        self.cfg.target_monitor = i as i32;
                        dirty = true;
                    }
                }
            });
        });

        dirty
    }

    fn ui_general(&mut self, ui: &mut egui::Ui) -> bool {
        let mut dirty = false;
        Self::section_heading(
            ui,
            "General",
            "Picker appearance, startup behavior, automation, and cache.",
        );

        // Picker style, card edges & backdrop
        Self::show_card(ui, |ui| {
            Self::card_label(ui, "Picker layout");
            ui.horizontal(|ui| {
                for &st in PickerStyle::ALL {
                    if Self::choice_chip(ui, self.cfg.picker_style == st, st.name()).clicked() {
                        self.cfg.picker_style = st;
                        dirty = true;
                    }
                }
            });
            ui.add_space(6.0);
            Self::card_label(ui, "Card edges");
            ui.horizontal(|ui| {
                for &edge in CardEdges::ALL {
                    if Self::choice_chip(ui, self.cfg.card_edges == edge, edge.name()).clicked() {
                        self.cfg.card_edges = edge;
                        dirty = true;
                    }
                }
            });
            ui.add_space(6.0);
            Self::card_label(ui, "Backdrop");
            ui.horizontal(|ui| {
                for &bm in BackdropMode::ALL {
                    if Self::choice_chip(ui, self.cfg.backdrop_mode == bm, bm.name()).clicked() {
                        self.cfg.backdrop_mode = bm;
                        self.cfg.background_blur = bm == BackdropMode::Blurred;
                        dirty = true;
                    }
                }
            });
            ui.label(
                egui::RichText::new("Press B inside the picker to cycle Transparent, Blurred, or Wallpaper.")
                    .size(12.0)
                    .color(COL_MUTED),
            );
            ui.add_space(4.0);
            if ui
                .checkbox(
                    &mut self.cfg.dynamic_accent,
                    "Match selected card border to wallpaper color (Framed mode)",
                )
                .changed()
            {
                dirty = true;
            }
        });

        // Startup & auto-switch
        Self::show_card(ui, |ui| {
            Self::card_label(ui, "Startup & auto-switch");
            if ui
                .checkbox(
                    &mut self.cfg.instant_mode,
                    "Instant mode (keep GPU warm for 5 min for instant opens)",
                )
                .changed()
            {
                dirty = true;
                if !self.cfg.instant_mode {
                    crate::daemon::shutdown_gpu_helper();
                }
            }
            if ui
                .checkbox(
                    &mut self.cfg.reduce_motion,
                    "Reduce motion (short fades instead of zooms and glides)",
                )
                .changed()
            {
                dirty = true;
            }
            if ui
                .checkbox(&mut self.startup, "Start silently in the tray with Windows")
                .changed()
            {
                set_startup_enabled(self.startup);
            }
            if ui
                .checkbox(
                    &mut self.cfg.pause_when_fullscreen,
                    "Pause auto-switch while an app is fullscreen",
                )
                .changed()
            {
                dirty = true;
            }
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new("Change wallpaper automatically")
                    .size(12.5)
                    .color(COL_MUTED),
            );
            ui.horizontal_wrapped(|ui| {
                for (m, lbl) in [
                    (0, "Off"),
                    (5, "5 min"),
                    (15, "15 min"),
                    (30, "30 min"),
                    (60, "1 hr"),
                    (180, "3 hr"),
                ] {
                    if Self::choice_chip(ui, self.cfg.auto_switch_minutes == m, lbl).clicked() {
                        self.cfg.auto_switch_minutes = m;
                        dirty = true;
                    }
                }
            });
        });

        // Creative Features (each toggleable)
        Self::show_card(ui, |ui| {
            Self::card_label(ui, "Picker features");
            if ui
                .checkbox(
                    &mut self.cfg.feature_peek,
                    "Peek (hold Space to preview selected wallpaper full screen)",
                )
                .changed()
            {
                dirty = true;
            }
            if ui
                .checkbox(
                    &mut self.cfg.feature_undo,
                    "Undo (press Z in picker to restore the previous wallpaper)",
                )
                .changed()
            {
                dirty = true;
            }
            if ui
                .checkbox(
                    &mut self.cfg.feature_monitor_throw,
                    "Monitor throw (press 1 or 2 to send wallpaper to that monitor only)",
                )
                .changed()
            {
                dirty = true;
            }
            if ui
                .checkbox(
                    &mut self.cfg.feature_color_mood,
                    "Color mood (minimal color dots to filter wallpapers by dominant tone)",
                )
                .changed()
            {
                dirty = true;
            }
            if ui
                .checkbox(
                    &mut self.cfg.feature_surprise_me,
                    "Surprise me (press R to spin to a random wallpaper)",
                )
                .changed()
            {
                dirty = true;
            }
            if ui
                .checkbox(
                    &mut self.cfg.feature_accent_sync,
                    "Accent sync (match Windows accent color to applied wallpaper)",
                )
                .changed()
            {
                dirty = true;
                if !self.cfg.feature_accent_sync {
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
                        self.accent_status = "Original Windows accent restored.".into();
                    }
                } else {
                    self.accent_status.clear();
                }
            }
            if self.cfg.saved_windows_accent.is_some() {
                ui.add_space(4.0);
                if Self::action_button(ui, "Restore Windows accent", 190.0).clicked() {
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
                        self.accent_status = "Original Windows accent restored.".into();
                    }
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

        // Day / Night folders
        Self::show_card(ui, |ui| {
            Self::card_label(ui, "Day and night folders");
            if ui
                .checkbox(
                    &mut self.cfg.use_day_night_folders,
                    "Use different folders for daytime (6 AM – 6 PM) and nighttime",
                )
                .changed()
            {
                dirty = true;
            }
            if self.cfg.use_day_night_folders {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_sized([52.0, BTN_MIN_H], egui::Label::new("Day"));
                    if Self::text_field(ui, &mut self.cfg.day_folder, "Daytime folder...", 390.0)
                        .changed()
                    {
                        dirty = true;
                    }
                    if Self::action_button(ui, "Browse", 90.0).clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_folder() {
                            self.cfg.day_folder = p.to_string_lossy().into_owned();
                            dirty = true;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.add_sized([52.0, BTN_MIN_H], egui::Label::new("Night"));
                    if Self::text_field(
                        ui,
                        &mut self.cfg.night_folder,
                        "Nighttime folder...",
                        390.0,
                    )
                    .changed()
                    {
                        dirty = true;
                    }
                    if Self::action_button(ui, "Browse", 90.0).clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_folder() {
                            self.cfg.night_folder = p.to_string_lossy().into_owned();
                            dirty = true;
                        }
                    }
                });
            }
        });

        // Cache & config
        Self::show_card(ui, |ui| {
            Self::card_label(ui, "Cache and files");
            ui.horizontal(|ui| {
                if Self::action_button(ui, "Clear thumbnail cache", 180.0).clicked() {
                    let dir = AppConfig::cache_dir().join("ThumbCache");
                    let _ = fs::remove_dir_all(&dir);
                    self.cache_status = "Thumbnail cache cleared.".into();
                }
                if Self::action_button(ui, "Open config.json", 150.0).clicked() {
                    self.cfg.save_diff(&mut self.baseline_cfg);
                    let _ = Command::new("cmd")
                        .args(["/C", "start", "", &AppConfig::config_path().to_string_lossy()])
                        .spawn();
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

        dirty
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
