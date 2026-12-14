//! Turns MedASR's raw output into chart-ready text.
//!
//! MedASR writes spoken dictation commands literally: "{period}", "{comma}",
//! "{new paragraph}", and section headings in square brackets such as
//! "[IMPRESSION]". Google publishes no closed list of these, so this module
//! maps the common ones (from Google's training-data frequency table and
//! real dictations) and drops any command it does not recognise.
//!
//! Rules:
//! - Only punctuation that came from a spoken command is re-spaced and
//!   capitalised after. Text the model wrote itself ("b.i.d.", "e.g.",
//!   "10:30") is left exactly as it was.
//! - Headings are kept as plain text ("[IMPRESSION]" -> "IMPRESSION").
//! - A one-word tag with a lower-case letter in it is not a heading and
//!   becomes "___", closed or not: "[unintelligible]", "[MedPsionNe]",
//!   "[Medicith". MedASR was trained on recordings with names removed, and
//!   writes these, often garbled, where a doctor's name was dictated. The
//!   name itself was never transcribed, so the blank shows the doctor where
//!   to type it. Headings come in capitals and are kept.
//! - Spoken "dot" / "point" join their neighbours ("5 point 5" -> "5.5").
//! - A command cut off by the end of a recording ("{questiona") is completed
//!   when it is unambiguous, otherwise dropped.
//! - Line breaks are kept, including a trailing "new paragraph", so the next
//!   dictation starts on a new paragraph.
//! - "Number one, ... Number two, ..." becomes a numbered list, one item per
//!   line (see `spoken_lists`).
//!
//! The rules were first written and tested in the Python prototype; the
//! tests at the bottom are the same cases.

use once_cell::sync::Lazy;
use regex::{Captures, Regex};

/// Stands in for a dot that joins its neighbours with no spaces (2.5, .bat).
const JOIN_DOT: &str = "\u{0}";

/// Spoken command -> replacement. Keys are lower case, single-spaced.
static TOKEN_MAP: &[(&str, &str)] = &[
    ("period", "."),
    ("full stop", "."),
    ("fullstop", "."),
    ("dot", JOIN_DOT),
    ("point", JOIN_DOT),
    ("decimal point", JOIN_DOT),
    ("decimal", JOIN_DOT),
    ("comma", ","),
    ("colon", ":"),
    ("semicolon", ";"),
    ("semi colon", ";"),
    ("question mark", "?"),
    ("exclamation mark", "!"),
    ("exclamation point", "!"),
    ("hyphen", "-"),
    ("dash", " - "),
    ("slash", "/"),
    ("forward slash", "/"),
    ("open paren", " ("),
    ("open parenthesis", " ("),
    ("left paren", " ("),
    // Dragon's "open bracket" / "close bracket" give round brackets too.
    ("open bracket", " ("),
    ("left bracket", " ("),
    ("close paren", ")"),
    ("close parenthesis", ")"),
    ("right paren", ")"),
    ("close bracket", ")"),
    ("right bracket", ")"),
    ("percent", "%"),
    ("percent sign", "%"),
    ("new line", "\n"),
    ("newline", "\n"),
    ("next line", "\n"),
    ("new paragraph", "\n\n"),
    ("next paragraph", "\n\n"),
    ("paragraph", "\n\n"),
];

/// Punctuation that gets a space after it when it came from a command, so
/// "word{period}next" still reads "word. Next".
const CLOSING_PUNCT: &[&str] = &[".", ",", ":", ";", "?", "!"];
/// Command values after which the next letter is capitalised.
pub(crate) const SENTENCE_END: &[&str] = &[".", "?", "!", "\n", "\n\n"];

