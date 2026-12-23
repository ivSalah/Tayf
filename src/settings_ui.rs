use crate::config::{AppConfig, EasingKind, OriginKind, PickerStyle, TransitionKind};
use crate::daemon::spawn_self;
use crate::wallhaven::search_wallhaven;
use crate::win_util::{enum_monitors, is_startup_enabled, set_startup_enabled};
use eframe::egui;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    Transitions,
    PickerStyle,
    Wallhaven,
    Automation,
    System,
}

struct SettingsApp {
    cfg: AppConfig,
    baseline_cfg: AppConfig,
    tab: Tab,
    startup: bool,
    monitors: Vec<String>,
    api_status: String,
    api_testing: bool,
    api_rx: Option<Receiver<Result<usize, String>>>,
    cache_status: String,
}

pub fn run_settings_window() {
    let cfg = AppConfig::load();
    let monitors: Vec<String> = enum_monitors()
        .iter()
        .enumerate()
        .map(|(i, m)| format!("Monitor {} ({}×{})", i + 1, m.width(), m.height()))
        .collect();

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([880.0, 610.0])
            .with_min_inner_size([740.0, 520.0])
            .with_title("WallFlow Studio — Settings"),
        ..Default::default()
    };

    let _ = eframe::run_native(
        "WallFlow Studio",
        native_options,
        Box::new(move |cc| {
            apply_obsidian_theme(&cc.egui_ctx);
            let baseline_cfg = cfg.clone();
            Ok(Box::new(SettingsApp {
                cfg,
                baseline_cfg,
                tab: Tab::Wallhaven,
                startup: is_startup_enabled(),
                monitors,
                api_status: String::new(),
                api_testing: false,
                api_rx: None,
                cache_status: String::new(),
            }))
        }),
    );
}

fn apply_obsidian_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = egui::Color32::from_rgb(13, 14, 23);
    visuals.panel_fill = egui::Color32::from_rgb(13, 14, 23);
    visuals.extreme_bg_color = egui::Color32::from_rgb(9, 10, 17);
    visuals.faint_bg_color = egui::Color32::from_rgb(20, 22, 34);
    visuals.selection.bg_fill = egui::Color32::from_rgb(137, 180, 250);
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(10, 11, 18));
    visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(22, 24, 38);
    visuals.widgets.noninteractive.fg_stroke.color = egui::Color32::from_rgb(205, 214, 244);
    visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(28, 31, 48);
    visuals.widgets.inactive.rounding = egui::Rounding::same(8.0);
    visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(44, 49, 74);
    visuals.widgets.hovered.rounding = egui::Rounding::same(8.0);
    visuals.widgets.active.bg_fill = egui::Color32::from_rgb(137, 180, 250);
    visuals.widgets.active.rounding = egui::Rounding::same(8.0);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 9.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    ctx.set_style(style);
}

