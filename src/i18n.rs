//! Interface localization: the editor's own text in Arabic.
//!
//! The editor's labels are plain English literals handed to egui. Rather than
//! wrap every call site, the text-layout step of the vendored `epaint`
//! (`vendor/epaint/src/text/translate.rs`) offers each single-section UI label
//! to [`translate`] just before it is laid out. A label that has an entry in
//! `assets/i18n/ar.tsv` is drawn with the Arabic text instead; everything else
//! (instance and property names, script source, Output, anything a place
//! prints) is left alone. Shaping and right-to-left ordering are done by
//! epaint (harfrust + its bidi pass); the glyphs come from the system's Arabic
//! face (`platform::fallback_font_files`).
//!
//! The language is the "Language" option (Studio Settings > rustudio >
//! General & Sync, or `RUSTUDIO_LANG=ar|en`). Arabic is the default.
//!
//! To translate more text: run `python3 tools/i18n_extract.py` for the
//! labels the table lacks, then add `English<TAB>Arabic` lines to the table.
//! Keep the English exactly as it appears in the source (without the
//! trailing `:`, `…` or `...`, and without a leading `+ `, which are handled
//! here); lines starting with `#` are comments.

use std::collections::HashMap;
use std::sync::OnceLock;

static AR_TSV: &str = include_str!("../assets/i18n/ar.tsv");

fn table() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut map = HashMap::new();
        for line in AR_TSV.lines() {
            let line = line.trim_end_matches('\r');
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((en, ar)) = line.split_once('\t') {
                let (en, ar) = (en.trim(), ar.trim());
                if !en.is_empty() && !ar.is_empty() {
                    map.insert(en, ar);
                }
            }
        }
        // A label written with an ellipsis ("Loading…") also covers its other
        // spelling ("Loading...") and the bare word: they share the base key.
        let with_ellipsis: Vec<(&'static str, &'static str)> = map
            .iter()
            .filter_map(|(k, v)| {
                let base = k.strip_suffix('…').or_else(|| k.strip_suffix("..."))?;
                let ar = v.strip_suffix('…').or_else(|| v.strip_suffix("..."))?;
                Some((base.trim_end(), ar.trim_end()))
            })
            .collect();
        for (base, ar) in with_ellipsis {
            map.entry(base).or_insert(ar);
        }
        map
    })
}

/// Splits trailing punctuation that is not part of a table key.
fn split_suffix(s: &str) -> (&str, &str) {
    for suffix in ["...", "…", ":", " ›", " ->"] {
        if let Some(base) = s.strip_suffix(suffix) {
            return (base.trim_end(), suffix);
        }
    }
    (s, "")
}

/// Splits a leading symbol such as `+ `, `▶ ` or `✓ ` from the words.
fn split_prefix(s: &str) -> (&str, &str) {
    let first_letter = s.find(|c: char| c.is_alphanumeric()).unwrap_or(0);
    s.split_at(first_letter)
}

/// Splits a trailing shortcut such as ` (Ctrl+Z)` or ` (F5)`.
fn split_shortcut(s: &str) -> (&str, &str) {
    if s.ends_with(')') {
        if let Some(open) = s.rfind(" (") {
            let inner = &s[open + 2..s.len() - 1];
            let is_shortcut = inner.contains('+')
                || inner.starts_with('F') && inner[1..].chars().all(|c| c.is_ascii_digit())
                || matches!(inner, "Esc" | "Del" | "Enter" | "Delete");
            if is_shortcut && !inner.contains(' ') {
                return (&s[..open], &s[open..]);
            }
        }
    }
    (s, "")
}

/// Leading phrases of messages with a variable tail.
const PREFIXES: &[(&str, &str)] = &[
    ("Could not open public tunnel", "تعذّر فتح النفق العام"),
    ("Place Publishing: ", "نشر المكان: "),
    ("Rokori gave no sign-in code", "لم يعطِ Rokori كود دخول"),
    ("Roblox didn't give a sign-in code", "لم يعطِ الخادم كود دخول"),
    ("Activity (", "النشاط ("),
];

