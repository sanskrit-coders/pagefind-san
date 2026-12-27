use std::cell::RefCell;
use std::collections::HashMap;

use sanscript::{scheme_by_name, transliterate_with_map, SchemeDef, SchemeMap, TransliterateOptions};

use super::parser::DomParserResult;

thread_local! {
    static ISO_MAP_CACHE: RefCell<HashMap<&'static str, Option<SchemeMap<'static>>>> =
        RefCell::new(HashMap::new());
}

fn transliterate_run_to_iso(text: &str, from_scheme: &'static str) -> String {
    let opts = TransliterateOptions::default();
    ISO_MAP_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let entry = cache.entry(from_scheme).or_insert_with(|| {
            let from_def: &'static SchemeDef = scheme_by_name(from_scheme)?;
            let to_def: &'static SchemeDef = scheme_by_name("iso")?;
            Some(SchemeMap::new(from_def, to_def))
        });
        if let Some(map) = entry.as_ref() {
            transliterate_with_map(text, map, &opts)
        } else {
            text.to_string()
        }
    })
}

fn brahmic_scheme_for_char(c: char) -> Option<&'static str> {
    match c as u32 {
        0x0900..=0x097F | 0x1CD0..=0x1CFF | 0xA8E0..=0xA8FF => Some("devanagari"),
        0x0980..=0x09FF => Some("bengali"),
        0x0A00..=0x0A7F => Some("gurmukhi"),
        0x0A80..=0x0AFF => Some("gujarati"),
        0x0B00..=0x0B7F => Some("oriya"),
        0x0B80..=0x0BFF => Some("tamil"),
        0x0C00..=0x0C7F => Some("telugu"),
        0x0C80..=0x0CFF => Some("kannada"),
        0x0D00..=0x0D7F => Some("malayalam"),
        0x0D80..=0x0DFF => Some("sinhala"),
        0x11180..=0x111DF => Some("sharada"),
        0x11300..=0x1137F => Some("grantha"),
        0x11400..=0x1147F => Some("newa"),
        0x11480..=0x114DF => Some("tirhuta_maithili"),
        0x11580..=0x115FF => Some("siddham"),
        0x11600..=0x1165F => Some("modi"),
        0x11000..=0x1107F => Some("brahmi"),
        0x11080..=0x110CF => Some("kaithi"),
        _ => None,
    }
}

fn push_iast_normalized(out: &mut String, text: &str) {
    if !text.chars().any(|c| matches!(c, 'ṛ' | 'Ṛ' | 'ṝ' | 'Ṝ' | 'ṃ' | 'Ṃ')) {
        out.push_str(text);
        return;
    }
    for c in text.chars() {
        match c {
            'ṛ' => out.push_str("r̥"),
            'Ṛ' => out.push_str("R̥"),
            'ṝ' => out.push_str("r̥̄"),
            'Ṝ' => out.push_str("R̥̄"),
            'ṃ' => out.push('ṁ'),
            'Ṃ' => out.push('Ṁ'),
            _ => out.push(c),
        }
    }
}

#[inline]
fn has_transliterable(text: &str) -> bool {
    !text.is_ascii()
        && text.chars().any(|c| {
            brahmic_scheme_for_char(c).is_some()
                || matches!(c, 'ṛ' | 'Ṛ' | 'ṝ' | 'Ṝ' | 'ṃ' | 'Ṃ')
        })
}

