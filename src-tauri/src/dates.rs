//! Aesplin: dates, which MedASR seldom gets right: it wrote "age 226" for "May
//! 2026" and "inimage 212" for "in May 2012". The second typist hears nearly
//! all of them, so its date goes in, and only the date: of "May 2026, Percardo
//! fusion" the rest stays as MedASR wrote it, "pericardial effusion".
//!
//! - A date is a month with a day or a year. "May" and "March" alone are not,
//!   and neither is a year alone: "200 mg" can be heard as "2000 mg", and
//!   "20/20" as "2020".
//! - It goes in with the small word before it if MedASR ran the two together
//!   ("inimage"), but not if any other word would come along.
//! - It doesn't go in where MedASR wrote a date itself, or nothing.
//! - A word that MedASR wrote inside a date and the second typist didn't hear,
//!   as the "at" of "February 20 at 2026", stays, and is only listed.
//! - Nor where one of them wrote a small number after the year: "2020, six" is
//!   "2026", misheard. Those are only listed (`second_opinion`).

use std::ops::Range;

use once_cell::sync::Lazy;
use regex::{Captures, Regex};
use strsim::normalized_levenshtein;

use crate::word_diff::{Difference, Word};

/// What MedASR writes where a date may have been said: a month, what is left
/// of a year ("226", "20/26", "2015"), or a number run into a word ("from224").
/// It learned from texts that had "[Date]" in the place of dates.
static MAYBE_DATE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(?i)^\[date|^\W*(january|february|april|june|july|august|september|october|november|december|(in|of|on|from|since|to|at)\d.*|(?-i:[A-Z]?[a-z]{2,}\d.*)|(19|20)\d\d|2\d\d|20[./:]\d.*)\W*$",
    )
    .unwrap()
});
static MONTH: Lazy<Regex> = Lazy::new(|| {
    Regex::new("^(january|february|march|april|may|june|july|august|september|october|november|december|jan|feb|apr|aug|sept?|oct|nov|dec)$")
        .unwrap()
});
static YEAR: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(19[3-9]|20[0-4])\d$").unwrap());
static DAY: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(0?[1-9]|[12]\d|3[01])$").unwrap());
/// The end of a year that was taken for a number of its own.
static END_OF_YEAR: Lazy<Regex> =
    Lazy::new(|| Regex::new("^([1-9]|one|two|too|three|four|five|six|seven|eight|nine)$").unwrap());
/// Can come along with a date.
static SMALL: Lazy<Regex> = Lazy::new(|| {
    Regex::new("^(in|on|of|from|for|since|to|at|by|the|until|till|before|after|and)$").unwrap()
});