static SPECIAL_TOKENS: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)</?s>|<pad>|<unk>|<epsilon>|<blank>").unwrap());
static BRACED_TOKEN: Lazy<Regex> = Lazy::new(|| Regex::new(r"\{\s*([A-Za-z _\-]+?)\s*\}").unwrap());
static HEADER_TOKEN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\[\s*([^\[\]\{\}\n]{1,60}?)\s*\]").unwrap());
/// Typed where MedASR wrote a tag instead of a name.
const NAME_GAP: &str = "___";
/// A name tag MedASR never closed: "[MedicalProfessionalame in clinic".
static UNCLOSED_NAME_TAG: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\[[A-Za-z]*[a-z][A-Za-z]*").unwrap());
static UNCLOSED_TOKEN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"([\{\[])\s*([A-Za-z _\-]*)$").unwrap());
static TOKEN_RUN: Lazy<Regex> = Lazy::new(|| Regex::new(r"((?:\{[^{}\n]*\}\s*)+)([a-z])").unwrap());
static TOKEN_IN_RUN: Lazy<Regex> = Lazy::new(|| Regex::new(r"\{([^{}\n]*)\}").unwrap());
static SPACES: Lazy<Regex> = Lazy::new(|| Regex::new(r"[ \t]+").unwrap());
static SPACES_AROUND_NEWLINE: Lazy<Regex> = Lazy::new(|| Regex::new(r" *\n *").unwrap());
static SPACE_BEFORE_PUNCT: Lazy<Regex> = Lazy::new(|| Regex::new(r" +([.,:;?!)%])").unwrap());
static SPACE_AFTER_OPEN_PAREN: Lazy<Regex> = Lazy::new(|| Regex::new(r"\( +").unwrap());
static REPEATED_PERIODS: Lazy<Regex> = Lazy::new(|| Regex::new(r"\.{2,}").unwrap());
/// A heading already ends in a colon, and people say "colon" after it too.
static REPEATED_COLONS: Lazy<Regex> = Lazy::new(|| Regex::new(r":(?:[ \t]*:)+").unwrap());
static JOIN_DOT_WITH_SPACE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s*\x00\s*").unwrap());
static TOO_MANY_NEWLINES: Lazy<Regex> = Lazy::new(|| Regex::new(r"\n{3,}").unwrap());
static NON_LETTERS: Lazy<Regex> = Lazy::new(|| Regex::new(r"[^a-z]").unwrap());
static WHITESPACE_RUN: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").unwrap());

/// Whether a model architecture writes MedASR-style commands.
pub fn applies_to_arch(arch: &str) -> bool {
    arch.eq_ignore_ascii_case("medasr")
}

/// The replacement for a spoken command, if it is one we know.
pub(crate) fn token_value(key: &str) -> Option<&'static str> {
    let key = key.to_lowercase().replace(['_', '-'], " ");
    let key = WHITESPACE_RUN.replace_all(key.trim(), " ");
    TOKEN_MAP
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, value)| *value)
}

/// A braced command's replacement. Unknown commands become a space.
fn braced_replacement(key: &str, unknown: &mut Vec<String>) -> String {
    match token_value(key) {
        Some(value) if CLOSING_PUNCT.contains(&value) => format!("{value} "),
        Some(value) => value.to_string(),
        None => {
            unknown.push(key.trim().to_string());
            " ".to_string()
        }
    }
}

/// A heading kept as text: "[IMPRESSION]" -> "IMPRESSION". A bracketed
/// command ("[new paragraph]") is treated like a braced one, and a name
/// tag (one word with a lower-case letter, see the module docs) becomes a blank.
fn heading(name: &str) -> String {
    let spaced = name.replace('_', " ");
    let collapsed = WHITESPACE_RUN.replace_all(&spaced, " ");
    let key = collapsed.trim();
    if let Some(value) = token_value(key) {
        return value.to_string();
    }
    if !key.contains(' ') && key.chars().any(char::is_lowercase) {
        return NAME_GAP.to_string();
    }
    key.to_uppercase()
}

