use sanscript::transliterate_named;

use super::parser::DomParserResult;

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

/// Transliterate all Indic Brahmic runs in `text` to ISO-15919 while leaving
/// ASCII/English untouched (and normalizing IAST-only `ṛ`/`ṝ`/`ṃ` to ISO).
pub fn brahmic_to_iso(text: &str) -> String {
    if text.is_ascii() {
        return text.to_string();
    }

    let has_special = text.chars().any(|c| {
        brahmic_scheme_for_char(c).is_some()
            || matches!(c, 'ṛ' | 'Ṛ' | 'ṝ' | 'Ṝ' | 'ṃ' | 'Ṃ')
    });
    if !has_special {
        return text.to_string();
    }

    let mut out = String::with_capacity(text.len() * 2);
    let mut chars = text.char_indices().peekable();

    while let Some(&(start, first)) = chars.peek() {
        if let Some(scheme) = brahmic_scheme_for_char(first) {
            let mut end = start + first.len_utf8();
            chars.next();
            while let Some(&(idx, ch)) = chars.peek() {
                if brahmic_scheme_for_char(ch) == Some(scheme) || matches!(ch, '\u{200C}' | '\u{200D}') {
                    end = idx + ch.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            let slice = &text[start..end];
            let cleaned: String = slice
                .chars()
                .filter(|&c| !matches!(c, '\u{200C}' | '\u{200D}'))
                .collect();
            if let Some(iso) = transliterate_named(&cleaned, scheme, "iso") {
                out.push_str(&iso);
            } else {
                out.push_str(&cleaned);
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
            push_iast_normalized(&mut out, &text[start..end]);
        }
    }

    out
}

/// Transliterate digest text to ISO-15919 while preserving Pagefind sentinel
/// markers (`___PAGEFIND_ANCHOR___...`, `___PAGEFIND_WEIGHT___...`, etc.) verbatim.
pub fn transliterate_digest_to_iso(digest: &str) -> String {
    if digest.is_ascii() {
        return digest.to_string();
    }
    let has_special = digest.chars().any(|c| {
        brahmic_scheme_for_char(c).is_some()
            || matches!(c, 'ṛ' | 'Ṛ' | 'ṝ' | 'Ṝ' | 'ṃ' | 'Ṃ')
    });
    if !has_special {
        return digest.to_string();
    }

    let mut out = String::with_capacity(digest.len() * 2);
    let mut i = 0;
    let bytes = digest.as_bytes();
    while i < bytes.len() {
        // Copy whitespace verbatim
        let rest = &digest[i..];
        if let Some(ws_end) = rest.find(|c: char| !c.is_whitespace()) {
            if ws_end > 0 {
                out.push_str(&rest[..ws_end]);
                i += ws_end;
            }
        } else {
            out.push_str(rest);
            break;
        }

        let tok_rest = &digest[i..];
        let tok_len = tok_rest.find(char::is_whitespace).unwrap_or(tok_rest.len());
        let tok = &tok_rest[..tok_len];
        if tok.starts_with("___PAGEFIND_") || tok.starts_with("___END_PAGEFIND_") {
            out.push_str(tok);
        } else {
            out.push_str(&brahmic_to_iso(tok));
        }
        i += tok_len;
    }
    out
}

pub fn transliterate_dom_result_to_iso(data: &mut DomParserResult) {
    data.digest = transliterate_digest_to_iso(&data.digest);
    for (k, v) in data.meta.iter_mut() {
        if !matches!(k.as_str(), "image" | "url") {
            *v = brahmic_to_iso(v);
        }
    }
    for v in data.anchor_content.values_mut() {
        *v = brahmic_to_iso(v);
    }
    for v in data.anchor_titles.values_mut() {
        *v = brahmic_to_iso(v);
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
