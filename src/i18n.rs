use crate::config::{
    AccentPreset, AppLanguage, BackdropMode, CardEdges, ClockAlign, ClockColorMode, ClockLanguage,
    ClockMonitorMode, ClockPreset, HyperglassMaterial, OriginKind, PickerStyle, SettingsTheme,
    TransitionKind, WeMonitorMode,
};

/// Zero-allocation bilingual text selector for native DirectWrite (Picker) & Win32 (Tray),
/// which already perform native Windows Arabic shaping and BiDi ordering.
#[inline]
pub fn tr(lang: AppLanguage, en: &'static str, ar: &'static str) -> &'static str {
    match lang {
        AppLanguage::English => en,
        AppLanguage::Arabic => ar,
    }
}

/// Bilingual text selector for `egui` (Settings Studio).
/// Always shapes any string that contains Arabic letters (even in English mode, e.g. the
/// brand subtitle `"طيف"` or `"Language / اللغة"`), so raw disconnected Arabic NEVER renders.
pub fn ui_tr(lang: AppLanguage, en: &str, ar: &str) -> String {
    let raw = match lang {
        AppLanguage::English => en,
        AppLanguage::Arabic => ar,
    };
    shape_ar_for_egui(raw)
}

/// Bilingual text selector for multi-line `egui` descriptions.
/// In Arabic mode, wraps text *logically by words* to `max_chars` BEFORE visual RTL reversal,
/// preventing `egui`'s LTR word-wrapper from putting the end of an Arabic sentence on line 1
/// and the beginning on line 2.
pub fn ui_tr_wrap(lang: AppLanguage, en: &str, ar: &str, max_chars: usize) -> String {
    match lang {
        AppLanguage::English => shape_ar_for_egui(en),
        AppLanguage::Arabic => {
            let wrapped = wrap_logical_lines(ar, max_chars);
            shape_ar_for_egui(&wrapped)
        }
    }
}

pub fn transition_label(lang: AppLanguage, kind: TransitionKind) -> &'static str {
    match kind {
        TransitionKind::Expand => tr(lang, "Expand", "تمدد"),
        TransitionKind::Ripple => tr(lang, "Ripple", "تموج"),
        TransitionKind::Circle => tr(lang, "Circle", "دائرة"),
        TransitionKind::Wave => tr(lang, "Wave", "موجة"),
        TransitionKind::Diagonal => tr(lang, "Diagonal", "قطري"),
        TransitionKind::Zoom => tr(lang, "Zoom", "تكبير"),
        TransitionKind::Burn => tr(lang, "Burn", "احتراق"),
        TransitionKind::Random => tr(lang, "Random", "عشوائي"),
    }
}

pub fn style_label(lang: AppLanguage, style: PickerStyle) -> &'static str {
    match style {
        PickerStyle::Coverflow => tr(lang, "Coverflow", "كفر فلو"),
        PickerStyle::Cards => tr(lang, "Cards", "بطاقات"),
        PickerStyle::Orbit => tr(lang, "Orbit", "مدار"),
        PickerStyle::Accordion => tr(lang, "Accordion", "أكورديون"),
        PickerStyle::FilmRoll => tr(lang, "Film Roll", "شريط فيلم"),
        PickerStyle::RadialFan => tr(lang, "Radial Fan", "مروحة"),
    }
}

pub fn origin_label(lang: AppLanguage, origin: OriginKind) -> &'static str {
    let ar = match origin {
        OriginKind::Cursor => "المؤشر",
        OriginKind::Center => "المنتصف",
        OriginKind::TopLeft => "أعلى اليسار",
        OriginKind::BottomRight => "أسفل اليمين",
        OriginKind::RandomCorner => "زاوية عشوائية",
    };
    tr(lang, origin.name(), ar)
}

pub fn card_edges_label(lang: AppLanguage, edges: CardEdges) -> &'static str {
    let ar = match edges {
        CardEdges::Clean => "نظيف",
        CardEdges::Framed => "بإطار",
    };
    tr(lang, edges.name(), ar)
}

pub fn backdrop_label(lang: AppLanguage, mode: BackdropMode) -> &'static str {
    let ar = match mode {
        BackdropMode::Transparent => "شفاف",
        BackdropMode::Blurred => "مضبب",
        BackdropMode::Wallpaper => "الخلفية",
    };
    tr(lang, mode.name(), ar)
}