impl eframe::App for SettingsApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut dirty = false;

        // Poll background Wallhaven API test without blocking the UI thread.
        if let Some(ref rx) = self.api_rx {
            match rx.try_recv() {
                Ok(Ok(n)) => {
                    self.api_status = format!("Connected. Fetched {n} wallpapers.");
                    self.api_testing = false;
                    self.api_rx = None;
                }
                Ok(Err(e)) => {
                    self.api_status = format!("Error: {e}");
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

        // Sleek Left Sidebar
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(205.0)
            .frame(
                egui::Frame::none()
                    .fill(egui::Color32::from_rgb(10, 11, 18))
                    .inner_margin(egui::Margin::same(14.0)),
            )
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("WALLFLOW")
                            .strong()
                            .size(17.0)
                            .color(egui::Color32::from_rgb(137, 180, 250)),
                    );
                    ui.label(
                        egui::RichText::new("v3.0")
                            .size(11.0)
                            .color(egui::Color32::from_rgb(203, 166, 247)),
                    );
                });
                ui.label(
                    egui::RichText::new("Rust · DX11 · DirectComposition")
                        .size(10.5)
                        .color(egui::Color32::from_rgb(130, 138, 168)),
                );
                ui.add_space(16.0);

                let nav_items = [
                    (Tab::Wallhaven, "🌐  Wallhaven & Folders"),
                    (Tab::Transitions, "✨  18 GPU Shaders"),
                    (Tab::PickerStyle, "🎨  15 Picker Styles"),
                    (Tab::Automation, "⏱  Smart Automation"),
                    (Tab::System, "⚙  System & RAM"),
                ];

                for (t, label) in nav_items {
                    let selected = self.tab == t;
                    let btn = egui::Button::new(
                        egui::RichText::new(label).size(13.0).color(if selected {
                            egui::Color32::from_rgb(10, 11, 18)
                        } else {
                            egui::Color32::from_rgb(205, 214, 244)
                        }),
                    )
                    .fill(if selected {
                        egui::Color32::from_rgb(137, 180, 250)
                    } else {
                        egui::Color32::TRANSPARENT
                    })
                    .min_size(egui::vec2(176.0, 34.0));
                    if ui.add(btn).clicked() {
                        self.tab = t;
                    }
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    ui.add_space(4.0);
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("▶  Open Picker (Alt+W)")
                                    .strong()
                                    .color(egui::Color32::from_rgb(10, 11, 18)),
                            )
                            .fill(egui::Color32::from_rgb(203, 166, 247))
                            .min_size(egui::vec2(176.0, 34.0)),
                        )
                        .clicked()
                    {
                        self.cfg.save_diff(&mut self.baseline_cfg);
                        spawn_self("--picker");
                    }
                });
            });

        // Main Scrollable Content
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(egui::Color32::from_rgb(15, 17, 27))
                    .inner_margin(egui::Margin::same(22.0)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
                    Tab::Wallhaven => dirty |= self.ui_wallhaven(ui),
                    Tab::Transitions => dirty |= self.ui_transitions(ui),
                    Tab::PickerStyle => dirty |= self.ui_picker(ui),
                    Tab::Automation => dirty |= self.ui_automation(ui),
                    Tab::System => dirty |= self.ui_system(ui),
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
            .fill(egui::Color32::from_rgb(22, 25, 39))
            .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(44, 49, 72)))
            .rounding(egui::Rounding::same(12.0))
            .inner_margin(egui::Margin::same(15.0))
    }

    fn section_title(ui: &mut egui::Ui, title: &str) {
        ui.label(
            egui::RichText::new(title)
                .size(11.0)
                .strong()
                .color(egui::Color32::from_rgb(137, 180, 250)),
        );
        ui.add_space(4.0);
    }

    fn ui_wallhaven(&mut self, ui: &mut egui::Ui) -> bool {
        let mut dirty = false;
        ui.heading("Wallhaven API & Folders");
        ui.label("Choose your local folder, custom Wallhaven save path, and optional API key.");
        ui.add_space(8.0);

        // Local Folder
        Self::card_frame().show(ui, |ui| {
            Self::section_title(ui, "LOCAL WALLPAPERS FOLDER");
            ui.horizontal(|ui| {
                if ui
                    .add(egui::TextEdit::singleline(&mut self.cfg.wallpaper_folder).desired_width(410.0))
                    .changed()
                {
                    dirty = true;
                }
                if ui.button("📁 Browse").clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.cfg.wallpaper_folder = p.to_string_lossy().into_owned();
                        dirty = true;
                    }
                }
                if ui.button("Open").clicked() {
                    open_in_explorer(&self.cfg.wallpaper_folder);
                }
            });
        });

        // Wallhaven Download Path (User's Choice!)
        Self::card_frame().show(ui, |ui| {
            Self::section_title(ui, "WALLHAVEN DOWNLOAD SAVE PATH (YOUR CHOICE)");
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.cfg.wallhaven_download_folder)
                            .desired_width(410.0),
                    )
                    .changed()
                {
                    dirty = true;
                }
                if ui.button("📁 Choose Path").clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.cfg.wallhaven_download_folder = p.to_string_lossy().into_owned();
                        dirty = true;
                    }
                }
                if ui.button("Open").clicked() {
                    open_in_explorer(&self.cfg.wallhaven_download_folder);
                }
            });
        });

        // Wallhaven API Key + Categories + Sort
        Self::card_frame().show(ui, |ui| {
            Self::section_title(ui, "WALLHAVEN API KEY (OPTIONAL)");
            ui.label(
                egui::RichText::new("Public SFW works with no key. Paste your wallhaven.cc API key for higher limits & purity options.")
                    .size(11.5)
                    .color(egui::Color32::from_rgb(150, 158, 186)),
            );
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.cfg.wallhaven_api_key)
                            .hint_text("Paste your Wallhaven API key here...")
                            .desired_width(440.0),
                    )
                    .changed()
                {
                    dirty = true;
                }
                let test_btn = ui.add_enabled(
                    !self.api_testing,
                    egui::Button::new(if self.api_testing { "Testing..." } else { "Test API" }),
                );
                if test_btn.clicked() {
                    self.api_testing = true;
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
                let col = if self.api_status.starts_with("Connected") {
                    egui::Color32::from_rgb(166, 227, 161)
                } else if self.api_status.starts_with("Error") {
                    egui::Color32::from_rgb(243, 139, 168)
                } else {
                    egui::Color32::from_rgb(154, 161, 173)
                };
                ui.label(egui::RichText::new(&self.api_status).color(col));
            }

            ui.add_space(6.0);
            Self::section_title(ui, "DEFAULT SORTING");
            ui.horizontal_wrapped(|ui| {
                for s in ["toplist", "hot", "views", "random"] {
                    if ui.selectable_label(self.cfg.wallhaven_sorting == s, s).clicked() {
                        self.cfg.wallhaven_sorting = s.into();
                        dirty = true;
                    }
                }
            });

            ui.add_space(4.0);
            Self::section_title(ui, "CATEGORIES");
            let chars: Vec<char> = if self.cfg.wallhaven_categories.len() == 3 {
                self.cfg.wallhaven_categories.chars().collect()
            } else {
                vec!['1', '1', '1']
            };
            let mut g = chars[0] == '1';
            let mut a = chars[1] == '1';
            let mut p = chars[2] == '1';
            ui.horizontal(|ui| {
                if ui.checkbox(&mut g, "General").changed() { dirty = true; }
                if ui.checkbox(&mut a, "Anime").changed() { dirty = true; }
                if ui.checkbox(&mut p, "People").changed() { dirty = true; }
            });
            if dirty {
                if !g && !a && !p { g = true; a = true; p = true; }
                self.cfg.wallhaven_categories = format!(
                    "{}{}{}",
                    if g { '1' } else { '0' },
                    if a { '1' } else { '0' },
                    if p { '1' } else { '0' }
                );
            }
        });

        dirty
    }

    fn ui_transitions(&mut self, ui: &mut egui::Ui) -> bool {
        let mut dirty = false;
        ui.horizontal(|ui| {
            ui.heading("18 Direct3D 11 HLSL GPU Shaders");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("▶ Test Transition Now").clicked() {
                    self.cfg.save_diff(&mut self.baseline_cfg);
                    spawn_self("--random");
                }
            });
        });
        ui.add_space(6.0);

        Self::card_frame().show(ui, |ui| {
            Self::section_title(ui, "TRANSITION SHADER (press T in Picker)");
            ui.horizontal_wrapped(|ui| {
                for &tr in TransitionKind::ALL {
                    if ui.selectable_label(self.cfg.transition == tr, tr.name()).clicked() {
                        self.cfg.transition = tr;
                        dirty = true;
                    }
                }
            });
        });

        Self::card_frame().show(ui, |ui| {
            Self::section_title(ui, "SHADER TUNING & ANTI-FLASH");
            if ui
                .add(egui::Slider::new(&mut self.cfg.duration_secs, 0.20..=1.80).text("Duration (s)"))
                .changed()
            {
                dirty = true;
            }
            if ui
                .add(egui::Slider::new(&mut self.cfg.feather, 0.01..=0.16).text("Edge Softness (Feather)"))
                .changed()
            {
                dirty = true;
            }
            if ui
                .add(egui::Slider::new(&mut self.cfg.intensity, 0.3..=1.8).text("Effect Intensity"))
                .changed()
            {
                dirty = true;
            }
            if ui
                .add(egui::Slider::new(&mut self.cfg.flash_hold_ms, 400..=2200).text("Anti-Flash Hold (ms)"))
                .changed()
            {
                dirty = true;
            }
        });

        Self::card_frame().show(ui, |ui| {
            Self::section_title(ui, "EASING CURVE");
            ui.horizontal_wrapped(|ui| {
                for &e in EasingKind::ALL {
                    if ui.selectable_label(self.cfg.easing == e, e.name()).clicked() {
                        self.cfg.easing = e;
                        dirty = true;
                    }
                }
            });
            ui.add_space(4.0);
            Self::section_title(ui, "ORIGIN POINT");
            ui.horizontal_wrapped(|ui| {
                for &o in OriginKind::ALL {
                    if ui.selectable_label(self.cfg.origin == o, o.name()).clicked() {
                        self.cfg.origin = o;
                        dirty = true;
                    }
                }
            });
            ui.add_space(4.0);
            Self::section_title(ui, "TARGET MONITOR");
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(self.cfg.target_monitor < 0, format!("All Monitors ({})", self.monitors.len()))
                    .clicked()
                {
                    self.cfg.target_monitor = -1;
                    dirty = true;
                }
                for (i, label) in self.monitors.iter().enumerate() {
                    if ui.selectable_label(self.cfg.target_monitor == i as i32, label).clicked() {
                        self.cfg.target_monitor = i as i32;
                        dirty = true;
                    }
                }
            });
        });

        dirty
    }

    fn ui_picker(&mut self, ui: &mut egui::Ui) -> bool {
        let mut dirty = false;
        ui.heading("15 Floating Hyprland Picker Styles (144Hz DirectComposition)");
        ui.add_space(6.0);

        Self::card_frame().show(ui, |ui| {
            Self::section_title(ui, "NORMAL STYLES (press S in Picker — Pure Undimmed Desktop)");
            ui.horizontal_wrapped(|ui| {
                for &st in PickerStyle::NORMAL {
                    if ui.selectable_label(self.cfg.picker_style == st, st.name()).clicked() {
                        self.cfg.picker_style = st;
                        dirty = true;
                    }
                }
            });
            ui.add_space(6.0);
            Self::section_title(ui, "FULL-SCREEN STYLES (press H in Picker — Radial Fan, Tunnel, Hex...)");
            ui.horizontal_wrapped(|ui| {
                for &st in PickerStyle::FULLSCREEN {
                    if ui.selectable_label(self.cfg.picker_style == st, st.name()).clicked() {
                        self.cfg.picker_style = st;
                        dirty = true;
                    }
                }
            });
        });

        Self::card_frame().show(ui, |ui| {
            Self::section_title(ui, "APPEARANCE");
            if ui
                .checkbox(&mut self.cfg.dynamic_accent, "Dynamic Wallpaper Accent Aura (Matugen/Pywal live glow)")
                .changed()
            {
                dirty = true;
            }
            if ui
                .add(egui::Slider::new(&mut self.cfg.dim_opacity, 0.05..=0.75).text("Backdrop Dimness"))
                .changed()
            {
                dirty = true;
            }
        });

        dirty
    }

    fn ui_automation(&mut self, ui: &mut egui::Ui) -> bool {
        let mut dirty = false;
        ui.heading("Smart Automation");
        ui.label("Runs inside the tiny <10MB background daemon with 0.0% idle CPU.");
        ui.add_space(6.0);

        Self::card_frame().show(ui, |ui| {
            Self::section_title(ui, "AUTO-SWITCH INTERVAL");
            ui.horizontal_wrapped(|ui| {
                for (m, lbl) in [(0, "Off"), (5, "5 min"), (15, "15 min"), (30, "30 min"), (60, "1 hr"), (180, "3 hr")] {
                    if ui.selectable_label(self.cfg.auto_switch_minutes == m, lbl).clicked() {
                        self.cfg.auto_switch_minutes = m;
                        dirty = true;
                    }
                }
            });
            ui.add_space(6.0);
            if ui
                .checkbox(&mut self.cfg.pause_when_fullscreen, "Pause automatically during fullscreen games or movies")
                .changed()
            {
                dirty = true;
            }
        });

        Self::card_frame().show(ui, |ui| {
            Self::section_title(ui, "DAY / NIGHT FOLDERS");
            if ui
                .checkbox(&mut self.cfg.use_day_night_folders, "Separate Daytime (6AM–6PM) & Nighttime (6PM–6AM) folders")
                .changed()
            {
                dirty = true;
            }
            ui.horizontal(|ui| {
                ui.label("☀ Day:  ");
                if ui.add(egui::TextEdit::singleline(&mut self.cfg.day_folder).desired_width(380.0)).changed() {
                    dirty = true;
                }
                if ui.button("Browse").clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.cfg.day_folder = p.to_string_lossy().into_owned();
                        dirty = true;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("☾ Night:");
                if ui.add(egui::TextEdit::singleline(&mut self.cfg.night_folder).desired_width(380.0)).changed() {
                    dirty = true;
                }
                if ui.button("Browse").clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.cfg.night_folder = p.to_string_lossy().into_owned();
                        dirty = true;
                    }
                }
            });
        });

        dirty
    }

    fn ui_system(&mut self, ui: &mut egui::Ui) -> bool {
        ui.heading("System & Memory");
        ui.add_space(6.0);

        Self::card_frame().show(ui, |ui| {
            Self::section_title(ui, "STARTUP & ARCHITECTURE");
            if ui.checkbox(&mut self.startup, "Launch WallFlow automatically with Windows").changed() {
                set_startup_enabled(self.startup);
            }
            ui.add_space(6.0);
            ui.label("• Background Tray Daemon: pure native Win32 Rust (~5–8 MB RAM, 0.0% idle CPU)");
            ui.label("• Floating Picker & Transitions: Direct3D 11 + DirectComposition (144Hz–240Hz GPU)");
            ui.label("• GPU & egui memory is 100% freed back to Windows immediately when Picker/Settings close!");
        });

        Self::card_frame().show(ui, |ui| {
            Self::section_title(ui, "SHORTCUTS (Works in English & Arabic Keyboards)");
            ui.monospace("Alt + W             Toggle Floating Picker (Zero-Latency)\nAlt + Shift + W     Instant Random Wallpaper\nWheel / Drag / A D  144Hz Spring-Momentum Scroll\nS / Shift+S         Normal Styles (Orbit, Cards, Slant, Coverflow, Liquid...)\nH / Shift+H         Full-Screen Styles (Radial Fan, Tunnel, Hex, Spiral, Fisheye)\nT / Shift+T         Cycle GPU Shader (18 shaders)\nW                   Switch Local <-> Wallhaven\nV / Q               Star Favorite / Favorites Only\n/                   Instant Search\nC                   Open Settings Studio");
        });

        Self::card_frame().show(ui, |ui| {
            Self::section_title(ui, "CACHE & CONFIG");
            ui.horizontal(|ui| {
                if ui.button("🧹 Clear Thumbnail Cache").clicked() {
                    let dir = AppConfig::cache_dir().join("ThumbCache");
                    let _ = fs::remove_dir_all(&dir);
                    self.cache_status = "✓ Thumbnail cache cleared.".into();
                }
                if ui.button("📄 Open config.json").clicked() {
                    self.cfg.save_diff(&mut self.baseline_cfg);
                    let _ = Command::new("cmd")
                        .args(["/C", "start", "", &AppConfig::config_path().to_string_lossy()])
                        .spawn();
                }
            });
            if !self.cache_status.is_empty() {
                ui.label(&self.cache_status);
            }
        });

        false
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
