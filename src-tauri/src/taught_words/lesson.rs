//! Aesplin: which recordings teach a word (see `teach`).
//!
//! - It is said alone until two recordings sound the same (`SAME`), so one
//!   with a cough in it doesn't count. Where in a recording the word lies
//!   isn't certain, so all likely places are compared.
//! - Then it is read out in `SENTENCES` sentences, because a word sounds
//!   different in running speech. It is found in them by the two recordings.
//!   If it sounds different each time (`STEADY`), there are up to `MOST`.
//! - At the end the ear listens to all of them once more, joined into one.
//!   What it hears of a word depends a little on what is said around it, and
//!   this comes closer to how the word sounds in a dictation.

use std::ops::Range;

use anyhow::{Context, Result};

use super::list::TaughtWord;
use super::sound_print::{Heard, Take};
use super::teach::TeachProblem;
use crate::audio_toolkit::constants::WHISPER_SAMPLE_RATE;

/// How often it is said alone, then read in a sentence.
const ALONE: usize = 2;
const SENTENCES: usize = 2;
/// How alike the recordings have to be to each other, on average. If they are
/// less so, the word is easily missed later, and more takes of it help.
const STEADY: f32 = 0.75;
const MOST: usize = 4;
/// How alike two recordings of the word alone have to be.
const SAME: f32 = 0.55;
/// How alike the word in a sentence has to be to those. That is less, because
/// it is known to be in there.
const IN_SENTENCE: f32 = 0.31;

/// How sure it has to be that something is speech, and how long a pause can
/// be inside the word (in frames), for the places where the word may lie.
/// Noise is easily taken for speech at the first level, and a soft sound for
/// a pause at the last.
const LEVELS: [f32; 3] = [0.0, 1.0, 2.0];
const PAUSES: [usize; 2] = [10, 2];
/// A shorter sound is a click, not a word.
const SHORTEST: f32 = 0.15;
/// The silence between two joined recordings, in seconds.
const BETWEEN: f32 = 0.2;

/// Where a word was said in a recording.
#[derive(Clone)]
struct Place {
    at: Range<f32>,
    take: Take,
}

/// A recording, and the places where the word may lie in it.
struct Said {
    audio: Vec<f32>,
    places: Vec<Place>,
}

pub struct Lesson {
    pub text: String,
    /// The word said alone. Once two of them agree the others are gone, and
    /// each has one place left.
    alone: Vec<Said>,
    agree: bool,
    sentences: Vec<Said>,
}

