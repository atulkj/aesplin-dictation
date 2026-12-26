//! Aesplin: the list of taught words, in `taught_words.json`.
//!
//! - It holds the spelling, and numbers for how the word sounded each time.
//! - It is never written over when it can't be read. If it is damaged, it is
//!   put aside first.
//! - A new list is all on the disk before it takes the place of the old one.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use log::warn;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use super::lock;
use super::sound_print::Take;
use crate::portable::resolve_app_data;

#[derive(Clone, Serialize, Deserialize)]
pub struct TaughtWord {
    pub text: String,
    pub takes: Vec<Take>,
}

/// Read from the disk once.
static WORDS: Mutex<Option<Arc<Vec<TaughtWord>>>> = Mutex::new(None);

fn file(app: &AppHandle) -> Result<PathBuf> {
    Ok(resolve_app_data(app, "taught_words.json")?)
}

/// Self-test only.
pub fn selftest_read_again() {
    *lock(&WORDS) = None;
}

/// None if they can't be read just now.
pub fn taught_words(app: &AppHandle) -> Arc<Vec<TaughtWord>> {
    let mut words = lock(&WORDS);
    if words.is_none() {
        match file(app).and_then(|file| read(&file)) {
            Ok(read) => *words = Some(Arc::new(read)),
            Err(e) => warn!("The taught words can't be read: {e:#}"),
        }
    }
    words.clone().unwrap_or_default()
}

/// Changes the list, on the disk first.
pub fn change(app: &AppHandle, change: impl FnOnce(&mut Vec<TaughtWord>)) -> Result<()> {
    let mut words = lock(&WORDS);
    let file = file(app)?;
    let mut changed = match &*words {
        Some(words) => words.to_vec(),
        None => read(&file)?,
    };
    change(&mut changed);
    write(&file, &changed)?;
    *words = Some(Arc::new(changed));
    Ok(())
}

fn read(file: &Path) -> Result<Vec<TaughtWord>> {
    let written = match fs::read(file) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        written => written.context("reading them")?,
    };
    serde_json::from_slice(&written).or_else(|_| {
        // Without the reason, which can hold a taught word.
        warn!("The list of taught words is damaged, and was put aside");
        fs::rename(file, file.with_extension("damaged.json")).context("putting them aside")?;
        Ok(Vec::new())
    })
}

fn write(file: &Path, words: &[TaughtWord]) -> Result<()> {
    let partial = file.with_extension("json.partial");
    let mut new = File::create(&partial).context("writing the taught words")?;
    new.write_all(&serde_json::to_vec(words)?)?;
    new.sync_all()?;
    drop(new);
    fs::rename(&partial, file).context("saving the taught words")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_that_cant_be_read_is_not_lost() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("taught_words.json");
        let spellings = || {
            let words = read(&file).unwrap().into_iter();
            words.map(|word| word.text).collect::<Vec<_>>()
        };
        assert_eq!(spellings(), [""; 0]);

        let word = |text: &str| TaughtWord {
            text: text.to_string(),
            takes: Vec::new(),
        };
        write(&file, &[word("Zednik")]).unwrap();
        write(&file, &[word("Zednik"), word("Dr. Borg")]).unwrap();
        assert_eq!(spellings(), ["Zednik", "Dr. Borg"]);

        // Damaged: what is left of it is kept, and words can be taught again.
        fs::write(&file, r#"[{"text":"Zednik","ta"#).unwrap();
        assert_eq!(spellings(), [""; 0]);
        let aside = fs::read_to_string(dir.path().join("taught_words.damaged.json"));
        assert!(aside.unwrap().contains("Zednik"));

        // Something else is wrong: nothing is written over it.
        fs::create_dir(&file).unwrap();
        assert!(read(&file).is_err());
    }
}