pub fn we_monitor_mode_label(lang: AppLanguage, mode: WeMonitorMode) -> &'static str {
    let ar = match mode {
        WeMonitorMode::All => "كل الشاشات",
        WeMonitorMode::FollowGlobal => "حسب إعداد الشاشة",
        WeMonitorMode::ActiveMonitor => "الشاشة النشطة",
        WeMonitorMode::PrimaryOnly => "الشاشة الرئيسية",
    };
    tr(lang, mode.name(), ar)
}

pub fn settings_theme_label(lang: AppLanguage, theme: SettingsTheme) -> &'static str {
    let ar = match theme {
        SettingsTheme::Dark => "داكن",
        SettingsTheme::OledDark => "أوليد أسود",
        SettingsTheme::Light => "فاتح",
        SettingsTheme::Hyperglass => "هايبر جلاس",
    };
    tr(lang, theme.name(), ar)
}

pub fn accent_preset_label(lang: AppLanguage, preset: AccentPreset) -> &'static str {
    let ar = match preset {
        AccentPreset::SpectralIndigo => "نيلي طيفي",
        AccentPreset::AuroraTeal => "شفق فيروزي",
        AccentPreset::VioletPrism => "بنفسجي",
        AccentPreset::RoseSunset => "وردي غروب",
        AccentPreset::EmeraldGlow => "زمردي",
    };
    tr(lang, preset.name(), ar)
}

pub fn hyperglass_material_label(lang: AppLanguage, mat: HyperglassMaterial) -> &'static str {
    let ar = match mat {
        HyperglassMaterial::Acrylic => "أكريليك حي",
        HyperglassMaterial::MicaAlt => "ميكا عميق",
        HyperglassMaterial::ClearGlass => "زجاج صافي",
    };
    tr(lang, mat.name(), ar)
}

pub fn clock_preset_label(lang: AppLanguage, preset: ClockPreset) -> &'static str {
    let ar = match preset {
        ClockPreset::MondClassic => "موند كلاسيك",
        ClockPreset::Editorial => "تحريري أنيق",
        ClockPreset::GlassPill => "كبسولة زجاجية",
        ClockPreset::StackedBold => "عريض متدرج",
        ClockPreset::MinimalLine => "خط بسيط",
    };
    tr(lang, preset.name(), ar)
}

pub fn clock_align_label(lang: AppLanguage, align: ClockAlign) -> &'static str {
    let ar = match align {
        ClockAlign::Left => "يسار",
        ClockAlign::Center => "وسط",
        ClockAlign::Right => "يمين",
    };
    tr(lang, align.name(), ar)
}

pub fn clock_monitor_mode_label(lang: AppLanguage, mode: ClockMonitorMode) -> &'static str {
    let ar = match mode {
        ClockMonitorMode::All => "كل الشاشات",
        ClockMonitorMode::Primary => "الشاشة الرئيسية",
        ClockMonitorMode::Specific => "شاشة محددة",
    };
    tr(lang, mode.name(), ar)
}

pub fn clock_color_mode_label(lang: AppLanguage, mode: ClockColorMode) -> &'static str {
    let ar = match mode {
        ClockColorMode::AdaptiveAccent => "لون الخلفية",
        ClockColorMode::PureWhite => "أبيض نقي",
        ClockColorMode::WarmIvory => "عاجي دافئ",
        ClockColorMode::Custom => "لون مخصص",
    };
    tr(lang, mode.name(), ar)
}

pub fn clock_lang_label(lang: AppLanguage, cl: ClockLanguage) -> &'static str {
    let ar = match cl {
        ClockLanguage::FollowApp => "حسب التطبيق",
        ClockLanguage::English => "إنجليزي",
        ClockLanguage::Arabic => "عربي",
    };
    tr(lang, cl.name(), ar)
}

pub fn wh_sort_label(lang: AppLanguage, sort: &str) -> &'static str {
    match sort {
        "toplist" => tr(lang, "Toplist", "الأعلى تقييما"),
        "hot" => tr(lang, "Hot", "الأكثر رواجا"),
        "views" => tr(lang, "Views", "المشاهدات"),
        "random" => tr(lang, "Random", "عشوائي"),
        _ => tr(lang, "Toplist", "الأعلى تقييما"),
    }
}