const UNITS: [&str; 19] = [
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const DAYS: [&str; 19] = [
    "first",
    "second",
    "third",
    "fourth",
    "fifth",
    "sixth",
    "seventh",
    "eighth",
    "ninth",
    "tenth",
    "eleventh",
    "twelfth",
    "thirteenth",
    "fourteenth",
    "fifteenth",
    "sixteenth",
    "seventeenth",
    "eighteenth",
    "nineteenth",
];
/// A day and a year in words, after a month: "May twenty-first, twenty twenty
/// five".
static IN_WORDS: Lazy<Regex> = Lazy::new(|| {
    let (month, units, days) = (MONTH.as_str(), UNITS.join("|"), DAYS.join("|"));
    let month = month.trim_matches(['^', '$']);
    Regex::new(&format!(
        r"(?i)\b{month}(?:(\.? )(?:(twenty|thirty)[ -])?({days}|twentieth|thirtieth)\b)?(?:(,? )twenty (?:(twenty)[ -])?({units}|twenty)\b)?"
    ))
    .unwrap()
});

/// The number of a word in `list`, such as 21 for "twenty" and "first".
fn number(tens: Option<&str>, word: &str, list: &[&str]) -> usize {
    let tens = match tens.map(str::to_lowercase).as_deref() {
        Some("twenty") => 20,
        Some("thirty") => 30,
        _ => 0,
    };
    tens + match word.to_lowercase().as_str() {
        "twenty" | "twentieth" => 20,
        "thirtieth" => 30,
        word => list.iter().position(|w| *w == word).map_or(0, |at| at + 1),
    }
}

/// The second typist writes the days and years of short texts in words. Here
/// they are in digits, as MedASR writes them.
pub fn in_digits(heard: &str) -> String {
    let digits = |found: &Captures| {
        let part = |i: usize| found.get(i).map(|part| part.as_str());
        let mut text = found[1].to_string();
        if let (Some(space), Some(day)) = (part(2), part(4)) {
            text += &format!("{space}{}", number(part(3), day, &DAYS));
        }
        if let (Some(space), Some(year)) = (part(5), part(7)) {
            text += &format!("{space}20{}", number(part(6), year, &UNITS));
        }
        text
    };
    IN_WORDS.replace_all(heard, digits).into_owned()
}

/// MedASR writes some days in words: "March third" is March 3.
pub fn compare_in_digits(typed: &mut [Word]) {
    for i in 1..typed.len() {
        let day = number(None, &typed[i].key, &DAYS);
        if day > 0 && MONTH.is_match(&typed[i - 1].key) {
            typed[i].key = day.to_string();
        }
    }
}

/// Which words may have been a date. Not those of one that has its year.
pub fn maybe_dates(typed: &[Word]) -> Vec<usize> {
    let whole = dates(typed);
    let whole = |i: usize| {
        let mut whole = whole.iter();
        whole.any(|date| date.contains(&i) && year_of(typed, date).is_some())
    };
    let number_next = |i: usize| {
        let next: Option<&Word> = typed.get(i + 1);
        next.is_some_and(|word| word.key.starts_with(|c: char| c.is_ascii_digit()))
    };
    let maybe = |&i: &usize| {
        let month = MONTH.is_match(&typed[i].key) && number_next(i);
        (month || MAYBE_DATE.is_match(typed[i].text)) && !whole(i)
    };
    (0..typed.len()).filter(maybe).collect()
}

/// The dates in a text: "May 2026", "March 3, 2026", "3 March".
fn dates(words: &[Word]) -> Vec<Range<usize>> {
    let is = |i: usize, what: &Regex| words.get(i).is_some_and(|word| what.is_match(&word.key));
    let months = (0..words.len()).filter(|&i| is(i, &MONTH));
    let date = |month: usize| {
        let start = month - usize::from(month > 0 && is(month - 1, &DAY));
        let mut end = month + 1;
        if start == month && is(end, &DAY) {
            end += 1;
        }
        let of = words.get(end).is_some_and(|word| word.key == "of");
        let year = end + usize::from(of);
        if is(year, &YEAR) {
            end = year + 1;
        }
        (end - start > 1).then_some(start..end)
    };
    months.filter_map(date).collect()
}

fn year_of<'a>(words: &'a [Word], date: &Range<usize>) -> Option<&'a str> {
    let last = &*words[date.end - 1].key;
    YEAR.is_match(last).then_some(last)
}

/// A difference, and whether the second typist heard a date there.
pub struct Part {
    pub place: Difference,
    pub date: bool,
}

/// Cuts each difference where a date was heard, so that the words beside the
/// date are a difference of their own.
pub fn apart(typed: &[Word], heard: &[Word], differ: Vec<Difference>) -> Vec<Part> {
    let dates = dates(heard);
    let mut parts = Vec::new();
    for (a, b) in differ {
        let mut dates = dates.iter();
        let Some(date) = dates.find(|date| date.start < b.end && b.start < date.end) else {
            let place = (a, b);
            parts.push(Part { place, date: false });
            continue;
        };
        let (x, y) = date_in(typed, heard, date, &a, &b);
        let before = (a.start..x.start, b.start..y.start);
        let after = (x.end..a.end, y.end..b.end);
        for (place, date) in [(before, false), ((x, y), true), (after, false)] {
            if !place.0.is_empty() || !place.1.is_empty() {
                parts.push(Part { place, date });
            }
        }
    }
    parts
}

