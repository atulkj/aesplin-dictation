# AESPLIN.md

Guidance for anyone, human or AI, changing Aesplin. Read this first.
`AGENTS.md` is Handy's guide, kept as Handy writes it so that Handy's updates
merge cleanly. Where the two differ, this file wins.

## What Aesplin is

Aesplin is a fork of [Handy](https://github.com/cjpais/Handy), customised for
medical dictation. Handy does the recording, transcription, shortcuts and
typing, and Aesplin depends on it for all of that. Aesplin adds Google's MedASR
model, Dragon-style spoken punctuation and commands, dictation-microphone
buttons, a floating microphone and one simple window. Aesplin takes Handy's
updates (see [Taking Handy updates](#taking-handy-updates)) and credits Handy
in the README, NOTICE, LICENSE and the app's About card. Keep it that way.

The goal is a simple fork that is built in many small steps, so every change
must leave the code as simple as it found it.

## Handy rules that do not apply here

- **PR and issue templates, Discussions, Handy's feature freeze,
  `CONTRIBUTING*.md`:** Handy's, deleted here. Follow [Pull requests](#pull-requests).
- **Translations:** only `src/i18n/locales/en` is bundled. Never add keys to
  other locales; `bun run check:translations` is not used. Aesplin's own
  interface text lives in `src/aesplin/strings.ts`, not in i18n.
- **Models:** MedASR is the medical model (`MODEL_ID` in
  `src/aesplin/strings.ts`, checked by a test in `medical_format.rs`).
  Everyday Dictation adds Cohere Transcribe 2, Light or Better
  (`EVERYDAY_MODELS` in `dictation_modes.rs` and `strings.ts`), and Light is
  also the second typist. There is no model picker; Whisper and the picker in `AGENTS.md` describe Handy.
- **Updates and releases:** no updater (`AESPLIN_UPDATES_DISABLED` in
  `settings.rs`). Windows and Mac, built by `windows.yml` and `macos.yml` in
  `.github/workflows/`. The Mac one is started only by hand, once for several
  changes. No Linux builds.

## Windows and Mac

Every feature works on both, with the same words, rules and tests. Only the
part that asks the computer for something differs: it goes in a `mac_*.rs` file
or a small module beside its Windows twin, and the decisions stay shared. A Mac
does without Shift+Insert, which its apps don't know, and the portable copy.

## Where things are

| Where                                                | What                                                                                                                                                                                                                                                                                     |
| ---------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src-tauri/src/medical_format.rs`                    | The formatter: MedASR's `{period}`, `{new paragraph}`, `[IMPRESSION]` become text.                                                                                                                                                                                                       |
| `src-tauri/src/spoken_lists.rs`                      | "Number one, ... number two, ..." becomes a numbered list (a text pass, see below).                                                                                                                                                                                                      |
| `src-tauri/src/auto_punctuation.rs`                  | Medical Dictation: removes punctuation MedASR typed without it being dictated, unless the `medical_auto_punctuation` setting (Auto Punctuation, off by default) is on. Runs on raw MedASR text before the formatter.                                                                     |
| `src-tauri/src/spoken_punctuation.rs`                | Everyday Dictation: spoken "period", "comma", "new paragraph" become punctuation. Cohere writes them as words, so this pass decides from the pauses around them. The `everyday_spoken_punctuation` setting turns it off.                                                                 |
| `src-tauri/src/mic_button.rs`                        | Learns a dictation microphone's record button (USB HID).                                                                                                                                                                                                                                 |
| `src-tauri/src/microphone_order.rs`                  | The microphones in order: the first that is plugged in is used, else the computer's default. `managers/audio.rs` asks it which to open. The list is `src/aesplin/MicrophoneOrder.tsx`.                                                                                                   |
| `src-tauri/src/floating_mic.rs`, `src/floating-mic/` | The always-on-top microphone. It shows what `mic_light.rs` sends it, and replaces Handy's recording pill (now off by default). The app's close handler hides windows, so it is shown and hidden, never closed.                                                                           |
| `src-tauri/src/mic_light.rs`                         | What the floating microphone shows: grey from the key press until the first sample that isn't zero, then red with a ring that follows the voice. `no_sound_changed` is where 4 seconds without sound is raised. It only watches a recording.                                             |
| `src-tauri/src/card.rs`, `src/floating-card/`        | The card beside the floating microphone: a title, a sentence, at most one button. It and the red "!" follow the dictation notice in `notices.rs`, the one source of failures. Its words are `CARDS` in `strings.ts`; its button is decided, and tested, in `card.rs`.                    |
| `src-tauri/src/cursor_dot.rs`                        | The dot beside the text cursor while dictating (off by default). `mic_light.rs` passes it each colour. `mac_dot.rs` is the Mac's. Its window and its UI Automation calls have a thread each, so it never holds up a dictation or `caret_context`.                                        |
| `src/App.tsx`, `src/aesplin/`                        | The whole interface: setup and one main window. All text in `strings.ts`.                                                                                                                                                                                                                |
| `src-tauri/src/settings.rs`                          | Medical-dictation defaults, each marked `Aesplin:`.                                                                                                                                                                                                                                      |
| `src-tauri/src/dictation_modes.rs`                   | Medical and Everyday Dictation: which shortcut uses which model, loading the right one, and the record button's choice.                                                                                                                                                                  |
| `src-tauri/src/privacy.rs`                           | What each dictation mode keeps (text and audio, text only, or nothing; Medical keeps nothing by default), Delete all history, keeping pasted text out of clipboard histories, and keeping dictated text away from cloud services and other programs.                                     |
| `src-tauri/src/replacements.rs`                      | The doctor's own "when it writes" -> "change it to" pairs from the Auto Text tab (`src/aesplin/AutoTextTab.tsx`). Whole words only, run last on every dictation. The only list that goes by spelling: Handy's fuzzy Words are moved here, switched off, whenever settings are read.      |
| `src-tauri/src/taught_words/`                        | Words taught by voice (`src/aesplin/TeachWord.tsx`): the doctor types a word and says it; then it is typed where it is heard, in both kinds of dictation. Start with `mod.rs`. A new MedASR file may need changes in `ear.rs`, which reads it, and both `.bin` files made again.         |
| `src-tauri/src/media_pause.rs`                       | Pause media while dictating (off by default): pauses apps that tell the computer they are playing when recording starts, and resumes only those afterwards. Called from `set_state` in `managers/audio.rs`.                                                                              |
| `src-tauri/src/caret_context.rs`                     | Fits a dictation to the text before the cursor: capitalised at a sentence start, words in `lower_case_words.txt` lower-cased mid-sentence, a space first if needed. A word comes out wrong: `scripts/lower_case_words.py`. Asks the text box or UI Automation (Mac: `mac_ax.rs`).        |
| `src-tauri/src/paste_last.rs`                        | Paste Last Dictation: holds the last dictation in memory for 10 minutes and puts it in again at the cursor, from its shortcut or the tray icon's and floating microphone's menu.                                                                                                         |
| `src-tauri/src/paste_method_menu.rs`                 | Paste Method in the tray icon's and floating microphone's menu: the choices of Settings, Putting text into other apps.                                                                                                                                                                   |
| `src-tauri/src/bring_back.rs`                        | Bring back a dictation: holds the recording of one that was discarded or couldn't be written in memory for 10 minutes, and writes it through `TranscribeAction::stop` as if it had just been dictated. Asked for from the card or the menu. Also takes Esc away as the discard shortcut. |
| `src-tauri/src/second_typist.rs`                     | The second typist (off by default): Cohere Transcribe 2 Light listens to Medical Dictation as well. It takes turns with MedASR, holds the list for the card, and never keeps the text waiting for more than 2 seconds. `managers/transcription/chunked.rs` hands it each piece.          |
| `src-tauri/src/garbled_words.rs`, `real_words.txt`   | Types the second typist's words, where MedASR wrote a word that doesn't exist, or "no" for "now" or "new". If a correct word gets replaced, add it to `real_words.txt`, in its alphabetical place. (`taught_words/beside.rs` types titles that it heard.)                                |
| `src-tauri/src/dates.rs`                             | Types the date that the second typist heard, and only the date, where MedASR wrote something else: "age 226" for "May 2026". MedASR seldom gets a date with a month right.                                                                                                               |
| `src-tauri/src/second_opinion.rs`                    | Where the two typists disagree about something that matters: a "no", a word against its opposite (`OPPOSITES`), a number, a date, words left out, or a word that doesn't exist and stayed in. These are only listed, never changed.                                                      |
| `src-tauri/src/word_diff.rs`                         | Lines up the two typists' texts, word by word, for these three.                                                                                                                                                                                                                          |
| `src-tauri/src/mac_ax.rs`                            | Mac only: everything Aesplin asks other apps through Accessibility: the text before the cursor, where the cursor is, the window in front, whether that is Finder, which makes files of text. Its rules for the cursor's place are tested with what TextEdit, Safari and Chrome answered. |
| `mac_dot.rs`, `mac_panel.rs`, `mac_typing.rs`        | Mac only: the dot's window and thread; floating windows that never take the keyboard; the keys that Direct presses.                                                                                                                                                                      |
| `src-tauri/src/mac_login.rs`                         | Mac only: tells a start at log-in, which waits in the menu bar, from one by the doctor, which shows the window. On Windows `--start-hidden` says so.                                                                                                                                     |
| `src-tauri/src/mac_shortcuts.rs`                     | Mac only: keeps a shortcut such as Option + Shift + V from the app in front. It hears one of modifier keys alone, such as Control + Command, itself: the app in front gets those keys too, and the Command that Aesplin presses to paste doesn't count.                                  |
| `src-tauri/src/permissions.rs`                       | Mac only: the permission to type and to hear shortcuts, how to give it on each macOS, and starting typing and the shortcuts once it is given. macOS never tells a running app of a change, so Aesplin starts itself for a moment to ask. Its card is `src/aesplin/TypingPermission.tsx`. |

Handy's other screens stay in `src/components/` unused, so Handy's updates
keep merging. Don't edit or delete them.

### How dictated text flows

1. MedASR returns raw text, such as `[PLAN] {colon} number one {comma} do this {period}</s>`.
   If words were taught by voice, `taught_words::Taught::write_in` puts a stand-in
   character where it hears one, in Everyday Dictation too, and `spell_out` types
   the word after step 2, so that nothing rewrites it. With the second typist on,
   `second_typist::Dictation::go_over` then goes over each piece.
2. `post_process_transcription_text` in `managers/transcription.rs` runs
   Handy's steps (fillers, normalising; its custom words are always empty, see
   `replacements.rs`), then, last and only for
   MedASR, `auto_punctuation::strip` (unless Auto Punctuation is on) and
   `medical_format::format`. Everyday Dictation's text gets
   `spoken_punctuation::format` there instead. Both then get
   `replacements::apply`, the doctor's own pairs.
3. `actions.rs` saves history and pastes. (Handy's user hook, AI
   post-processing and external paste script are off: `TEXT_STAYS_LOCAL` in
   `privacy.rs`.) Just
   before pasting, `caret_context::fit_to_caret` reads up to 10 characters
   before the cursor and capitalises the first word, or doesn't, and adds a
   space before it if needed. When it can't read them (Citrix, Remote Desktop)
   the text is pasted unchanged. Pasting adds a trailing space (not after a
   line break) and uses CRLF on Windows. What was copied before comes back a
   second after another program has read the text (`paste_tx`, Handy's reliable
   paste), and on Windows not while the text box shows that it isn't in yet
   (`caret_context::is_in`). When it came back on a timer, a program that was slow
   to paste put it in instead of the dictation. If no program reads the text for 8
   seconds, the clipboard is emptied and the card says so. Once the paste keys are
   sent, the second typist's card lists what to check.
4. Before that fitting, `paste_last::hold` keeps the text in memory for 10
   minutes. Paste Last Dictation fits it to the cursor afresh and pastes it the
   same way. The text goes nowhere else.
5. Until that point `bring_back::Writing` owns the audio. If the dictation is
   discarded or fails, the audio is held instead, and bringing it back starts
   again at step 1.

Inside `format()`, in order: remove model markers and MedASR's own mark for
silence (`[Echo]`, whole or in pieces), complete a command cut off at the end,
take every word that is not a command out of its braces (an unknown or garbled
command keeps its words), capitalise after spoken sentence ends, replace
`{commands}` from `TOKEN_MAP`, turn `[HEADING]` into `HEADING`, tidy spacing,
join "point", "dot" and "slash" to their neighbours, then run the **text
passes** (today only `spoken_lists`), then capitalise the first letter.

The formatter's governing rules: **only change what came from a spoken
command**, and **never delete a dictated word.** Text the model wrote itself
(`b.i.d.`, `10:30`, `pH`) is left alone, and a word the formatter can't read
is typed rather than dropped, because a stray word can be seen when
proofreading and a missing "no" cannot.

## Adding a spoken command

First decide which kind it is. Each kind has one home.

| Kind                                                                   | Example                              | Home                                                                                                                                                             |
| ---------------------------------------------------------------------- | ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Token:** MedASR writes it in braces and it becomes fixed characters. | "semicolon", "open quote"            | A row in `TOKEN_MAP`                                                                                                                                             |
| **Text pass:** it rewrites ordinary words in the dictation.            | Numbered lists, "120 over 80"        | Its own file with one pure function, called from one line in `format()`                                                                                          |
| **Action:** it does something instead of typing.                       | "scratch that", "insert normal echo" | Not built yet. Needs an utterance router and an insertion record in `actions.rs` between "text is final" and "paste". Never fake an action inside the formatter. |

**A token:**

1. Confirm how MedASR writes it: dictate it, then check the pasted text and the
   log line `Kept unrecognised dictation commands as words` (Help, Open logs; debug
   builds only, since releases redact dictated words).
2. Add a row to `TOKEN_MAP`. Keys are lower case and single-spaced; each
   synonym is its own row.
3. Check the lists beside it: `CLOSING_PUNCT` (gets a space after) and
   `SENTENCE_END` (capitalises the next letter). A symbol with no spaces
   around it, such as "slash", is written like `JOIN_SLASH`.
4. Add a test in `medical_format.rs` that starts from raw MedASR tokens.
5. Add a row to `SPOKEN_COMMANDS` in `src/aesplin/strings.ts` for the Help tab.

**A text pass:**

1. A new file with one `pub fn name(text: &str) -> String`. Its module comment
   states the rules in plain English, including what is left alone.
2. Call it from `format()` beside the list pass. That is the only place the
   order of passes is decided.
3. Table tests in the same file, plus one end-to-end test in
   `medical_format.rs` from raw tokens.
4. Add the Help row in `strings.ts`.

## Simplicity rules

1. **Real transcript first.** No rule without a real MedASR output that needs
   it, and that output goes in a test.
2. **One feature, one pure function in one file, one line to call it.** No
   setting, interface change or new dependency unless the user asked for it.
3. **Text in, text out.** Formatter code takes `&str` and returns `String`. It
   never touches the app handle, settings, files or the clock.
4. **One list per fact.** If the same words appear in two places, build one
   from the other. The Help table is the accepted exception: update it in the
   same PR.
5. **No structure ahead of need.** No traits, registries, plugin systems or
   rule config files. Extract a helper on the third copy, not the second.
6. **Table tests with negatives.** Each rule gets input-to-output cases,
   including what must be left alone. A rule that needs more than about ten
   cases is too clever: make it stricter.
7. **Stop and simplify** when a pass grows past about 150 lines, `format()`
   gains a regex for a single command, or a second flag is threaded through a loop.
8. **Delete on the way.** After a clinic test, remove rules real dictation
   didn't need, with their tests.

## Changing Handy's files

Every line changed in a Handy file can conflict with a later Handy update.

- Put Aesplin code in Aesplin's own files and call it from Handy's code with a
  few lines, marked with an `Aesplin:` comment.
- Change a default in place, with an `Aesplin:` comment saying why.
- Never reformat, rename or tidy Handy code you are not otherwise changing.

## Taking Handy updates

The `Handy updates` workflow opens an issue labelled `handy-update` each Monday
while Handy has commits Aesplin hasn't merged. Prefer merging Handy's release
tags over its `main`.

```bash
git fetch --unshallow origin 2>/dev/null   # merging needs history
git remote add handy https://github.com/cjpais/Handy   # once
git fetch handy --tags
git switch -c chore/handy-v0.10.4 origin/main
git merge v0.10.4
```

Resolving conflicts:

- **Deleted by us** (Handy's CI workflows, Nix files, contributing docs,
  templates, other platforms' icons): keep them deleted with `git rm <file>`.
- **`README.md`, `NOTICE`, `LICENSE`, `AESPLIN.md`:** keep Aesplin's.
- **`AGENTS.md`:** take Handy's, then put back Aesplin's two-line note at the top.
- **Handy files with `Aesplin:` hooks:** keep both sides.
- **Everything else:** take Handy's.

Then run the checks, dictate a test report, and open a PR. **Merge it with
"Create a merge commit", never squash or rebase**, or git forgets which Handy
commits are in and the next update conflicts all over again.

## Checks

The `Checks` workflow runs on every PR: `cargo test --lib`, the frontend build
and `bun run lint`. The `macOS installer` workflow, started by hand, runs
`cargo test --lib` on a Mac. Before pushing, also run `bun run format:check`.

The full Rust crate needs GTK and other system libraries that cloud containers
lack. The formatter is pure, so test it alone by copying `medical_format.rs`
and `spoken_lists.rs` into a scratch crate that depends on `once_cell`, `regex`
and `strsim`, with a stub `catalog` module for the one catalog test.

## Pull requests

- One feature per PR, opened as a draft until it has been tested in clinic.
- The description lists the rules the change adds and says plainly what was
  not tested.
- Conventional commit prefixes (`feat:`, `fix:`, `docs:`, `refactor:`,
  `chore:`), with the message focused on why.
- Commit as `Claude <noreply@anthropic.com>` or a GitHub `noreply` address,
  never a personal email. History was rewritten on 2026-12-14 to take one out,
  so delete any clone made before then and clone again instead of pushing
  from it.