/// Word-wraps logical text into `\n`-separated lines so each line can be visually RTL-ordered
/// independently without `egui` wrapping line 1 / line 2 in inverted order.
pub fn wrap_logical_lines(input: &str, max_chars: usize) -> String {
    let limit = max_chars.max(16);
    let mut out_lines = Vec::new();
    for para in input.split('\n') {
        let mut cur = String::new();
        let mut cur_len = 0usize;
        for word in para.split_whitespace() {
            let w_len = word.chars().count();
            if cur_len > 0 && cur_len + 1 + w_len > limit {
                out_lines.push(std::mem::take(&mut cur));
                cur_len = 0;
            }
            if cur_len > 0 {
                cur.push(' ');
                cur_len += 1;
            }
            cur.push_str(word);
            cur_len += w_len;
        }
        out_lines.push(cur);
    }
    out_lines.join("\n")
}

// ---- Arabic Contextual Shaping (Presentation Forms-B) + BiDi for egui ----

struct ArForms {
    iso: char,
    fin: char,
    ini: Option<char>,
    med: Option<char>,
}

fn ar_forms(c: char) -> Option<ArForms> {
    Some(match c {
        '\u{0621}' => ArForms { iso: '\u{FE80}', fin: '\u{FE80}', ini: None, med: None }, // ء
        '\u{0622}' => ArForms { iso: '\u{FE81}', fin: '\u{FE82}', ini: None, med: None }, // آ
        '\u{0623}' => ArForms { iso: '\u{FE83}', fin: '\u{FE84}', ini: None, med: None }, // أ
        '\u{0624}' => ArForms { iso: '\u{FE85}', fin: '\u{FE86}', ini: None, med: None }, // ؤ
        '\u{0625}' => ArForms { iso: '\u{FE87}', fin: '\u{FE88}', ini: None, med: None }, // إ
        '\u{0626}' => ArForms { iso: '\u{FE89}', fin: '\u{FE8A}', ini: Some('\u{FE8B}'), med: Some('\u{FE8C}') }, // ئ
        '\u{0627}' => ArForms { iso: '\u{FE8D}', fin: '\u{FE8E}', ini: None, med: None }, // ا
        '\u{0628}' => ArForms { iso: '\u{FE8F}', fin: '\u{FE90}', ini: Some('\u{FE91}'), med: Some('\u{FE92}') }, // ب
        '\u{0629}' => ArForms { iso: '\u{FE93}', fin: '\u{FE94}', ini: None, med: None }, // ة
        '\u{062A}' => ArForms { iso: '\u{FE95}', fin: '\u{FE96}', ini: Some('\u{FE97}'), med: Some('\u{FE98}') }, // ت
        '\u{062B}' => ArForms { iso: '\u{FE99}', fin: '\u{FE9A}', ini: Some('\u{FE9B}'), med: Some('\u{FE9C}') }, // ث
        '\u{062C}' => ArForms { iso: '\u{FE9D}', fin: '\u{FE9E}', ini: Some('\u{FE9F}'), med: Some('\u{FEA0}') }, // ج
        '\u{062D}' => ArForms { iso: '\u{FEA1}', fin: '\u{FEA2}', ini: Some('\u{FEA3}'), med: Some('\u{FEA4}') }, // ح
        '\u{062E}' => ArForms { iso: '\u{FEA5}', fin: '\u{FEA6}', ini: Some('\u{FEA7}'), med: Some('\u{FEA8}') }, // خ
        '\u{062F}' => ArForms { iso: '\u{FEA9}', fin: '\u{FEAA}', ini: None, med: None }, // د
        '\u{0630}' => ArForms { iso: '\u{FEAB}', fin: '\u{FEAC}', ini: None, med: None }, // ذ
        '\u{0631}' => ArForms { iso: '\u{FEAD}', fin: '\u{FEAE}', ini: None, med: None }, // ر
        '\u{0632}' => ArForms { iso: '\u{FEAF}', fin: '\u{FEB0}', ini: None, med: None }, // ز
        '\u{0633}' => ArForms { iso: '\u{FEB1}', fin: '\u{FEB2}', ini: Some('\u{FEB3}'), med: Some('\u{FEB4}') }, // س
        '\u{0634}' => ArForms { iso: '\u{FEB5}', fin: '\u{FEB6}', ini: Some('\u{FEB7}'), med: Some('\u{FEB8}') }, // ش
        '\u{0635}' => ArForms { iso: '\u{FEB9}', fin: '\u{FEBA}', ini: Some('\u{FEBB}'), med: Some('\u{FEBC}') }, // ص
        '\u{0636}' => ArForms { iso: '\u{FEBD}', fin: '\u{FEBE}', ini: Some('\u{FEBF}'), med: Some('\u{FEC0}') }, // ض
        '\u{0637}' => ArForms { iso: '\u{FEC1}', fin: '\u{FEC2}', ini: Some('\u{FEC3}'), med: Some('\u{FEC4}') }, // ط
        '\u{0638}' => ArForms { iso: '\u{FEC5}', fin: '\u{FEC6}', ini: Some('\u{FEC7}'), med: Some('\u{FEC8}') }, // ظ
        '\u{0639}' => ArForms { iso: '\u{FEC9}', fin: '\u{FECA}', ini: Some('\u{FECB}'), med: Some('\u{FECC}') }, // ع
        '\u{063A}' => ArForms { iso: '\u{FECD}', fin: '\u{FECE}', ini: Some('\u{FECF}'), med: Some('\u{FED0}') }, // غ
        '\u{0640}' => ArForms { iso: '\u{0640}', fin: '\u{0640}', ini: Some('\u{0640}'), med: Some('\u{0640}') }, // ـ
        '\u{0641}' => ArForms { iso: '\u{FED1}', fin: '\u{FED2}', ini: Some('\u{FED3}'), med: Some('\u{FED4}') }, // ف
        '\u{0642}' => ArForms { iso: '\u{FED5}', fin: '\u{FED6}', ini: Some('\u{FED7}'), med: Some('\u{FED8}') }, // ق
        '\u{0643}' => ArForms { iso: '\u{FED9}', fin: '\u{FEDA}', ini: Some('\u{FEDB}'), med: Some('\u{FEDC}') }, // ك
        '\u{0644}' => ArForms { iso: '\u{FEDD}', fin: '\u{FEDE}', ini: Some('\u{FEDF}'), med: Some('\u{FEE0}') }, // ل
        '\u{0645}' => ArForms { iso: '\u{FEE1}', fin: '\u{FEE2}', ini: Some('\u{FEE3}'), med: Some('\u{FEE4}') }, // م
        '\u{0646}' => ArForms { iso: '\u{FEE5}', fin: '\u{FEE6}', ini: Some('\u{FEE7}'), med: Some('\u{FEE8}') }, // ن
        '\u{0647}' => ArForms { iso: '\u{FEE9}', fin: '\u{FEEA}', ini: Some('\u{FEEB}'), med: Some('\u{FEEC}') }, // ه
        '\u{0648}' => ArForms { iso: '\u{FEED}', fin: '\u{FEEE}', ini: None, med: None }, // و
        '\u{0649}' => ArForms { iso: '\u{FEEF}', fin: '\u{FEF0}', ini: None, med: None }, // ى
        '\u{064A}' => ArForms { iso: '\u{FEF1}', fin: '\u{FEF2}', ini: Some('\u{FEF3}'), med: Some('\u{FEF4}') }, // ي
        _ => return None,
    })
}