/// The part of the difference between `a` and `b` that is the date.
fn date_in(
    typed: &[Word],
    heard: &[Word],
    date: &Range<usize>,
    a: &Range<usize>,
    b: &Range<usize>,
) -> Difference {
    let (mut a, mut b) = (a.clone(), b.clone());
    // Words beside the date that are nearly the same belong together. The last
    // one is what MedASR wrote for the date: "sinceJy".
    while b.end > date.end && a.len() > 1 && alike(&typed[a.end - 1], &heard[b.end - 1]) {
        (a.end, b.end) = (a.end - 1, b.end - 1);
    }
    while b.start < date.start && a.len() > 1 && alike(&typed[a.start], &heard[b.start]) {
        (a.start, b.start) = (a.start + 1, b.start + 1);
    }
    // The date ends with what is left of the year.
    if let Some(year) = year_of(heard, date).filter(|_| b.end > date.end) {
        if let Some(last) = a.clone().rfind(|&i| left_of(&typed[i], year)) {
            (a.end, b.end) = (last + 1, date.end);
        }
    }
    (a, b)
}

/// "Effusion" and "fusion", but not with a number.
fn alike(a: &Word, b: &Word) -> bool {
    let number = |word: &Word| word.key.contains(|c: char| c.is_ascii_digit());
    !number(a) && !number(b) && normalized_levenshtein(&a.key, &b.key) >= 0.6
}

/// Whether the digits of `word` are among those of `year`, in order.
fn left_of(word: &Word, year: &str) -> bool {
    let mut digits = word.key.chars().filter(char::is_ascii_digit).peekable();
    let mut year = year.chars();
    digits.peek().is_some() && digits.all(|digit| year.any(|c| c == digit))
}

/// Whether the date that was heard at this place can go in.
pub fn goes_in(typed: &[Word], heard: &[Word], (a, b): &Difference) -> bool {
    let touches =
        |date: &Range<usize>, part: &Range<usize>| date.start < part.end && part.start < date.end;
    let heard_dates = dates(heard);
    let mut there = heard_dates.iter().filter(|date| touches(date, b));
    let (Some(date), None) = (there.next(), there.next()) else {
        return false;
    };
    let own = dates(typed).iter().any(|own| {
        // "November 22" for "November 2022" isn't one, nor "November 20 first".
        let broken =
            own.end < a.end || year_of(heard, date).is_some() && year_of(typed, own).is_none();
        touches(own, a) && !broken
    });
    let end_of_year = |word: Option<&Word>| word.is_some_and(|w| END_OF_YEAR.is_match(&w.key));
    let misheard = year_of(heard, date).is_some_and(|year| year.ends_with('0'))
        && (end_of_year(heard.get(date.end))
            || end_of_year(typed.get(a.end))
            || a.len() > 1 && end_of_year(typed.get(a.end - 1)));
    let mut beside = b.clone().filter(|i| !date.contains(i));
    !a.is_empty()
        && !b.is_empty()
        && !own
        && !misheard
        && beside.all(|i| SMALL.is_match(&heard[i].key))
        && !typed[a.clone()].iter().any(|word| word.command)
}

