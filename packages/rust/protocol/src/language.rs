//! Languages as media files name them: ISO 639-2 in its bibliographic (B) or terminology (T)
//! form, or ISO 639-1's two letters, all taken as the same language; and their English names,
//! for the wearer and for subtitle files named like `film.English.srt`.

/// (639-2/B, 639-2/T, 639-1, English name). B and T differ only for the twenty languages that
/// have both.
const LANGUAGES: &[(&str, &str, &str, &str)] = &[
    ("alb", "sqi", "sq", "Albanian"),
    ("ara", "ara", "ar", "Arabic"),
    ("arm", "hye", "hy", "Armenian"),
    ("baq", "eus", "eu", "Basque"),
    ("bel", "bel", "be", "Belarusian"),
    ("ben", "ben", "bn", "Bengali"),
    ("bos", "bos", "bs", "Bosnian"),
    ("bul", "bul", "bg", "Bulgarian"),
    ("bur", "mya", "my", "Burmese"),
    ("cat", "cat", "ca", "Catalan"),
    ("chi", "zho", "zh", "Chinese"),
    ("cze", "ces", "cs", "Czech"),
    ("dan", "dan", "da", "Danish"),
    ("dut", "nld", "nl", "Dutch"),
    ("eng", "eng", "en", "English"),
    ("est", "est", "et", "Estonian"),
    ("fil", "fil", "", "Filipino"),
    ("fin", "fin", "fi", "Finnish"),
    ("fre", "fra", "fr", "French"),
    ("geo", "kat", "ka", "Georgian"),
    ("ger", "deu", "de", "German"),
    ("gle", "gle", "ga", "Irish"),
    ("glg", "glg", "gl", "Galician"),
    ("gre", "ell", "el", "Greek"),
    ("guj", "guj", "gu", "Gujarati"),
    ("heb", "heb", "he", "Hebrew"),
    ("hin", "hin", "hi", "Hindi"),
    ("hrv", "hrv", "hr", "Croatian"),
    ("hun", "hun", "hu", "Hungarian"),
    ("ice", "isl", "is", "Icelandic"),
    ("ind", "ind", "id", "Indonesian"),
    ("ita", "ita", "it", "Italian"),
    ("jpn", "jpn", "ja", "Japanese"),
    ("kan", "kan", "kn", "Kannada"),
    ("kaz", "kaz", "kk", "Kazakh"),
    ("khm", "khm", "km", "Khmer"),
    ("kor", "kor", "ko", "Korean"),
    ("lao", "lao", "lo", "Lao"),
    ("lat", "lat", "la", "Latin"),
    ("lav", "lav", "lv", "Latvian"),
    ("lit", "lit", "lt", "Lithuanian"),
    ("mac", "mkd", "mk", "Macedonian"),
    ("mal", "mal", "ml", "Malayalam"),
    ("mao", "mri", "mi", "Maori"),
    ("mar", "mar", "mr", "Marathi"),
    ("may", "msa", "ms", "Malay"),
    ("mon", "mon", "mn", "Mongolian"),
    ("nep", "nep", "ne", "Nepali"),
    ("nob", "nob", "nb", "Norwegian Bokmål"),
    ("nno", "nno", "nn", "Norwegian Nynorsk"),
    ("nor", "nor", "no", "Norwegian"),
    ("pan", "pan", "pa", "Punjabi"),
    ("per", "fas", "fa", "Persian"),
    ("pol", "pol", "pl", "Polish"),
    ("por", "por", "pt", "Portuguese"),
    ("rum", "ron", "ro", "Romanian"),
    ("rus", "rus", "ru", "Russian"),
    ("sin", "sin", "si", "Sinhala"),
    ("slo", "slk", "sk", "Slovak"),
    ("slv", "slv", "sl", "Slovenian"),
    ("spa", "spa", "es", "Spanish"),
    ("srp", "srp", "sr", "Serbian"),
    ("swa", "swa", "sw", "Swahili"),
    ("swe", "swe", "sv", "Swedish"),
    ("tam", "tam", "ta", "Tamil"),
    ("tel", "tel", "te", "Telugu"),
    ("tha", "tha", "th", "Thai"),
    ("tib", "bod", "bo", "Tibetan"),
    ("tur", "tur", "tr", "Turkish"),
    ("ukr", "ukr", "uk", "Ukrainian"),
    ("urd", "urd", "ur", "Urdu"),
    ("vie", "vie", "vi", "Vietnamese"),
    ("wel", "cym", "cy", "Welsh"),
    ("yue", "yue", "", "Cantonese"),
    ("zul", "zul", "zu", "Zulu"),
];

