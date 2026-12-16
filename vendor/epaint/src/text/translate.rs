//! Localization hook (rustudio).
//!
//! The application installs a [`Translator`] once and switches it on or off at
//! run time. Just before a label is laid out, [`Fonts::layout_job`] offers the
//! label's text to the translator; when it returns a replacement the label is
//! laid out with that text instead. Because the translation happens before the
//! galley cache is consulted, switching the language takes effect immediately
//! and needs no cache flush.
//!
//! Only plain, single-section labels in the proportional UI faces are offered:
//! monospace text (script source, Output) and multi-section rich text are data
//! or composed strings, never translated.

use core::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use super::{ByteRange, ByteRangeExt as _, FontFamily, LayoutJob};

/// Maps an English UI string to its translation, or `None` to keep it.
pub type Translator = fn(&str) -> Option<String>;

static TRANSLATOR: OnceLock<Translator> = OnceLock::new();
static ENABLED: AtomicBool = AtomicBool::new(false);

/// Texts longer than this are never looked up (paragraphs, script source).
const MAX_LEN: usize = 480;

/// Installs the translator. Only the first call has an effect.
pub fn set_translator(f: Translator) {
    let _ = TRANSLATOR.set(f);
}

/// Turns translation on or off for all later layouts.
pub fn set_translation_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// Whether labels are currently offered to the translator.
pub fn translation_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Replaces the job's text with its translation, when it has one.
pub(super) fn translate_job(job: &mut LayoutJob) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let Some(translate) = TRANSLATOR.get() else {
        return;
    };
    if job.sections.len() != 1 || job.text.is_empty() || job.text.len() > MAX_LEN {
        return;
    }
    let ui_face = match &job.sections[0].format.font_id.family {
        FontFamily::Proportional => true,
        FontFamily::Name(name) => matches!(&**name, "bold" | "medium"),
        FontFamily::Monospace => false,
    };
    if !ui_face {
        return;
    }
    if let Some(text) = translate(&job.text) {
        job.sections[0].byte_range = ByteRange::full(&text);
        job.text = text;
    }
}