/// The date as it is typed in the place of `old`: as it was heard, with the
/// full stop or comma that MedASR has after it.
pub fn dressed_as(old: &str, new: &[Word]) -> String {
    let words: Vec<&str> = new.iter().map(|word| word.text).collect();
    let mut text = words.join(" ");
    text.truncate(text.trim_end_matches(|c: char| !c.is_alphanumeric()).len());
    let small = new.first().is_some_and(|word| SMALL.is_match(&word.key));
    if !old.starts_with(char::is_uppercase) && small {
        text = text[..1].to_lowercase() + &text[1..];
    }
    let end = old
        .rfind(|c| !".,;:".contains(c))
        .map_or(0, |last| last + 1);
    text + old.get(end..).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::garbled_words::{fill_in, RealWords};
    use crate::word_diff::typed_words;

    fn filled(typed: &str, heard: &str) -> String {
        let mut words: Vec<String> = typed.split_whitespace().map(str::to_string).collect();
        fill_in(&mut words, heard, &RealWords::with([]), |_| true);
        words.retain(|word| !word.is_empty());
        words.join(" ")
    }

    #[test]
    fn a_date_goes_in_alone() {
        for (typed, heard, expected) in [
            (
                "Compared to age 226 pericardial effusion appears larger",
                "Compared to May 2026, Percardo fusion appears larger.",
                "Compared to May 2026 pericardial effusion appears larger",
            ),
            // With the word that was run into it.
            (
                "was surgically removed inimage 212 and the",
                "was surgically removed in May 2012, and the",
                "was surgically removed in May 2012 and the",
            ),
            (
                "Icept number 2008. Breast cancer",
                "In September 2008, breast cancer",
                "In September 2008. Breast cancer",
            ),
            (
                "to the room onDcember 15212 with sudden",
                "to the room on December 15, 2012, with sudden",
                "to the room on December 15, 2012 with sudden",
            ),
            (
                "sonography on [Dateed 203 where a mass",
                "sonography on 25th October 2013, where a mass",
                "sonography on 25th October 2013 where a mass",
            ),
            (
                "sinceJy she has been free of anjina",
                "Since January 2023, she has been free of angina.",
                "since January 2023 she has been free of angina",
            ),
            (
                "Echocardiogram fromJy 2024 showed",
                "Echocardiogram from January 2024 showed",
                "Echocardiogram from January 2024 showed",
            ),
            // Only the month, or only the year, was wrong.
            (
                "In lar 2015, an MRI",
                "In March 2015, an MRI",
                "In March 2015, an MRI",
            ),
            (
                "from November 20/22 {period}",
                "From November 2022, period.",
                "from November 2022 {period}",
            ),
            (
                "to November 22 the effusion",
                "To November 2022, the effusion",
                "to November 2022 the effusion",
            ),
            // The second typist wrote it in words.
            (
                "he was seen on Febray 20 first.",
                "He was seen on February twenty-first.",
                "he was seen on February 21.",
            ),
            (
                "on November 20 first 20/24 it",
                "On November twenty first, twenty twenty four, it",
                "on November 21, 2024 it",
            ),
            (
                "an echo ofDate 2018 showed",
                "An echo of April fifth, twenty eighteen showed",
                "an echo of April 5 2018 showed",
            ),
            // MedASR wrote a word more inside it, which stays. Real dictations.
            (
                "seen on Febriy 20 at 2026 for chest pain",
                "seen on February 20, 2026, for chest pain.",
                "seen on February 20 at 2026 for chest pain",
            ),
            (
                "seen on Febriy 20 at 2026 for chest pain",
                "seen on February twentieth, 2026, for chest pain.",
                "seen on February 20 at 2026 for chest pain",
            ),
            // A garbled word beside it goes in as well.
            (
                "in image 2024 anjina was worse",
                "In May 2024 angina was worse.",
                "in May 2024 angina was worse",
            ),
        ] {
            assert_eq!(filled(typed, heard), expected);
        }
    }

    #[test]
    fn the_rest_is_left_alone() {
        for (typed, heard) in [
            // A year or a number alone.
            ("take 200 mg daily", "Take 2000 mg daily."),
            (
                "acuity was 20/20 in the right eye",
                "Acuity was 2020 in the right eye.",
            ),
            ("he may need 20 more", "He may need 30 more."),
            // MedASR has a date there, or nothing.
            ("since March 2025 he is well", "Since May 2025, he is well."),
            ("on March 3 he fell", "On March 5th, he fell."),
            ("on March third he fell", "On March 3rd, he fell."),
            ("on May 12 he fell", "On May twelfth, he fell."),
            ("an echo from showed", "An echo from May 2024 showed."),
            // The second typist heard nothing for a word inside the date.
            ("on February 20 at 2026 he", "On February 20, 2026, he"),
            ("in May of the 2026 he", "In May 2026, he"),
            // "2022", misheard by both.
            (
                "since age 20/20. Two, she is well",
                "Since May 2020, she is well.",
            ),
            (
                "compared to age 22 effusion",
                "Compared to May 2020, six effusion.",
            ),
            // Other words would come along, or dictated punctuation is there.
            (
                "the rate image 2024 showed",
                "The angio rim in May 2024 showed.",
            ),
            ("in {comma} age 226 it", "In a May 2026 it."),
        ] {
            assert_eq!(filled(typed, heard), typed);
        }
    }

    #[test]
    fn it_listens_where_a_date_may_have_been() {
        let typed = "on [Date for age 226, May 5 or from224 20/26. in October but March 2026 \
                     and April 3 2025 he may take 25 mg of 2.5 or 120/80 {comma} 300";
        let typed = typed_words(typed.split_whitespace());
        let found = maybe_dates(&typed).into_iter().map(|i| typed[i].text);
        assert_eq!(
            found.collect::<Vec<_>>(),
            ["[Date", "226,", "May", "from224", "20/26.", "October"]
        );
    }
}