/// Codes that name no language: undetermined, no linguistic content, multiple, uncoded.
const NONE: &[&str] = &["und", "zxx", "mul", "mis", ""];

fn entry(code: &str) -> Option<&'static (&'static str, &'static str, &'static str, &'static str)> {
    let code = code.trim();
    // A region or script after the language, as in "en-US" or "pt_BR", says nothing more here.
    let code = code.split(['-', '_']).next().unwrap_or(code);
    LANGUAGES.iter().find(|(b, t, two, _)| {
        code.eq_ignore_ascii_case(b)
            || code.eq_ignore_ascii_case(t)
            || (!two.is_empty() && code.eq_ignore_ascii_case(two))
    })
}

/// The ISO 639-2/B code for `code` in any of its forms; `None` for a code not known here.
pub fn canonical(code: &str) -> Option<&'static str> {
    entry(code).map(|(b, ..)| *b)
}

/// `code` names a language at all.
pub fn is_known(code: &str) -> bool {
    !NONE.iter().any(|n| code.trim().eq_ignore_ascii_case(n))
}

/// The two codes name the same language; an unknown one matches only itself.
pub fn same(a: &str, b: &str) -> bool {
    if !is_known(a) || !is_known(b) {
        return false;
    }
    match (canonical(a), canonical(b)) {
        (Some(a), Some(b)) => a == b,
        _ => a.trim().eq_ignore_ascii_case(b.trim()),
    }
}

/// What to call `code`'s language: its English name, or the code itself when not known here.
pub fn name(code: &str) -> Option<&'static str> {
    entry(code).map(|(.., name)| *name)
}

/// The language a word of a file name names: a code in any form, or its English name.
pub fn from_word(word: &str) -> Option<&'static str> {
    canonical(word).or_else(|| {
        LANGUAGES
            .iter()
            .find(|(.., name)| name.eq_ignore_ascii_case(word))
            .map(|(b, ..)| *b)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_b_and_t_forms_and_two_letters_are_one_language() {
        for (b, t, two) in [
            ("fre", "fra", "fr"),
            ("ger", "deu", "de"),
            ("chi", "zho", "zh"),
            ("dut", "nld", "nl"),
            ("cze", "ces", "cs"),
            ("gre", "ell", "el"),
            ("ice", "isl", "is"),
            ("may", "msa", "ms"),
            ("rum", "ron", "ro"),
            ("slo", "slk", "sk"),
            ("per", "fas", "fa"),
            ("arm", "hye", "hy"),
            ("baq", "eus", "eu"),
            ("bur", "mya", "my"),
            ("geo", "kat", "ka"),
            ("mac", "mkd", "mk"),
            ("mao", "mri", "mi"),
            ("alb", "sqi", "sq"),
            ("tib", "bod", "bo"),
            ("wel", "cym", "cy"),
        ] {
            assert!(same(b, t) && same(t, two) && same(two, b), "{b}");
            assert_eq!(canonical(t), Some(b));
        }
        assert!(same("ENG", "en-GB"));
        assert!(!same("eng", "spa"));
        assert!(!same("und", "und"), "undetermined is no language");
        assert!(same("xyz", "XYZ") && !same("xyz", "eng"));
    }

    #[test]
    fn names_both_ways() {
        assert_eq!(name("ger"), Some("German"));
        assert_eq!(name("pt-BR"), Some("Portuguese"));
        assert_eq!(name("qqq"), None);
        assert_eq!(from_word("English"), Some("eng"));
        assert_eq!(from_word("es"), Some("spa"));
        assert_eq!(from_word("forced"), None);
        assert!(!is_known("zxx") && is_known("eng"));
    }
}
