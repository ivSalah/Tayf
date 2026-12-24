use crate::config::AppLanguage;

/// Zero-allocation bilingual text selector for native DirectWrite (Picker) & Win32 (Tray),
/// which already perform native Windows Arabic shaping and BiDi ordering.
#[inline]
pub fn tr(lang: AppLanguage, en: &'static str, ar: &'static str) -> &'static str {
    match lang {
        AppLanguage::English => en,
        AppLanguage::Arabic => ar,
    }
}

/// Bilingual text selector for `egui` (Settings Studio): returns `en` directly in English,
/// or contextually shaped & visually BiDi-ordered Arabic in Arabic mode so every Arabic word
/// connects smoothly right-to-left with zero extra crate dependencies.
pub fn ui_tr(lang: AppLanguage, en: &str, ar: &str) -> String {
    match lang {
        AppLanguage::English => en.to_string(),
        AppLanguage::Arabic => shape_ar_for_egui(ar),
    }
}

// ---- Arabic Contextual Shaping (Presentation Forms-B) + Lightweight BiDi for egui ----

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
    let mut out = Vec::with_capacity(chars.len());
    let mut i = 0usize;
    let mut prev_joins_next = false;

    while i < chars.len() {
        let c = chars[i];
        // Handle Lam + Alef ligatures cleanly
        if c == '\u{0644}' && i + 1 < chars.len() {
            if let Some(lig) = lam_alef_ligature(chars[i + 1], prev_joins_next) {
                out.push(lig);
                prev_joins_next = false;
                i += 2;
                continue;
            }
        }
        if let Some(forms) = ar_forms(c) {
            let conn_prev = prev_joins_next && joins_prev(c);
            let conn_next = forms.ini.is_some()
                && i + 1 < chars.len()
                && joins_prev(chars[i + 1]);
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

fn is_ltr_run_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '+' | '_' | '/' | '\\' | ':' | '.' | '-' | '%' | '#')
}

/// Converts a logical Arabic (or mixed Arabic + English/digits) string into contextually shaped,
/// visually right-to-left ordered text suitable for `egui`'s LTR glyph layouter.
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

        // Segment into LTR runs (English words, versions, hotkeys, paths) vs RTL runs.
        let mut runs: Vec<(bool, Vec<char>)> = Vec::new();
        let mut i = 0usize;
        while i < shaped.len() {
            let c = shaped[i];
            if c.is_ascii_alphanumeric() {
                let mut run = Vec::new();
                while i < shaped.len() {
                    let ch = shaped[i];
                    if is_ltr_run_char(ch)
                        || (ch == ' '
                            && i + 1 < shaped.len()
                            && shaped[i + 1].is_ascii_alphanumeric())
                    {
                        run.push(ch);
                        i += 1;
                    } else {
                        break;
                    }
                }
                // Trim trailing punctuation that actually belongs to the surrounding Arabic sentence.
                while run.last().is_some_and(|ch| matches!(ch, '.' | ':' | '-' | ' ')) {
                    if let Some(popped) = run.pop() {
                        i -= 1;
                        let _ = popped;
                    }
                }
                runs.push((true, run));
            } else {
                let mut run = Vec::new();
                while i < shaped.len() && !shaped[i].is_ascii_alphanumeric() {
                    run.push(mirror_rtl_punct(shaped[i]));
                    i += 1;
                }
                runs.push((false, run));
            }
        }

        // Visual RTL order: reverse run order; reverse characters inside RTL runs, keep LTR runs intact.
        let mut vis = String::with_capacity(line.len() + 8);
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
        // Preceded by Alef (non-joining) -> isolated Lam-Alef ligature (U+FEFB)
        assert!(trans.contains('\u{FEFB}'), "expected isolated Lam-Alef in {trans:?}");
        let joined = shape_ar_for_egui("بلا");
        // Preceded by Ba (joining) -> final Lam-Alef ligature (U+FEFC)
        assert!(joined.contains('\u{FEFC}'), "expected connected Lam-Alef in {joined:?}");
    }

    #[test]
    fn arabic_shaper_preserves_embedded_ltr_tokens() {
        let mixed = shape_ar_for_egui("طيف v0.5.0");
        assert!(mixed.contains("v0.5.0"), "LTR token must stay left-to-right: {mixed:?}");
    }
}