fn is_arabic_letter(c: char) -> bool {
    ar_forms(c).is_some()
}

/// Arabic combining diacritics (harakat / tashkeel).
/// `egui` (`ab_glyph`) does not apply OpenType GPOS mark attachment, so combining marks draw
/// detached/misaligned and break glyph connections unless stripped before shaping.
fn is_arabic_diacritic(c: char) -> bool {
    matches!(c, '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{06D6}'..='\u{06ED}')
}

fn joins_next(c: char) -> bool {
    ar_forms(c).is_some_and(|f| f.ini.is_some())
}

fn joins_prev(c: char) -> bool {
    c != '\u{0621}' && ar_forms(c).is_some()
}

fn lam_alef_ligature(alef: char, prev_joined: bool) -> Option<char> {
    Some(match (alef, prev_joined) {
        ('\u{0622}', false) => '\u{FEF5}', // لآ
        ('\u{0622}', true) => '\u{FEF6}',
        ('\u{0623}', false) => '\u{FEF7}', // لأ
        ('\u{0623}', true) => '\u{FEF8}',
        ('\u{0625}', false) => '\u{FEF9}', // لإ
        ('\u{0625}', true) => '\u{FEFA}',
        ('\u{0627}', false) => '\u{FEFB}', // لا
        ('\u{0627}', true) => '\u{FEFC}',
        _ => return None,
    })
}