/// Completes a command cut off at the end of a recording, e.g.
/// "{questiona" -> "?". Too short or ambiguous: dropped.
fn complete_cut_off(partial: &str) -> String {
    let typed = NON_LETTERS
        .replace_all(&partial.to_lowercase(), "")
        .to_string();
    let typed_len = typed.chars().count();
    if typed_len < 3 {
        return String::new();
    }
    // Best score per replacement value, so synonyms don't count as a tie.
    let mut best: Vec<(&str, f64)> = Vec::new();
    for (key, value) in TOKEN_MAP {
        let compact: String = key.chars().filter(|c| *c != ' ').take(typed_len).collect();
        let score = strsim::normalized_levenshtein(&typed, &compact);
        match best.iter_mut().find(|(v, _)| v == value) {
            Some(entry) if entry.1 < score => entry.1 = score,
            Some(_) => {}
            None => best.push((value, score)),
        }
    }
    best.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    match best.as_slice() {
        [(value, top), rest @ ..] if *top >= 0.8 => {
            let tied = rest.first().is_some_and(|(_, second)| second == top);
            if tied {
                String::new()
            } else {
                value.to_string()
            }
        }
        _ => String::new(),
    }
}

/// Upper-cases the first character after any leading line breaks.
fn capitalise_first_letter(text: &str) -> String {
    let body = text.trim_start_matches('\n');
    let breaks = &text[..text.len() - body.len()];
    let mut chars = body.chars();
    match chars.next() {
        Some(first) => format!("{breaks}{}{}", first.to_uppercase(), chars.as_str()),
        None => text.to_string(),
    }
}

/// The result of formatting one transcript.
#[derive(Debug, Clone, PartialEq)]
pub struct Formatted {
    pub text: String,
    /// Commands that were dropped because they are not in the map.
    pub unknown_commands: Vec<String>,
}

