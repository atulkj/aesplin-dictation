# Aesplin Dictation

**Medical dictation that runs on your own computer.** Hold a key (or the button on
your dictation microphone), speak, let go, and the text is typed wherever your
cursor is: an EMR field, a letter, an email.

Aesplin uses [MedASR](https://huggingface.co/google/medasr), Google's speech model
trained on clinical dictation, running locally through
[transcribe.cpp](https://github.com/handy-computer/transcribe.cpp). After a
one-time download of the model (about 130 MB), nothing is sent over the internet.

### Built on Handy

Aesplin is a fork of [Handy](https://github.com/cjpais/Handy), the free,
open-source speech-to-text app by CJ Pais and its contributors, customised for
the medical setting. Handy does the hard work: recording, running the model,
the global shortcut and typing into other apps. Aesplin depends on it for all
of that and takes Handy's updates as they are released. What Aesplin adds is
MedASR, Dragon-style spoken punctuation and commands, dictation-microphone
buttons, a floating microphone and one simple window.

Please report Aesplin problems [here](../../issues), not to Handy. If Aesplin
is useful to you, consider [supporting Handy](https://handy.computer/donate).

> Aesplin is a typing aid, not a medical device. Speech recognition makes
> mistakes, especially with drug names, doses and dates. Review every dictation
> before it becomes part of a patient's record.

---

## For clinicians

### Install (Windows 10 or 11)

1. Download `Aesplin-Dictation_x.y.z_x64-setup.exe` from the
   [Releases](../../releases) page (or from a build's artifacts).
2. Run it. It installs for your Windows account only, so **no administrator
   rights are needed**. If Windows SmartScreen says it "protected your PC",
   choose **More info → Run anyway** (the installer is not code-signed yet).
3. The first time Aesplin opens it walks you through three steps:
   agreeing to Google's MedASR terms, downloading MedASR and choosing your
   microphone, and a practice dictation.

**Without installing (portable):** download
`Aesplin-Dictation_x.y.z_x64_portable.zip` instead (the build artifact is
_Aesplin-windows-portable_), unzip it anywhere, even a USB stick, and run
`aesplin.exe`. Settings and MedASR are kept in a `Data` folder beside it, so
the folder can be copied to another computer. Because that folder travels, a
portable copy keeps no dictations unless you change it in Settings → Privacy.
The installer also offers a portable install on its second page.

### Install (Mac)

For macOS 15 or later, on Macs with an Apple or an Intel chip.

1. Download `Aesplin-Dictation_x.y.z_mac.dmg` from the [Releases](../../releases)
   page (or from a build's artifacts), open it, and drag Aesplin Dictation into
   **Applications**.
2. Open it from Applications and choose **Open**. If macOS says that it can't
   check the app, that build is not signed with Apple yet: choose **Done**, then
   go to **System Settings → Privacy & Security**, scroll down and choose **Open
   Anyway**.
3. Aesplin walks you through the same three steps as on Windows, and asks you to
   allow two things: typing into other apps, and the microphone. macOS words the
   first as controlling your Mac, and may ask for an administrator's password.
   Without it a Mac lets no app hear a shortcut or type for you.

To update, choose **Quit** in the menu of Aesplin's icon in the menu bar, then do
steps 1 and 2 again and choose **Replace**. After a build that is not signed, macOS
wants the permission to type once more. Aesplin's window says so and leads you
there.

### Dictating

- **Hold** the shortcut (default **Ctrl + Windows key**, the same as Wispr
  Flow, or **Control + Command** on a Mac), speak, and let go. For longer dictation, **double-tap** it to keep
  listening, then press it once to stop. A single quick tap does nothing.
  (Settings → Medical Dictation → Medical shortcut behaviour can switch to a
  single tap, hold only, or toggle.)
- Or use the **floating microphone**, a small button that stays in the
  bottom-right corner of your screen like the DragonBar. It is blue when
  ready, grey until the microphone sends sound, red while listening (with a
  ring that grows with your voice) and amber while writing. If it stays grey
  with an exclamation mark, no sound is arriving: is the microphone muted?
  Hold it to dictate, or click once to start and again to stop. Drag it by its
  dots to move it; turn it off or put it back in **Settings → Floating
  microphone and record button**. **Dot beside the cursor**, in the same
  place and off by default, shows the same colours right next to your text
  cursor. It can't show in Citrix or Remote Desktop.
- When Aesplin knows that your text didn't go in, or it heard no words, a card
  beside the floating microphone says so, with one button that can help, such
  as **Paste again**. A red "!" stays on the microphone until you choose
  **Dismiss** or dictate again. Aesplin can't always know: some apps ignore a
  paste without saying so. Always check that your words are there.
- For letters and emails, turn on **Everyday Dictation** in Settings (Light
  or Better) and use **Alt + Windows key**, or **Option + Command** on a Mac.
  It uses a general speech
  model, [Cohere Transcribe 2](https://huggingface.co/CohereLabs/cohere-transcribe-2.0),
  that writes its own punctuation. It also follows spoken "comma",
  "question mark" and "new paragraph"; pause before "period", "colon" and
  "new line" so that "a period of two weeks" stays as words (turn this off
  in Settings → Everyday Dictation → Spoken punctuation). Headings and the
  other spoken commands are for Medical Dictation. Its shortcut has its own
  **Everyday shortcut behaviour**, so Medical can toggle while Everyday is
  held.
- Click into the place you want the text _before_ you dictate. Aesplin looks
  at the text just before the cursor, so a dictation starts with a capital
  only at the start of a sentence, and gets a space before it when needed.
  In the middle of a sentence, names such as "Doppler" or "Lasix" keep theirs.
- Say punctuation where you want it: "period", "comma", "colon",
  "question mark", "new line", "new paragraph", "open bracket … close bracket"
  (or "open paren … close paren"),
  "5 point 5" → 5.5. Section names such as "impression" and "plan" come out as
  headings: "impression colon no acute findings period" →
  `IMPRESSION: No acute findings.` Medical Dictation types only the
  punctuation you say; to also keep punctuation MedASR adds by itself, turn
  on **Settings → Medical Dictation → Auto Punctuation**.
- The **Help** tab lists every spoken command.
- The **Recent** tab keeps your last few Everyday dictations on this
  computer, in case text went to the wrong window. Medical dictations aren't
  kept unless you change **Settings → Privacy → Keep Medical dictations**.
- If a dictation went to the wrong place, click where it should go and press
  **Alt + Shift + V** (**Option + Shift + V** on a Mac) to paste it again, or
  right-click the floating
  microphone and choose **Paste Last Dictation**. This works for 10 minutes,
  for the last dictation only (Settings → Putting text into other apps changes
  the shortcut).
- To throw a dictation away, right-click the floating microphone and choose
  **Discard Dictation**. If that was a mistake, choose **Bring it back**, or
  **Bring Back Last Recording** in the same menu within 10 minutes. A dictation
  that couldn't be written can be tried again the same way. Esc
  doesn't discard a dictation; it goes to the app you are in.
- If Aesplin gets a name wrong, or another word it never learned, teach it by
  voice. In the **Auto Text** tab, type the word and choose **Teach**. When it
  says **Speak now**, say the word. Say it once more, then read out the two
  short sentences that appear. From then on it is typed that way nearly every
  time you say it, in both kinds of dictation. Still check names when you
  proofread. Very short words are easily mistaken for others, so teach them
  with the word before, such as "Dr. Borg".
- If a word always comes out wrong in the same way, you can also add your own
  replacement in the
  **Auto Text** tab, such as "a pixa ban" → "apixaban" or "afib" →
  "atrial fibrillation". Replacements apply to whole words in every
  dictation, and the **Try it** box shows the result before you rely on it.
  In **Recent**, select a word and choose **Add as replacement**.
- If text doesn't appear in an app (some programs reached through Citrix
  ignore Ctrl+V), change **Settings → Putting text into other apps** to
  **Paste with Shift+Insert** (not on a Mac) or **Direct**, which types the
  text instead. The same choices are under **Paste Method** when you
  right-click the floating microphone or the tray icon. On a Mac, choose
  **Direct** for Citrix and Remote Desktop, where pasting may bring in what
  you copied before.

### Choosing microphones

In **Settings → Microphone and sound**, list your microphones in the order you
prefer. Aesplin uses the first one that is plugged in, and the computer's
default when none is. Unplugging one doesn't change the list: plug it back in, and the
next dictation uses it again. While your first choice isn't in use, the
**Dictate** tab says which microphone is.

### Dictation microphones

In **Settings → Floating microphone and record button → Microphone button**,
choose **Set up** and press the record button on your PowerMic, SpeechMike or
similar. From then on that button works exactly like the keyboard shortcut. If your microphone's own
software can make the button send a key instead, you can simply choose that key
as the shortcut.

For a **Philips SpeechMike** (including the Premium Air), the record button
can be learned as above. On a SpeechMike with a **slide switch** (REC, STOP,
PLAY, rewind), start with the switch at STOP, choose Set up, then slide it to
REC and back. Sliding to REC then starts dictation and sliding away stops it. Alternatively, Philips SpeechControl can map the
button to a keystroke such as F9, which you then choose as the shortcut. For a
**Nuance/Microsoft PowerMic**, use Set up; if the button does not respond
while Dragon is running, close Dragon and try again.

### Accuracy tips

- Use a headset or dictation microphone; laptop microphones pick up the room.
- Speak in full phrases at a steady pace.
- If a drug name keeps coming out wrong, teach it by voice in the **Auto Text**
  tab, or add what is written and the right spelling there. Such a replacement
  changes only exact matches, never a word that merely looks alike.
- Medical Dictation does not write people's names reliably. MedASR was trained
  on recordings with names removed, so where you say a doctor's name it often
  leaves a blank, "\_\_\_". Teach it the names you use often, by voice in the
  **Auto Text** tab. Type the others, or dictate them with Everyday Dictation.
- If your computer has 8 GB of memory or more, try **Settings → Medical
  Dictation → Second typist**. Everyday Dictation's Light model (about 530 MB)
  then listens to Medical Dictation as well. Where MedASR writes a word that
  doesn't exist, "no" for "now" or "new", or gets a date such as "May 2026"
  wrong, the second typist's words go in. Where the two disagree about any other
  "no", a number, or opposites such as "regular" and "irregular", or MedASR left
  something out, your text stays as it is. A card beside the floating microphone
  lists both until your next dictation, so that you can check them. It doesn't
  catch everything, so still read every number and date.

---

## For IT and privacy officers

| Question             | Answer                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| -------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Where does audio go? | Nowhere. Speech is transcribed on the PC; no audio or text is sent anywhere. Handy's optional AI post-processing, transcription hook and external paste script, which could pass text to a cloud service or another program, are switched off in the code (`TEXT_STAYS_LOCAL` in `privacy.rs`).                                                                                                                                                                                                                |
| Network use          | Only to download MedASR once, and a second model if a user turns on Everyday Dictation or the second typist, from `huggingface.co` (fallback mirror `blob.handy.computer`). No accounts, telemetry, analytics or update checks.                                                                                                                                                                                                                                                                                |
| Install              | Per-user NSIS installer to `%LOCALAPPDATA%\Aesplin Dictation`; no admin rights, no services, no drivers. A _portable_ option (runs from a folder) is offered by the installer.                                                                                                                                                                                                                                                                                                                                 |
| Data kept on the PC  | Settings and the text of the last 5 Everyday dictations; nothing from Medical Dictation (each is adjustable in Settings → Privacy; Delete all history now clears it) under `%APPDATA%\com.aesplin.dictation`. A portable copy keeps no dictations unless changed. Logs, with dictated text left out, under `%LOCALAPPDATA%\com.aesplin.dictation\logs`. The model is in the standard Hugging Face cache, `%USERPROFILE%\.cache\huggingface` (shared with Handy if it is installed).                            |
| Taught words         | Kept in the same folder (`taught_words.json`) until the user removes them: how each is spelled, and numbers for how it sounded, no recording.                                                                                                                                                                                                                                                                                                                                                                  |
| Held in memory       | The last dictation, Medical or Everyday, for up to 10 minutes, so it can be pasted again with **Paste Last Dictation**. It is never saved and goes when the next dictation replaces it, on quit, and on Delete all history now. So is the recording of the last dictation that was discarded or couldn't be written, so it can be brought back; it also goes once it is written. So are the second typist's list, until it is dismissed or the next dictation starts, and what you say while you teach a word. |
| Keyboard access      | It listens for its own shortcut system-wide and pastes text with Ctrl+V, or Shift+Insert or typed keys if chosen in Settings. Security tools may flag the keyboard hook; it is how every dictation tool works.                                                                                                                                                                                                                                                                                                 |
| Clipboard            | Text is pasted through the clipboard. Once it has gone in, 1 to 8 seconds later, the previous clipboard text is restored. If no program reads it, the clipboard is emptied and Aesplin says so. Aesplin marks it so Windows clipboard history (Win+V) and cloud clipboard sync skip it. Clipboard monitors such as Remote Desktop and Citrix still see it, so pasting into a remote session works. **Direct** (Settings) types the text instead and doesn't use the clipboard.                                 |
| Microphone buttons   | Read as USB HID reports, only from the device the user sets up.                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| Media playback       | Off by default. With **Pause media while dictating** on, it asks Windows to pause apps that are playing (the same controls as the volume pop-up) and to resume them afterwards. It checks only whether an app is playing, never what, and logs no app names.                                                                                                                                                                                                                                                   |
| Model licence        | MedASR is Google's, under the [Health AI Developer Foundations terms](https://developers.google.com/health-ai-developer-foundations/terms). Each user accepts them in the app before download. Aesplin does not redistribute the model.                                                                                                                                                                                                                                                                        |
| Cursor position      | Off by default. With **Dot beside the cursor** on, it asks Windows, or the app through UI Automation, where the text cursor is while you dictate. It reads the position only, never the text, and nothing in password boxes.                                                                                                                                                                                                                                                                                   |
| Hardware             | Any 64-bit Windows 10/11 PC; runs on the CPU (about 25× faster than real time on a 2020 laptop), and uses a Vulkan GPU if present. The second typist, off by default, needs up to 1 GB more memory. Listening for words taught by voice needs about 100 MB more, once there are any.                                                                                                                                                                                                                           |

On a Mac the same holds, except:

| Question             | Answer                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Install              | A disk image: drag the app to Applications. No services, drivers or system extensions.                                                                                                                                                                                                                                                                                                                                                            |
| Permissions          | Two, which macOS asks for: the microphone, and controlling the computer (**Accessibility** in System Settings; **Device Control and Data Access**, later **System & App Protection Override**, on macOS 27). The second lets Aesplin hear its shortcut while another app is in front, paste or type, and read the few characters before the cursor to fit a dictation to them. It takes no screenshots and does not record what is typed.         |
| Data kept on the Mac | Under `~/Library/Application Support/com.aesplin.dictation`, and logs under `~/Library/Logs/com.aesplin.dictation`. The model is in `~/.cache/huggingface`.                                                                                                                                                                                                                                                                                       |
| Keyboard access      | Pastes with Command+V, or types the text if **Direct** is chosen.                                                                                                                                                                                                                                                                                                                                                                                 |
| Clipboard            | Dictated text is marked so clipboard histories skip it, and is kept off the user's other Apple devices (Universal Clipboard). What was copied before, if it was text or a picture, is put back a second after the app in front has read the text. Citrix and Remote Desktop may read it later than that, so use **Direct** for those. If no app reads the text, Aesplin says so within 3 seconds, or 8 for a busy app, and empties the clipboard. |
| Media playback       | It asks macOS to pause and resume whatever the menu bar's Now Playing shows.                                                                                                                                                                                                                                                                                                                                                                      |
| Cursor position      | Asked through Accessibility.                                                                                                                                                                                                                                                                                                                                                                                                                      |
| Hardware             | macOS 15 or later. Uses the graphics part of an Apple chip; runs on the processor of an Intel Mac.                                                                                                                                                                                                                                                                                                                                                |

---

## For developers

Aesplin keeps Handy's Rust/Tauri backend and replaces the interface. Rules for
changing the code, and how to take Handy's updates, are in
[AESPLIN.md](AESPLIN.md). The Aesplin-specific parts are:

| Where                             | What                                                                                                                                                                                                   |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `src-tauri/src/medical_format.rs` | Turns MedASR's spoken commands (`{period}`, `{new paragraph}`, `[IMPRESSION]`) into punctuation, line breaks and headings. Applied only when the loaded model's architecture is `medasr`. Unit-tested. |
| `src-tauri/src/mic_button.rs`     | Learns and listens to a dictation microphone's record button over USB HID.                                                                                                                             |
| `src/aesplin/`                    | The interface: first-run setup and the single main window. All its text is in `strings.ts`.                                                                                                            |
| `src-tauri/src/settings.rs`       | Medical-dictation defaults (English, keep the model loaded, silent start and stop, no update checks).                                                                                                  |
| `scripts/make_icons.py`           | Builds the app icon from the Aesplin artwork (`src-tauri/icons/brand-source.jpg`) and draws the tray icons.                                                                                            |

Handy's other screens (model picker, post-processing, debug pages) remain in
the source but are not shown. They stay so that Handy's updates keep merging
cleanly; a weekly check (`.github/workflows/handy-updates.yml`) opens an issue
when Handy has commits Aesplin has not merged.

### Build

Prerequisites are the same as Handy's (see [BUILD.md](BUILD.md)): Rust, Bun,
CMake, and on Windows the MSVC build tools and the Vulkan SDK.

```bash
bun install
bun run tauri dev                       # run in development
bun run tauri build --bundles nsis      # Windows installer
bun run tauri build --bundles dmg       # Mac installer
cd src-tauri && cargo test --lib        # unit tests
```

GitHub Actions builds the Windows installer for every pull request and every
change to `main` (`windows.yml` in `.github/workflows/`); pushing a tag like
`v0.1.0` attaches it to a release. The Mac installer (`macos.yml`), which runs on
Apple and Intel chips, is built only when it is started by hand under
**Actions**; started on a version tag, it is attached to that release too.

### Code signing

The Windows workflow signs the app, its uninstaller and the installer with
Microsoft's [Artifact Signing](https://learn.microsoft.com/en-us/azure/artifact-signing/)
(open to individual developers in Canada and the US) once these are set under
the repository's **Settings → Secrets and variables → Actions**:

| Kind     | Name                        | Value                                                               |
| -------- | --------------------------- | ------------------------------------------------------------------- |
| Secret   | `AZURE_TENANT_ID`           | Directory (tenant) ID of the app registration                       |
| Secret   | `AZURE_CLIENT_ID`           | Application (client) ID of the app registration                     |
| Secret   | `AZURE_CLIENT_SECRET`       | A client secret of that app registration                            |
| Variable | `ARTIFACT_SIGNING_ENDPOINT` | The account's endpoint, such as `https://eus.codesigning.azure.net` |
| Variable | `ARTIFACT_SIGNING_ACCOUNT`  | The Artifact Signing account name                                   |
| Variable | `ARTIFACT_SIGNING_PROFILE`  | The certificate profile name                                        |

The app registration needs the _Artifact Signing Certificate Profile Signer_
role on the certificate profile. Without these settings the build is unsigned,
as before. Only builds of `main` and of version tags are signed; pull requests
build unsigned, so nothing is signed before it is reviewed and merged. The
secret is given only to the steps that sign, and every action the workflows
use is pinned to an exact commit. Signing does not remove SmartScreen's
warning on day one: Windows builds reputation for the signed publisher as
people download and run it.

The Mac workflow signs the app and has Apple check it (notarization) once these
secrets are set in the same place. They need an
[Apple Developer Program](https://developer.apple.com/programs/) membership:

| Secret                       | Value                                                                                                                                                                                         |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `APPLE_CERTIFICATE`          | A [_Developer ID Application_ certificate](https://developer.apple.com/help/account/certificates/create-developer-id-certificates/) and its private key, exported as a `.p12` file, in base64 |
| `APPLE_CERTIFICATE_PASSWORD` | The password of that file                                                                                                                                                                     |
| `APPLE_API_KEY`              | The text of an [App Store Connect team key](https://developer.apple.com/help/app-store-connect/get-started/app-store-connect-api/) (the `.p8` file) with the _Developer_ role                 |
| `APPLE_API_KEY_ID`           | That key's ID                                                                                                                                                                                 |
| `APPLE_API_ISSUER_ID`        | The issuer ID, shown above the list of keys                                                                                                                                                   |

As on Windows, only builds of `main` and of version tags are signed. Without the
secrets the build is unsigned: macOS then asks before opening the app the first
time, and wants its permission again after every update. The certificate lasts a
year, and a new one from the same membership keeps the permission.

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/),
certificate by [SignPath Foundation](https://signpath.org/).

- Committers and reviewers: [the repository's contributors](https://github.com/atulkj/aesplin-dictation/graphs/contributors)
- Approvers: [the repository owner](https://github.com/atulkj)

Only files built by this repository's GitHub Actions workflow, from its own
source, are signed, and each release is approved by hand before signing.

**Privacy:** Aesplin will not transfer any information to other networked
systems unless specifically requested by the user. Dictation is transcribed on
the computer. The only network use is downloading the speech models the user chooses,
from Hugging Face ([privacy policy](https://huggingface.co/privacy)) or its mirror, and, if
Windows lacks it, Microsoft's WebView2 component during installation
([privacy statement](https://privacy.microsoft.com/privacystatement)). See
[For IT and privacy officers](#for-it-and-privacy-officers).

## Credits and licences

- Aesplin is a fork of [Handy](https://github.com/cjpais/Handy) © CJ Pais and contributors. Both are MIT licensed (see [LICENSE](LICENSE)).
- MedASR: © Google, under the Health AI Developer Foundations terms (see [NOTICE](NOTICE)).
- The list of words that are in lower case mid-sentence: SCOWL and open-access medical articles (see [NOTICE](NOTICE)).
- transcribe.cpp and the GGUF conversion of MedASR: handy-computer, MIT.
- The second typist's list of real words: SCOWL, open-access medical articles, and drug names from Health Canada (see [NOTICE](NOTICE)).