fn shape_arabic_chars(chars: &[char]) -> Vec<char> {
    // Strip combining marks first so lookahead/lookbehind joining never breaks mid-word.
    let clean: Vec<char> = chars
        .iter()
        .copied()
        .filter(|&c| !is_arabic_diacritic(c))
        .collect();

    let mut out = Vec::with_capacity(clean.len());
    let mut i = 0usize;
    let mut prev_joins_next = false;

    while i < clean.len() {
        let c = clean[i];
        // Handle Lam + Alef ligatures cleanly
        if c == '\u{0644}' && i + 1 < clean.len() {
            if let Some(lig) = lam_alef_ligature(clean[i + 1], prev_joins_next) {
                out.push(lig);
                prev_joins_next = false;
                i += 2;
                continue;
            }
        }
        if let Some(forms) = ar_forms(c) {
            let conn_prev = prev_joins_next && joins_prev(c);
            let conn_next =
                forms.ini.is_some() && i + 1 < clean.len() && joins_prev(clean[i + 1]);
            let shaped = match (conn_prev, conn_next) {
                (true, true) => forms.med.unwrap_or(forms.fin),
                (true, false) => forms.fin,
                (false, true) => forms.ini.unwrap_or(forms.iso),
                (false, false) => forms.iso,
            };
            out.push(shaped);
            prev_joins_next = joins_next(c);
        } else {
            out.push(c);
            prev_joins_next = false;
        }
        i += 1;
    }
    out
}

fn mirror_rtl_punct(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '<' => '>',
        '>' => '<',
        '‹' => '›',
        '›' => '‹',
        _ => c,
    }
}

fn starts_ltr_run(chars: &[char], idx: usize) -> bool {
    let c = chars[idx];
    if c.is_ascii_alphanumeric() {
        return true;
    }
    // Keep prefix symbols like `~3 MB` or `#0B0C0F` attached to the LTR token
    matches!(c, '~' | '#' | '^')
        && idx + 1 < chars.len()
        && chars[idx + 1].is_ascii_alphanumeric()
}

fn is_ltr_run_char(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(c, '+' | '_' | '/' | '\\' | ':' | '.' | '-' | '%' | '#' | '~' | '^')
}

fn is_ltr_base_dir(line: &str) -> bool {
    for c in line.chars() {
        if is_arabic_letter(c) {
            return false;
        }
        if c.is_ascii_alphabetic() {
            return true;
        }
    }
    false
}