fn push_brahmic_to_iso(out: &mut String, text: &str) {
    if !has_transliterable(text) {
        out.push_str(text);
        return;
    }

    let mut chars = text.char_indices().peekable();
    let mut cleaned = String::new();

    while let Some(&(start, first)) = chars.peek() {
        if let Some(scheme) = brahmic_scheme_for_char(first) {
            let mut end = start + first.len_utf8();
            let mut has_zw = false;
            chars.next();
            while let Some(&(idx, ch)) = chars.peek() {
                if brahmic_scheme_for_char(ch) == Some(scheme) || ch.is_ascii_whitespace() {
                    end = idx + ch.len_utf8();
                    chars.next();
                } else if matches!(ch, '\u{200C}' | '\u{200D}') {
                    has_zw = true;
                    end = idx + ch.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            let slice = &text[start..end];
            if has_zw {
                cleaned.clear();
                cleaned.extend(slice.chars().filter(|&c| !matches!(c, '\u{200C}' | '\u{200D}')));
                out.push_str(&transliterate_run_to_iso(&cleaned, scheme));
            } else {
                out.push_str(&transliterate_run_to_iso(slice, scheme));
            }
        } else {
            let mut end = start + first.len_utf8();
            chars.next();
            while let Some(&(idx, ch)) = chars.peek() {
                if brahmic_scheme_for_char(ch).is_none() {
                    end = idx + ch.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            push_iast_normalized(out, &text[start..end]);
        }
    }
}

/// Transliterate all Indic Brahmic runs in `text` to ISO-15919 while leaving
/// ASCII/English untouched (and normalizing IAST-only `ṛ`/`ṝ`/`ṃ` to ISO).
pub fn brahmic_to_iso(text: &str) -> String {
    if !has_transliterable(text) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() * 2);
    push_brahmic_to_iso(&mut out, text);
    out
}

/// Transliterate digest text to ISO-15919 across whole contiguous spans while preserving
/// Pagefind sentinel markers (`___PAGEFIND_ANCHOR___...`, `___PAGEFIND_WEIGHT___...`, etc.) verbatim.
pub fn transliterate_digest_to_iso(digest: &str) -> String {
    if !has_transliterable(digest) {
        return digest.to_string();
    }

    let mut out = String::with_capacity(digest.len() * 2);
    let mut prev = 0;
    let mut pos = 0;

    while let Some(rel) = digest[pos..].find("___") {
        let idx = pos + rel;
        let rest = &digest[idx..];
        let is_sentinel = (idx == 0 || digest.as_bytes()[idx - 1].is_ascii_whitespace())
            && (rest.starts_with("___PAGEFIND_") || rest.starts_with("___END_PAGEFIND_"));

        if is_sentinel {
            if idx > prev {
                push_brahmic_to_iso(&mut out, &digest[prev..idx]);
            }
            let tok_len = rest.find(char::is_whitespace).unwrap_or(rest.len());
            out.push_str(&rest[..tok_len]);
            prev = idx + tok_len;
            pos = prev;
        } else {
            pos = idx + 3;
        }
    }

    if prev < digest.len() {
        push_brahmic_to_iso(&mut out, &digest[prev..]);
    }
    out
}

pub fn transliterate_dom_result_to_iso(data: &mut DomParserResult) {
    data.digest = transliterate_digest_to_iso(&data.digest);
    for (k, v) in data.meta.iter_mut() {
        if !matches!(k.as_str(), "image" | "url") && has_transliterable(v) {
            *v = brahmic_to_iso(v);
        }
    }
    for v in data.anchor_content.values_mut() {
        if has_transliterable(v) {
            *v = brahmic_to_iso(v);
        }
    }
    for v in data.anchor_titles.values_mut() {
        if has_transliterable(v) {
            *v = brahmic_to_iso(v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transliterates_devanagari_and_preserves_english() {
        let s = "Purport श्रील भगवानुवाच (1-5-37) Kṛṣṇa";
        assert_eq!(
            brahmic_to_iso(s),
            "Purport śrīla bhagavānuvāca (1-5-37) Kr̥ṣṇa"
        );
    }

    #[test]
    fn preserves_pagefind_sentinels_including_non_ascii_anchor_ids() {
        let d = "___PAGEFIND_AUTO_WEIGHT___7 ___PAGEFIND_ANCHOR___h2:0:अध्यायः-१ भगवानुवाच ___END_PAGEFIND_WEIGHT___";
        assert_eq!(
            transliterate_digest_to_iso(d),
            "___PAGEFIND_AUTO_WEIGHT___7 ___PAGEFIND_ANCHOR___h2:0:अध्यायः-१ bhagavānuvāca ___END_PAGEFIND_WEIGHT___"
        );
    }
}
