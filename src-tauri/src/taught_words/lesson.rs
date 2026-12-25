//! Aesplin: which recordings teach a word (see `teach`).
//!
//! - It is said alone until two recordings sound the same (`SAME`), so one
//!   with a cough in it doesn't count.
//! - Then it is read out in `SENTENCES` sentences, because a word sounds
//!   different in running speech. It is found in them by the two recordings.

use std::ops::Range;

use super::sound_print::{Heard, Take};
use super::teach::TeachProblem;
use super::TaughtWord;

/// How often it is said alone, then read in a sentence.
const ALONE: usize = 2;
const SENTENCES: usize = 2;
/// How alike two recordings of the word alone have to be.
const SAME: f32 = 0.65;
/// How alike the word in a sentence has to be to those.
const IN_SENTENCE: f32 = 0.6;

/// A pause this long, in seconds, can be inside a word said alone.
const PAUSE: f32 = 0.4;
/// A shorter sound is a click, not a word.
const SHORTEST: f32 = 0.15;

pub struct Lesson {
    pub text: String,
    /// The word said alone. The last two sound the same once `agree` is set.
    alone: Vec<Take>,
    agree: bool,
    sentences: Vec<Take>,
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
        self.sentences.len() == SENTENCES
    }

    /// The word, to keep.
    pub fn learned(self) -> TaughtWord {
        TaughtWord {
            text: self.text,
            takes: [self.alone, self.sentences].concat(),
        }
    }

    /// Takes in one more recording.
    pub fn listen(&mut self, heard: &Heard) -> Result<(), TeachProblem> {
        if self.agree {
            let known = [&*self.alone, &*self.sentences].concat();
            let found = heard.find(&[&known], IN_SENTENCE);
            let best = found.iter().max_by(|a, b| a.alike.total_cmp(&b.alike));
            let place = best.ok_or(TeachProblem::NotInSentence)?;
            self.sentences.extend(heard.take(&(place.start..place.end)));
            return Ok(());
        }
        let length = |place: &Range<f32>| place.end - place.start;
        let speech = heard.speech(PAUSE).into_iter();
        let word = speech
            .max_by(|a, b| length(a).total_cmp(&length(b)))
            .filter(|word| length(word) >= SHORTEST);
        let take = word.and_then(|word| heard.take(&word));
        let take = take.ok_or(TeachProblem::Nothing)?;
        let twin = self.alone.iter().find(|other| other.alike(&take) >= SAME);
        if let Some(twin) = twin.cloned() {
            self.alone = vec![twin, take];
            self.agree = true;
            return Ok(());
        }
        self.alone.push(take);
        match self.alone.len() {
            1 => Ok(()),
            _ => Err(TeachProblem::Different),
        }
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

    fn alone(sound: (u32, usize)) -> Heard {
        recording(&[PAUSE, sound, PAUSE])
    }

    fn in_a_sentence(sound: (u32, usize)) -> Heard {
        recording(&[PAUSE, (7, 30), sound, (8, 25), PAUSE])
    }

    #[test]
    fn four_good_recordings_teach_a_word() {
        let mut lesson = Lesson::new("Zednik");
        for (n, heard) in [
            alone(WORD),
            alone(WORD),
            in_a_sentence(WORD),
            in_a_sentence(WORD),
        ]
        .iter()
        .enumerate()
        {
            assert!(!lesson.done());
            assert_eq!(lesson.listen(heard), Ok(()));
            assert_eq!(lesson.said(), n + 1);
        }
        assert!(lesson.done());
        let word = lesson.learned();
        assert_eq!((word.text.as_str(), word.takes.len()), ("Zednik", 4));
        for take in &word.takes {
            assert!(take.alike(&word.takes[0]) > SAME);
        }
    }

    #[test]
    fn a_bad_recording_does_not_count() {
        let mut lesson = Lesson::new("Zednik");
        assert_eq!(lesson.listen(&recording(&[(0, 60)])), Err(Nothing));
        assert_eq!(lesson.said(), 0);
        // The first was the bad one: the next two agree.
        assert_eq!(lesson.listen(&alone(COUGH)), Ok(()));
        assert_eq!(lesson.listen(&alone(WORD)), Err(Different));
        assert_eq!(lesson.said(), 1);
        assert_eq!(lesson.listen(&alone(WORD)), Ok(()));
        assert_eq!(lesson.said(), 2);
        // The word isn't in the sentence.
        assert_eq!(lesson.listen(&in_a_sentence(COUGH)), Err(NotInSentence));
        assert_eq!(lesson.said(), 2);
        assert_eq!(lesson.listen(&in_a_sentence(WORD)), Ok(()));
        assert_eq!(lesson.listen(&in_a_sentence(WORD)), Ok(()));
        assert!(lesson.learned().takes.iter().all(|take| {
            let heard = alone(WORD);
            let word = heard.speech(super::PAUSE).remove(0);
            take.alike(&heard.take(&word).unwrap()) > SAME
        }));
    }
}