/// Converts a logical Arabic (or mixed Arabic + English/digits) string into contextually shaped,
/// visually ordered text suitable for `egui`'s LTR glyph layouter.
/// - Lines starting with Arabic use RTL base direction (standard Arabic reading order).
/// - Lines starting with English (e.g. `"Language / اللغة"`) preserve LTR base direction while
///   shaping & reversing each embedded Arabic segment cleanly.
pub fn shape_ar_for_egui(input: &str) -> String {
    if !input.chars().any(is_arabic_letter) {
        return input.to_string();
    }
    let mut lines_out = Vec::new();
    for line in input.split('\n') {
        if !line.chars().any(is_arabic_letter) {
            lines_out.push(line.to_string());
            continue;
        }
        let raw: Vec<char> = line.chars().collect();
        let shaped = shape_arabic_chars(&raw);
        let ltr_base = is_ltr_base_dir(line);

        // Segment into LTR runs (English words, versions, hotkeys, paths, numbers) vs RTL runs.
        let mut runs: Vec<(bool, Vec<char>)> = Vec::new();
        let mut i = 0usize;
        while i < shaped.len() {
            if starts_ltr_run(&shaped, i) {
                let mut run = Vec::new();
                while i < shaped.len() {
                    let ch = shaped[i];
                    if is_ltr_run_char(ch)
                        || (ch == ' '
                            && i + 1 < shaped.len()
                            && starts_ltr_run(&shaped, i + 1))
                    {
                        run.push(ch);
                        i += 1;
                    } else {
                        break;
                    }
                }
                // Trim trailing punctuation that actually belongs to the surrounding Arabic sentence.
                while run
                    .last()
                    .is_some_and(|ch| matches!(ch, '.' | ':' | '-' | '/' | ' '))
                {
                    if run.pop().is_some() {
                        i -= 1;
                    }
                }
                runs.push((true, run));
            } else {
                let mut run = Vec::new();
                while i < shaped.len() && !starts_ltr_run(&shaped, i) {
                    let ch = if ltr_base {
                        shaped[i]
                    } else {
                        mirror_rtl_punct(shaped[i])
                    };
                    run.push(ch);
                    i += 1;
                }
                runs.push((false, run));
            }
        }

        let mut vis = String::with_capacity(line.len() + 8);
        if ltr_base {
            // Keep LTR base order; reverse only the Arabic span inside each non-LTR run so
            // leading/trailing LTR separators like `" / "` stay in place.
            for (is_ltr, run) in runs {
                if is_ltr {
                    for ch in run {
                        vis.push(ch);
                    }
                } else {
                    let is_ar_shaped = |c: char| {
                        ('\u{0600}'..='\u{06FF}').contains(&c)
                            || ('\u{FE70}'..='\u{FEFF}').contains(&c)
                    };
                    if let (Some(first), Some(last)) = (
                        run.iter().position(|&c| is_ar_shaped(c)),
                        run.iter().rposition(|&c| is_ar_shaped(c)),
                    ) {
                        for &ch in &run[..first] {
                            vis.push(ch);
                        }
                        for &ch in run[first..=last].iter().rev() {
                            vis.push(ch);
                        }
                        for &ch in &run[last + 1..] {
                            vis.push(ch);
                        }
                    } else {
                        for ch in run {
                            vis.push(ch);
                        }
                    }
                }
            }
        } else {
            // Visual RTL order: reverse run order; reverse characters inside RTL runs, keep LTR intact.
            for (is_ltr, run) in runs.into_iter().rev() {
                if is_ltr {
                    for ch in run {
                        vis.push(ch);
                    }
                } else {
                    for ch in run.into_iter().rev() {
                        vis.push(ch);
                    }
                }
            }
        }
        lines_out.push(vis);
    }
    lines_out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arabic_shaper_connects_tayf_and_lam_alef() {
        let tayf = shape_ar_for_egui("طيف");
        let chars: Vec<char> = tayf.chars().collect();
        // Visual order (left-to-right): final ف, medial ي, initial ط
        assert_eq!(chars, vec!['\u{FED2}', '\u{FEF4}', '\u{FEC3}']);

        let trans = shape_ar_for_egui("الانتقالات");
        assert!(trans.contains('\u{FEFB}'), "expected isolated Lam-Alef in {trans:?}");
        let joined = shape_ar_for_egui("بلا");
        assert!(joined.contains('\u{FEFC}'), "expected connected Lam-Alef in {joined:?}");
    }

    #[test]
    fn arabic_shaper_strips_diacritics_without_breaking_joins() {
        // Previously "تُحفظ" and "مشفّر" shattered into disconnected letters!
        let a = shape_ar_for_egui("تُحفظ");
        let b = shape_ar_for_egui("تحفظ");
        assert_eq!(a, b);
        assert!(!a.chars().any(is_arabic_diacritic));

        let c = shape_ar_for_egui("مشفّر محلياً");
        let d = shape_ar_for_egui("مشفر محليا");
        assert_eq!(c, d);
    }

    #[test]
    fn ui_tr_shapes_arabic_even_in_english_mode() {
        let sub = ui_tr(AppLanguage::English, "طيف", "Tayf");
        assert_eq!(sub, shape_ar_for_egui("طيف"));

        let lang_hdr = ui_tr(AppLanguage::English, "Language / اللغة", "اللغة / Language");
        assert!(lang_hdr.starts_with("Language / "), "LTR base must preserve separator: {lang_hdr:?}");
        assert!(lang_hdr.contains('\u{FE94}'), "embedded Arabic must still be shaped: {lang_hdr:?}");
    }

    #[test]
    fn arabic_shaper_preserves_embedded_ltr_tokens_and_parens() {
        let mixed = shape_ar_for_egui("طيف v0.5.0");
        assert!(mixed.contains("v0.5.0"), "LTR token must stay left-to-right: {mixed:?}");

        let search = shape_ar_for_egui("بحث (Ctrl+F)");
        assert!(search.contains("(Ctrl+F)"), "parenthesized shortcut must stay intact: {search:?}");

        let ram = shape_ar_for_egui("حافظ على رام قليل (~3 MB)");
        assert!(ram.contains("(~3 MB)"), "tilde prefix must stay on the left of 3 MB: {ram:?}");
    }

    #[test]
    fn logical_wrap_preserves_top_to_bottom_arabic_reading_order() {
        let wrapped = ui_tr_wrap(
            AppLanguage::Arabic,
            "English",
            "بداية الجملة العربية الطويلة ثم نهاية الجملة هنا",
            22,
        );
        let lines: Vec<&str> = wrapped.split('\n').collect();
        assert!(lines.len() >= 2, "expected at least 2 wrapped lines: {wrapped:?}");
        // Line 1 must contain "بداية" (shaped), Line last must contain "هنا" (shaped)
        assert!(lines[0].contains(&shape_ar_for_egui("بداية")));
        assert!(lines.last().unwrap().contains(&shape_ar_for_egui("هنا")));
    }
}