/// Formats MedASR output. See the module docs for the rules.
pub fn format(raw: &str) -> Formatted {
    let mut unknown = Vec::new();

    let text = SPECIAL_TOKENS.replace_all(raw, " ");
    let text = text.trim_end();

    // A command cut off at the very end of the recording.
    let text = UNCLOSED_TOKEN.replace(text, |caps: &Captures| {
        let name = &caps[2];
        if &caps[1] == "[" {
            if name.trim().is_empty() {
                String::new()
            } else if token_value(name).is_some() {
                heading(name)
            } else {
                // A name tag swallows only its own word, not the words after.
                let (tag, rest) = name.split_once(' ').unwrap_or((name, ""));
                format!("{} {rest}", heading(tag))
            }
        } else {
            complete_cut_off(name)
        }
    });

    // Capitalise the letter after a spoken sentence end or line break,
    // before the commands are replaced and the boundary is lost.
    let text = TOKEN_RUN.replace_all(&text, |caps: &Captures| {
        let ends_sentence = TOKEN_IN_RUN
            .captures_iter(&caps[1])
            .filter_map(|t| token_value(&t[1]))
            .any(|value| SENTENCE_END.contains(&value));
        let letter = &caps[2];
        if ends_sentence {
            format!("{}{}", &caps[1], letter.to_uppercase())
        } else {
            format!("{}{}", &caps[1], letter)
        }
    });

    let text = BRACED_TOKEN.replace_all(&text, |caps: &Captures| {
        braced_replacement(&caps[1], &mut unknown)
    });
    let text = HEADER_TOKEN.replace_all(&text, |caps: &Captures| heading(&caps[1]));
    let text = UNCLOSED_NAME_TAG.replace_all(&text, NAME_GAP);

    // Malformed commands can leave stray braces ("{next} para}graph}").
    let text = text.replace(['{', '}'], "");

    // Tidy spacing around punctuation and line breaks.
    let text = SPACES.replace_all(&text, " ");
    let text = SPACES_AROUND_NEWLINE.replace_all(&text, "\n");
    let text = SPACE_BEFORE_PUNCT.replace_all(&text, "$1");
    let text = SPACE_AFTER_OPEN_PAREN.replace_all(&text, "(");
    let text = REPEATED_PERIODS.replace_all(&text, ".");
    let text = REPEATED_COLONS.replace_all(&text, ":");
    let text = TOO_MANY_NEWLINES.replace_all(&text, "\n\n");

    // Spoken "dot"/"point" joins its neighbours: "2 dot 5" -> "2.5".
    let text = JOIN_DOT_WITH_SPACE.replace_all(&text, ".");

    // Keep line breaks at either end: a "new paragraph" said first or last
    // is how a dictation starts or ends a paragraph. Only spaces are trimmed.
    let text = text.trim_matches(' ');
    // "Number one, ... Number two, ..." becomes a numbered list.
    let text = crate::spoken_lists::format_numbered_lists(text);
    let text = capitalise_first_letter(&text);

    Formatted {
        text,
        unknown_commands: unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(raw: &str) -> String {
        format(raw).text
    }

    #[test]
    fn report_with_headings_from_handy() {
        // The exact output Handy pasted for a test dictation.
        assert_eq!(
            f("[IMPRESSION] {colon} No acute findings {period} {new paragraph} [PLAN] {colon} Start metoprolol 25 mg twice daily {period}</s>"),
            "IMPRESSION: No acute findings.\n\nPLAN: Start metoprolol 25 mg twice daily."
        );
    }

    #[test]
    fn model_written_abbreviations_are_untouched() {
        assert_eq!(
            f("metoprolol 25 mg b.i.d. and e.g. nitrates p.r.n. at 10:30am.</s>"),
            "Metoprolol 25 mg b.i.d. and e.g. nitrates p.r.n. at 10:30am."
        );
    }

    #[test]
    fn spoken_sentence_ends_capitalise_the_next_word() {
        assert_eq!(
            f("no acute findings {period} the heart is normal {question mark} yes{comma}it is"),
            "No acute findings. The heart is normal? Yes, it is"
        );
    }

    #[test]
    fn doubled_period_from_model_and_command() {
        assert_eq!(
            f("findings {colon} normal {period} {new paragraph} lungs are clear. {period}"),
            "Findings: normal.\n\nLungs are clear."
        );
    }

    #[test]
    fn dot_joins_and_cut_off_command_is_completed() {
        assert_eq!(
            f("I always have to run that {dot} bat file and it works locally {questiona-</s>"),
            "I always have to run that.bat file and it works locally?"
        );
    }

    #[test]
    fn spoken_decimal_point() {
        assert_eq!(
            f("ejection fraction 5 {point} 5 {period}"),
            "Ejection fraction 5.5."
        );
    }

    #[test]
    fn trailing_new_paragraph_is_kept() {
        assert_eq!(f("plan {colon} {new paragraph}</s>"), "Plan:\n\n");
        assert_eq!(f("findings {new parag</s>"), "Findings\n\n");
    }

    #[test]
    fn cut_off_period_and_heading() {
        assert_eq!(f("no acute findings {perio</s>"), "No acute findings.");
        assert_eq!(f("normal {period} [IMPRESS</s>"), "Normal. IMPRESS");
    }

    #[test]
    fn ambiguous_or_short_cut_off_commands_are_dropped() {
        // "new" could be a new line or a new paragraph.
        assert_eq!(f("stable {new"), "Stable");
        assert_eq!(f("stable {pe"), "Stable");
    }

    #[test]
    fn unknown_commands_are_dropped_and_reported() {
        let out = format("stable {end of dictation}");
        assert_eq!(out.text, "Stable");
        assert_eq!(out.unknown_commands, vec!["end of dictation".to_string()]);
    }

    #[test]
    fn malformed_braces_do_not_leak() {
        assert_eq!(f("normal {period} {next} para}graph}"), "Normal. Paragraph");
    }

    #[test]
    fn name_tags_become_a_blank() {
        // What MedASR wrote for "Dr. Smith", "Dr. Patel" and "Dr. Nguyen".
        let cases = [
            (
                "I am going to contact Dr. [Medicith",
                "I am going to contact Dr. ___",
            ),
            (
                "I am going to contact Dr. [unintelligible]",
                "I am going to contact Dr. ___",
            ),
            (
                "I am going to contact Dr. [MedicalsNam",
                "I am going to contact Dr. ___",
            ),
            (
                "seen by Dr. [MedicalProfessionalame in clinic today",
                "Seen by Dr. ___ in clinic today",
            ),
            (
                "referred by Dr. [MedPsionNe] for chest pain",
                "Referred by Dr. ___ for chest pain",
            ),
            // Headings come in capitals and stay, whole or cut off.
            ("[IMPRESSION] {colon} stable", "IMPRESSION: stable"),
            ("normal {period} [IMPRESS", "Normal. IMPRESS"),
            ("[new paragraph] seen today", "\n\nSeen today"),
        ];
        for (raw, expected) in cases {
            assert_eq!(f(raw), expected, "{raw}");
        }
    }

    #[test]
    fn multi_word_headings() {
        assert_eq!(
            f("[PAST MEDICAL HISTORY] {colon} hypertension {comma} diabetes {period}"),
            "PAST MEDICAL HISTORY: hypertension, diabetes."
        );
    }

    #[test]
    fn plain_text_passes_through() {
        assert_eq!(
            f("I am going to prescribe the patient Entresto and metoprolol 25 mg twice daily and watch for hypotension."),
            "I am going to prescribe the patient Entresto and metoprolol 25 mg twice daily and watch for hypotension."
        );
    }

    #[test]
    fn parentheses_and_percent() {
        assert_eq!(
            f("mild cardiomegaly {open paren} stable {close paren} {period} ef 55 {percent} {period}"),
            "Mild cardiomegaly (stable). Ef 55%."
        );
    }

    #[test]
    fn lone_new_paragraph_produces_a_break() {
        assert_eq!(f("{new paragraph}</s>"), "\n\n");
    }

    #[test]
    fn leading_new_paragraph_is_kept_and_text_capitalised() {
        assert_eq!(
            f("{new paragraph} findings {colon} normal"),
            "\n\nFindings: normal"
        );
    }

    #[test]
    fn empty_input() {
        assert_eq!(f(""), "");
        assert_eq!(f("</s>"), "");
    }

    #[test]
    fn catalog_offers_the_medasr_id_the_interface_downloads() {
        // Keep in step with MODEL_ID in src/aesplin/strings.ts.
        let desc = crate::catalog::CATALOG
            .iter()
            .find(|d| d.id == "handy-computer/medasr-gguf/medasr-Q8_0.gguf")
            .expect("MedASR Q8_0 is in the bundled catalog");
        assert!(crate::catalog::mirror_fallbacks(&desc.id).len() > 0);
    }

    #[test]
    fn arch_check() {
        assert!(applies_to_arch("medasr"));
        assert!(applies_to_arch("MedASR"));
        assert!(!applies_to_arch("whisper"));
    }

    #[test]
    fn spoken_brackets() {
        assert_eq!(
            f("ejection fraction {open bracket} 55 {percent} {close bracket} is normal {period}"),
            "Ejection fraction (55%) is normal."
        );
        assert_eq!(
            f("aspirin {left bracket} 81 mg {right bracket} daily"),
            "Aspirin (81 mg) daily"
        );
    }

    #[test]
    fn spoken_colon_after_a_heading_is_not_doubled() {
        // Seen on Windows: "Impression colon no acute findings period".
        assert_eq!(
            format("[IMPRESSION] {colon} no acute findings {period}").text,
            "IMPRESSION: no acute findings."
        );
        assert_eq!(
            format("[IMPRESSION] {colon} {colon} stable").text,
            "IMPRESSION: stable"
        );
        // Times and ratios are untouched.
        assert_eq!(format("at 10:30 {period}").text, "At 10:30.");
    }

    #[test]
    fn spoken_numbered_list_under_a_heading() {
        // AJ's example: "PLAN: Number one, do this. Number two, do that."
        assert_eq!(
            f("[PLAN] {colon} number one {comma} do this {period} number two {comma} do that {period}</s>"),
            "PLAN:\n1. Do this.\n2. Do that."
        );
        assert_eq!(
            f("plan {colon} number 1 start aspirin {period} number 2 repeat echo {period}"),
            "Plan:\n1. Start aspirin.\n2. Repeat echo."
        );
        assert_eq!(
            f("number of vessels {colon} three {period}"),
            "Number of vessels: three."
        );
    }

    #[test]
    fn spoken_numbered_list_with_new_lines() {
        // Items ended with "new line" instead of "period".
        assert_eq!(
            f("[PLAN] {colon} number one {comma} do this {new line} number two {comma} do that {new line}</s>"),
            "PLAN:\n1. Do this\n2. Do that\n"
        );
    }
}