/// The Arabic text for an English label, or `None` to keep it.
pub fn translate(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let table = table();
    // Whole text first (also lets the table hold labels with their own `...`).
    let hit = |key: &str| table.get(key).copied();
    let (core, lead, trail): (String, &str, &str) = 'found: {
        if let Some(ar) = hit(trimmed) {
            break 'found (ar.to_owned(), "", "");
        }
        let (base, suffix) = split_suffix(trimmed);
        if !suffix.is_empty() {
            if let Some(ar) = hit(base) {
                break 'found (ar.to_owned(), "", suffix);
            }
        }
        let (symbol, rest) = split_prefix(trimmed);
        if !symbol.is_empty() {
            if let Some(ar) = hit(rest) {
                break 'found (ar.to_owned(), symbol, "");
            }
            let (rest_base, rest_suffix) = split_suffix(rest);
            if !rest_suffix.is_empty() {
                if let Some(ar) = hit(rest_base) {
                    break 'found (ar.to_owned(), symbol, rest_suffix);
                }
            }
        }
        let (name, shortcut) = split_shortcut(trimmed);
        if !shortcut.is_empty() {
            if let Some(ar) = hit(name) {
                break 'found (ar.to_owned(), "", shortcut);
            }
        }
        // Messages that carry a variable tail (errors, counters): translate the head.
        if let Some((head, ar)) = PREFIXES.iter().find(|(p, _)| trimmed.starts_with(p)) {
            break 'found (format!("{ar}{}", &trimmed[head.len()..]), "", "");
        }
        return None;
    };
    let indent = &text[..text.len() - text.trim_start().len()];
    let outdent = &text[text.trim_end().len()..];
    Some(format!("{indent}{lead}{core}{trail}{outdent}"))
}

/// Whether the Arabic interface is selected.
pub fn arabic() -> bool {
    rustudio_core::rustudio_settings::performance_value("language") == "ar"
}

/// Installs the translator into the text layout. Call once at start-up.
pub fn init() {
    egui::epaint::text::set_translator(translate);
    sync();
}

/// Applies the Language option to the text layout (cheap; once per frame).
pub fn sync() {
    egui::epaint::text::set_translation_enabled(arabic());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_well_formed() {
        let mut seen = std::collections::HashSet::new();
        for (n, line) in AR_TSV.lines().enumerate() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let (en, ar) = line
                .split_once('\t')
                .unwrap_or_else(|| panic!("ar.tsv line {}: no tab", n + 1));
            assert!(!en.trim().is_empty() && !ar.trim().is_empty(), "line {}", n + 1);
            assert!(!ar.contains('\t'), "line {}: extra tab", n + 1);
            assert!(seen.insert(en.trim().to_owned()), "line {}: duplicate key {en:?}", n + 1);
        }
        assert!(seen.len() > 200);
    }

    #[test]
    fn exact_prefix_suffix_and_shortcut() {
        let t = table();
        let (&en, &ar) = t.iter().find(|(k, _)| !k.contains(' ') && k.chars().all(|c| c.is_ascii_alphabetic())).unwrap();
        assert_eq!(translate(en).as_deref(), Some(ar));
        assert_eq!(translate(&format!("  {en}  ")).unwrap(), format!("  {ar}  "));
        assert_eq!(translate(&format!("{en}…")).unwrap(), format!("{ar}…"));
        assert_eq!(translate(&format!("{en}:")).unwrap(), format!("{ar}:"));
        assert_eq!(translate(&format!("+ {en}")).unwrap(), format!("+ {ar}"));
        assert_eq!(translate(&format!("{en} (Ctrl+Z)")).unwrap(), format!("{ar} (Ctrl+Z)"));
        assert_eq!(translate("zzz not a label"), None);
        assert_eq!(translate("   "), None);
    }
}