impl Lesson {
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_string(),
            alone: Vec::new(),
            agree: false,
            sentences: Vec::new(),
        }
    }

    /// Good recordings so far.
    pub fn said(&self) -> usize {
        let alone = if self.agree {
            ALONE
        } else {
            self.alone.len().min(1)
        };
        alone + self.sentences.len()
    }

    pub fn done(&self) -> bool {
        let read = self.sentences.len();
        read >= MOST || read >= SENTENCES && self.steady()
    }

    /// Whether the word sounded much the same each time.
    fn steady(&self) -> bool {
        let takes: Vec<Take> = self.good().map(|(_, place)| place.take.clone()).collect();
        let alike = (0..takes.len()).map(|one| {
            let mut others = takes.clone();
            others.remove(one).alike_to(&others)
        });
        alike.sum::<f32>() >= STEADY * takes.len() as f32
    }

    /// The last sentence has to be read again.
    pub fn forget_last(&mut self) {
        self.sentences.pop();
    }

    /// The good recordings, each with the word's place.
    fn good(&self) -> impl Iterator<Item = (&[f32], &Place)> {
        let good = self.alone.iter().chain(&self.sentences);
        good.map(|said| (&*said.audio, &said.places[0]))
    }

    /// The word, to keep. `hear` is the ear.
    pub fn learned(&self, hear: impl FnOnce(&[f32]) -> Result<Heard>) -> Result<TaughtWord> {
        let silence = (BETWEEN * WHISPER_SAMPLE_RATE as f32) as usize;
        let mut joined = Vec::new();
        let mut places = Vec::new();
        for (audio, place) in self.good() {
            let earlier = joined.len() as f32 / WHISPER_SAMPLE_RATE as f32;
            places.push(place.at.start + earlier..place.at.end + earlier);
            joined.extend_from_slice(audio);
            joined.resize(joined.len() + silence, 0.0);
        }
        let heard = hear(&joined)?;
        let takes = places.iter().map(|place| heard.take(place));
        Ok(TaughtWord {
            text: self.text.clone(),
            takes: takes.collect::<Option<_>>().context("nothing heard")?,
        })
    }

    /// Takes in one more recording. `heard` is what the ear heard in it.
    pub fn listen(&mut self, audio: Vec<f32>, heard: &Heard) -> Result<(), TeachProblem> {
        let place = |at: Range<f32>| {
            let take = heard.take(&at)?;
            Some(Place { at, take })
        };
        if self.agree {
            let known: Vec<Take> = self.good().map(|(_, place)| place.take.clone()).collect();
            let found = heard.find(&[(&self.text, &known)], IN_SENTENCE);
            let best = found.iter().max_by(|a, b| a.alike.total_cmp(&b.alike));
            let best = best.and_then(|best| place(best.start..best.end));
            let places = vec![best.ok_or(TeachProblem::NotInSentence)?];
            self.sentences.push(Said { audio, places });
            return Ok(());
        }

        let mut speech: Vec<Range<f32>> = Vec::new();
        for level in LEVELS {
            for pause in PAUSES {
                speech.extend(heard.speech(level, pause));
            }
        }
        speech.retain(|at| at.end - at.start >= SHORTEST);
        let places: Vec<Place> = speech.into_iter().filter_map(place).collect();
        if places.is_empty() {
            return Err(TeachProblem::Nothing);
        }
        // The longest that sounds the same in both, so that nothing is cut off.
        let mut best: Option<(f32, usize, Place, Place)> = None;
        for (other, said) in self.alone.iter().enumerate() {
            for (a, b) in said
                .places
                .iter()
                .flat_map(|a| places.iter().map(move |b| (a, b)))
            {
                let length = a.at.end - a.at.start + b.at.end - b.at.start;
                let longer = best.as_ref().is_none_or(|(longest, ..)| length > *longest);
                if longer && a.take.alike(&b.take) >= SAME {
                    best = Some((length, other, a.clone(), b.clone()));
                }
            }
        }
        let Some((_, other, a, b)) = best else {
            self.alone.push(Said { audio, places });
            return match self.alone.len() {
                1 => Ok(()),
                _ => Err(TeachProblem::Different),
            };
        };
        let twin = self.alone.swap_remove(other).audio;
        self.alone = [(twin, a), (audio, b)]
            .map(|(audio, place)| Said {
                audio,
                places: vec![place],
            })
            .into();
        self.agree = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::sound_print::tests::recording;
    use super::*;
    use TeachProblem::*;

    /// The word that is taught, and other sounds.
    const WORD: (u32, usize) = (1, 16);
    const COUGH: (u32, usize) = (2, 12);
    const PAUSE: (u32, usize) = (0, 20);

    /// Sounds that a fake ear can tell apart: every sample of a sound is its
    /// number.
    fn audio(sounds: &[(u32, usize)]) -> Vec<f32> {
        let samples = |&(seed, frames): &(u32, usize)| vec![seed as f32; frames * 640];
        sounds.iter().flat_map(samples).collect()
    }

    fn hear(audio: &[f32]) -> Heard {
        let sounds = audio.chunk_by(|a, b| a == b);
        let sounds: Vec<(u32, usize)> = sounds.map(|s| (s[0] as u32, s.len() / 640)).collect();
        recording(&sounds)
    }

    fn say(lesson: &mut Lesson, sounds: &[(u32, usize)]) -> Result<(), TeachProblem> {
        let audio = audio(sounds);
        let heard = hear(&audio);
        lesson.listen(audio, &heard)
    }

    fn alone(sound: (u32, usize)) -> [(u32, usize); 3] {
        [PAUSE, sound, PAUSE]
    }

    fn in_a_sentence(sound: (u32, usize)) -> [(u32, usize); 5] {
        [PAUSE, (7, 30), sound, (8, 25), PAUSE]
    }

    /// Whether all that is kept is the word.
    fn is_the_word(learned: &TaughtWord) -> bool {
        let heard = hear(&audio(&alone(WORD)));
        let word = heard.take(&heard.speech(0.0, 10)[0]).unwrap();
        learned.takes.iter().all(|take| take.alike(&word) > SAME)
    }

    #[test]
    fn four_good_recordings_teach_a_word() {
        let mut lesson = Lesson::new("Zednik");
        for n in 1..=4 {
            assert!(!lesson.done());
            let said = match n {
                1 | 2 => say(&mut lesson, &alone(WORD)),
                _ => say(&mut lesson, &in_a_sentence(WORD)),
            };
            assert_eq!((said, lesson.said()), (Ok(()), n));
        }
        assert!(lesson.done());
        let word = lesson.learned(|audio| Ok(hear(audio))).unwrap();
        assert_eq!((word.text.as_str(), word.takes.len()), ("Zednik", 4));
        assert!(is_the_word(&word));
    }

    #[test]
    fn a_word_that_sounds_different_each_time_is_read_more_often() {
        let mut lesson = Lesson::new("Zednik");
        while !lesson.done() {
            // Its end changes.
            let word = [WORD, (21 + lesson.said() as u32, 14)];
            let recording = match lesson.said() {
                0 | 1 => [&[PAUSE], &word[..], &[PAUSE]].concat(),
                _ => [&[PAUSE, (7, 30)], &word[..], &[(8, 25), PAUSE]].concat(),
            };
            assert_eq!(say(&mut lesson, &recording), Ok(()));
        }
        assert!((5..=6).contains(&lesson.said()));
    }

    #[test]
    fn a_bad_recording_does_not_count() {
        let lesson = &mut Lesson::new("Zednik");
        assert_eq!(say(lesson, &[(0, 60)]), Err(Nothing));
        assert_eq!(lesson.said(), 0);
        // The first was the bad one: the next two agree.
        assert_eq!(say(lesson, &alone(COUGH)), Ok(()));
        assert_eq!(say(lesson, &alone(WORD)), Err(Different));
        assert_eq!(lesson.said(), 1);
        assert_eq!(say(lesson, &alone(WORD)), Ok(()));
        assert_eq!(lesson.said(), 2);
        // The word isn't in the sentence.
        assert_eq!(say(lesson, &in_a_sentence(COUGH)), Err(NotInSentence));
        assert_eq!(lesson.said(), 2);
        assert_eq!(say(lesson, &in_a_sentence(WORD)), Ok(()));
        assert_eq!(say(lesson, &in_a_sentence(WORD)), Ok(()));
        let word = lesson.learned(|audio| Ok(hear(audio))).unwrap();
        assert_eq!(word.takes.len(), 4);
        assert!(is_the_word(&word));
    }
}
