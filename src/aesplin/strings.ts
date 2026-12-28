// Every piece of Aesplin's own interface text, in one place.
// (Reused Handy components keep their strings in src/i18n/locales/en.)

import { platform } from "@tauri-apps/plugin-os";
import type {
  CardButton,
  CardText,
  PasteMethod,
  ShortcutActivation,
  TeachProblem,
} from "@/bindings";

export const APP_NAME = "Aesplin Dictation";
const ON_A_MAC = platform() === "macos";
/** MedASR's id in the model catalog: "{HF repo}/{default file}". */
export const MODEL_ID = "handy-computer/medasr-gguf/medasr-Q8_0.gguf";
const MEDASR_REPO = "handy-computer/medasr-gguf/";
/** Any MedASR file (another quantisation counts too). */
export const isMedasrModel = (id: string | undefined | null) =>
  !!id && id.startsWith(MEDASR_REPO);
/** Everyday Dictation's two general models (Cohere Transcribe 2), as in
 * `EVERYDAY_MODELS` in dictation_modes.rs. */
export const EVERYDAY_MODELS = {
  light:
    "handy-computer/cohere-transcribe-2.0-nano-gguf/cohere-transcribe-2.0-nano-Q8_0.gguf",
  better:
    "handy-computer/cohere-transcribe-2.0-gguf/cohere-transcribe-2.0-Q8_0.gguf",
} as const;
export const COHERE_URL =
  "https://huggingface.co/CohereLabs/cohere-transcribe-2.0";
export const TERMS_URL =
  "https://developers.google.com/health-ai-developer-foundations/terms";
export const MEDASR_URL = "https://huggingface.co/google/medasr";
export const HANDY_URL = "https://github.com/cjpais/Handy";

const MIC_LABEL = {
  ready: `${APP_NAME} is ready. Hold to dictate, or click to start and click again to stop.`,
  getting_ready: "Getting ready. It turns red when sound arrives.",
  no_sound: "No sound from the microphone. Release, or click again, to stop.",
  listening: "Listening. Release, or click again, to stop.",
  writing: "Writing…",
};
/** Everyday Dictation (letters, emails) names itself while it runs. */
const EVERYDAY_MIC_LABEL: typeof MIC_LABEL = {
  ...MIC_LABEL,
  getting_ready:
    "Everyday Dictation is getting ready. It turns red when sound arrives.",
  listening:
    "Everyday Dictation is listening. Release, or click again, to stop.",
  writing: "Everyday Dictation is writing…",
};

/** The sentences in which a word that is taught is read out. */
const THIS_MORNING = (word: string) =>
  `“We talked about ${word} again this morning.”`;
const THE_REPORT = (word: string) =>
  `“Please send the ${word} report to me today.”`;

export const S = {
  tagline: "Medical dictation that runs on this computer",

  setup: {
    step: (n: number, of: number) => `Step ${n} of ${of}`,
    welcomeTitle: `Welcome to ${APP_NAME}`,
    welcomeBody: `${APP_NAME} types what you dictate wherever your cursor is: your EMR, a letter, an email. It uses MedASR, Google's speech model trained on medical dictation, and runs entirely on this computer. Your voice is never sent anywhere.`,
    termsTitle: "Before MedASR is downloaded (about 130 MB)",
    termsPoints: [
      "MedASR is made by Google and provided under Google's Health AI Developer Foundations terms.",
      "It is not a medical device. Speech recognition makes mistakes, especially with drug names, doses and dates.",
      "Read every dictation before it becomes part of a patient's record.",
    ],
    readTerms: "Read Google's terms",
    agree:
      "I have read and agree to Google's Health AI Developer Foundations terms, and I will review all dictated text.",
    agreeAndDownload: "Agree and download",
    continue: "Continue",
    back: "Back",

    downloadTitle: "Getting things ready",
    downloading: "Downloading MedASR",
    verifying: "Checking the download",
    downloaded: "MedASR is ready",
    downloadStopped: "Download stopped",
    downloadFailed:
      "The download didn't finish. Check your internet connection and try again.",
    stillConnecting:
      "Still connecting… MedASR downloads from huggingface.co. If your network blocks that site, ask your IT team to allow it, or try another network.",
    retry: "Try again",
    microphoneTitle: "Choose your microphone",
    microphoneHint:
      "Use the microphone you dictate with. A headset or dictation microphone works best.",
    micBlocked: ON_A_MAC
      ? `Your Mac is keeping the microphone from ${APP_NAME}. Turn on ${APP_NAME} in the settings, then come back.`
      : "Windows is blocking microphone access for desktop apps. Turn on “Let desktop apps access your microphone”, then come back.",
    openMicSettings: "Open microphone settings",
    checkAgain: "Check again",
    waitForDownload: "Continue once the download finishes",
    waitForTyping: `Continue once ${APP_NAME} is allowed to type`,

    tryTitle: "Try it",
    tryIntro:
      "Click in the box below. Then hold your shortcut, say a sentence, and let go.",
    trySay: "Try saying:",
    tryExample: "“Impression colon no acute findings period”",
    tryPlaceholder: "Your words will appear here…",
    tapNote:
      "For longer dictation, double-tap the shortcut to keep listening, then press it once to stop.",
    autostart: `Start ${APP_NAME} when I ${ON_A_MAC ? "log in to this Mac" : "sign in to Windows"}`,
    finish: "Finish",
  },

  /** Only on a Mac, which asks before an app may do this. */
  typing: {
    title: `Let ${APP_NAME} type for you`,
    why: "Your Mac asks for your permission before an app may type into other apps, or hear its shortcut while you use them. It calls this controlling your Mac.",
    steps: `Click the button, then “Open System Settings” when your Mac asks, and turn on the switch beside ${APP_NAME}.`,
    stepsChoosingApps: `Click the button, then go to Privacy & Security, System & App Protection Override. If ${APP_NAME} is in the list already, remove it with −. Click +, choose ${APP_NAME}, then “Override System Protections”. With “Choose Apps” the shortcut doesn't work.`,
    someApps: `${APP_NAME} is allowed only in the apps you chose, so its shortcut doesn't work. In System & App Protection Override, change it to “Override System Protections”.`,
    allow: "Allow typing",
    allowed: "Allowed",
  },

  status: {
    ready: "Ready to dictate",
    notAllowed: "Not allowed to type yet",
    recording: "Listening…",
    transcribing: "Writing…",
    loading: "Loading MedASR…",
    notDownloaded: "MedASR isn't downloaded",
    downloadNow: "Download MedASR",
    loadFailed: "MedASR couldn't load",
    loadFailedHelp: `MedASR couldn't be loaded, so dictation won't work. Try again; if it keeps failing, restart ${APP_NAME}.`,
    tryAgain: "Try again",
  },

  tabs: {
    dictate: "Dictate",
    settings: "Settings",
    autotext: "Auto Text",
    history: "Recent",
    help: "Help",
  },

  dictate: {
    shortcutLabel: "Medical Dictation",
    everydayLabel: "Everyday Dictation",
    everydayHint: "For letters, emails and greetings.",
    holdOrDoubleTap:
      "Hold to talk and let go. For longer dictation, double-tap to keep listening, then press once to stop.",
    holdOrToggle:
      "Hold to talk and let go, or tap once to start and again to stop.",
    pushToTalk: "Hold to talk, let go to stop.",
    toggle: "Press once to start, again to stop.",
    floatingMicHint:
      "Or use the floating microphone on your screen: hold it, or click it to start and stop.",
    change: "Change",
    micButton: (name: string, behaviour: string) =>
      `Microphone button: ${name}. ${behaviour}`,
    whereTitle: "Where does the text go?",
    whereBody:
      "Wherever your cursor is. Click into the EMR field first, then dictate. Say punctuation (“period”, “comma”) and “new paragraph”.",
    testTitle: "Practice box",
    testPlaceholder: "Click here, then dictate to test…",
    clear: "Clear",
    commandsLink: "See all spoken commands",
  },

  settings: {
    medical: "Medical Dictation",
    medicalNote:
      "For clinical notes. Medical Dictation uses MedASR and types the punctuation you say, such as “period” and “new paragraph”.",
    autoPunctuationTitle: "Auto Punctuation",
    autoPunctuationDescription:
      "Also keep punctuation MedASR adds by itself. Off: only the punctuation you dictate is typed.",
    everyday: "Everyday Dictation",
    everydayNote:
      "For letters, emails and greetings. Everyday Dictation uses a general speech model instead of MedASR. It writes its own punctuation, and can also follow the punctuation you say.",
    pauseMediaTitle: "Pause media while dictating",
    pauseMediaDescription:
      "Pauses music and videos while you dictate, then resumes them. Works with browsers, Spotify and most players. Anything that won't pause keeps playing: Mute While Recording silences it.",
    controls: "Floating microphone and record button",
    microphone: "Microphone and sound",
    startup: "Startup",
    pasteMethod: "Putting text into other apps",
    pasteMethodNote: `How ${APP_NAME} puts your words where your cursor is. If text doesn't appear in an app, try the next option. You can also change this by right-clicking the floating microphone or the ${APP_NAME} icon ${ON_A_MAC ? "in the menu bar" : "by the clock"} and choosing Paste Method.`,
    privacy: "Privacy",
    privacyNote: `Choose what ${APP_NAME} keeps on this computer after each dictation. Nothing ever leaves this computer, and audio is never played back here. The last dictation is also held in memory for up to 10 minutes, even with Nothing kept, so that you can paste it again. So is the recording of a dictation you discard, or that couldn't be written, so that you can bring it back. Neither is ever saved from there. A word you teach by voice is kept until you forget it: how it is spelled, and numbers for how it sounds. Its recordings aren't kept.`,
  },

  privacy: {
    keepTitle: {
      medical: "Keep Medical dictations",
      everyday: "Keep Everyday dictations",
    },
    keepDescription: {
      medical:
        "Nothing, the default, saves no audio or text, even when a dictation fails. Text only lets Recent recover a dictation that went into the wrong place. Changing this doesn't remove what is already kept.",
      everyday:
        "Recent dictations let you recover text that went into the wrong place. With Nothing, no audio or text is saved, even when a dictation fails. Changing this doesn't remove what is already kept.",
    },
    keepOptions: {
      text_and_audio: "Text and audio",
      text_only: "Text only",
      nothing: "Nothing",
    },
    deleteTitle: "Delete all history now",
    deleteDescription:
      "Removes every kept dictation, its text and audio, from this computer, and what is held in memory. Words you taught by voice stay, under Auto Text.",
    delete: "Delete all",
    confirm: "Click again to delete",
    deleted: "Deleted",
  },

  everyday: {
    modelTitle: "Model",
    modelDescription:
      "Light suits slower computers; Better is more accurate but needs a faster computer. Both run on this computer and need a one-time download.",
    off: "Off",
    light: "Light (about 530 MB)",
    better: "Better (about 2.4 GB)",
    recommendLight: "Light is recommended for this computer.",
    credit: "Cohere Transcribe 2 by Cohere, under the Apache 2.0 licence.",
    punctuationTitle: "Spoken punctuation",
    punctuationDescription:
      "Say “comma”, “question mark” or “new paragraph” to type them. Pause before “period”, “colon” and “new line”, so that “a period of two weeks” stays as words.",
    micButtonTitle: "Record button starts",
    micButtonDescription:
      "Which dictation the microphone's record button starts. The keyboard shortcuts stay as set above.",
    medical: "Medical Dictation",
    everyday: "Everyday Dictation",
  },

  /** Of a model chosen in Settings. */
  download: {
    downloading: (percent: number) => `Downloading… ${percent}%`,
    verifying: "Checking the download…",
    notDownloaded: "Not downloaded yet.",
    download: "Download",
    failed:
      "The download didn't finish. Check your internet connection and try again.",
    ready: "Downloaded and ready.",
  },

  secondTypist: {
    title: "Second typist",
    description:
      "Everyday Dictation's Light model listens as well. Where MedASR writes a word that doesn't exist, “no” for “now” or “new”, or gets a date such as “May 2026” wrong, the second typist's words go in. Where they disagree about any other “no”, a number, or opposites such as “regular” and “irregular”, or MedASR left something out, nothing changes. A card beside the floating microphone lists both until your next dictation, so that you can check them. Needs a one-time download of about 530 MB, and up to 1 GB of memory.",
    lowMemory:
      "This computer has too little memory for the second typist. It would slow everything down.",
    noFloatingMic:
      "Switch on the floating microphone too. The card with the words to check is beside it.",
    wrote: (typed: string) => `MedASR wrote “${typed}”.`,
    heard: (heard: string) => `The second typist heard “${heard}”.`,
    alsoHeard: (heard: string) => `The second typist also heard “${heard}”.`,
    heardNothing: "The second typist didn't hear this.",
  },

  pasteMethod: {
    title: {
      ctrl_v: `Paste with ${ON_A_MAC ? "Command-V" : "Ctrl+V"}`,
      shift_insert: "Paste with Shift+Insert",
      direct: "Direct",
    },
    description: {
      ctrl_v:
        "Fastest, and works in most apps. Undo removes the whole dictation at once.",
      shift_insert:
        "Another paste shortcut. Try it when an app ignores Ctrl+V, which some older programs do.",
      direct: `Types your words letter by letter, as if on the keyboard. Use it for apps where pasting isn't possible${ON_A_MAC ? ", and for Citrix and Remote Desktop, where pasting may bring in what you copied before" : ""}. Slower for longer text, and undo may remove it a few letters at a time.`,
    },
    recommended: "Recommended",
  },

  microphones: {
    title: "Microphones, in order",
    note: "Aesplin uses the first one that is plugged in.",
    systemDefault: ON_A_MAC ? "Your Mac's default" : "Windows default",
    alwaysLast: "Always last",
    states: {
      in_use: "In use",
      plugged_in: "Plugged in",
      not_plugged_in: "Not plugged in",
      would_not_open: "Couldn't be opened",
    },
    moveUp: (name: string) => `Move ${name} up`,
    moveDown: (name: string) => `Move ${name} down`,
    remove: (name: string) => `Remove ${name}`,
    add: "Add a microphone",
    noneToAdd: "No other microphone is plugged in.",
    cantList: `${ON_A_MAC ? "Your Mac" : "Windows"} couldn't say which microphones are plugged in. Try again in a moment.`,
    noMicrophone: "No microphone is plugged in.",
    usingInstead: (used: string | null, first: string, pluggedIn: boolean) =>
      `Using ${used ?? `${ON_A_MAC ? "your Mac's" : "the Windows"} default microphone`}. ${first} ${pluggedIn ? "couldn't be opened" : "isn't plugged in"}.`,
  },

  floatingMic: {
    title: "Floating microphone",
    description:
      "A small microphone that stays on screen, like the DragonBar. Blue means ready, red means it hears you, and the ring around it grows with your voice. Hold it to dictate, or click once to start and again to stop. Drag it by the dots.",
    positionTitle: "Floating microphone position",
    positionDescription:
      "Move it back to the bottom-right corner of the main screen.",
    reset: "Reset position",
    /** Its tooltip, by dictation and by `Light` in mic_light.rs. */
    label: { medical: MIC_LABEL, everyday: EVERYDAY_MIC_LABEL },
    dotTitle: "Dot beside the cursor",
    dotDescription:
      "A small dot next to your text cursor while you dictate: grey is getting ready, red is listening, amber is writing. It can't show in Citrix or Remote Desktop, where the floating microphone still shows them.",
  },

  card: {
    dismiss: "Dismiss",
  },

  shortcutBehaviour: {
    medicalTitle: "Medical shortcut behaviour",
    medicalDescription:
      "How the Medical Dictation shortcut starts and stops dictation. The floating microphone works the same way, but never needs a double-tap.",
    everydayTitle: "Everyday shortcut behaviour",
    everydayDescription:
      "How the Everyday Dictation shortcut starts and stops dictation. This is separate from the Medical Dictation shortcut.",
    holdOrDoubleTap: "Hold, or double-tap",
    holdOrToggle: "Hold, or tap once",
    pushToTalk: "Hold",
    toggle: "Toggle",
  },

  micButton: {
    title: "Microphone button",
    description:
      "Use the record button on a dictation microphone (PowerMic, SpeechMike and similar) instead of the keyboard.",
    none: "Not set up",
    setUp: "Set up",
    change: "Change",
    remove: "Remove",
    waiting:
      "Press and release the record button on your microphone. With a slide switch, start at STOP, then slide to REC and back to STOP…",
    cancel: "Cancel",
    learned: (name: string) => `Using ${name}`,
    learnedSlider: (name: string) => `Using the slide switch on ${name}`,
    slider: "Slide to REC to dictate, slide away to stop.",
    notFound:
      "No button press was detected. Make sure the microphone is plugged in, then try again.",
    keystrokeTip:
      "If your microphone's software can make the button send a key instead, choose that key as the shortcut above.",
    behaviourTitle: "Microphone button behaviour",
    behaviourDescription:
      "How the record button starts and stops dictation. This is separate from the keyboard shortcut.",
    holdOrToggle: "Hold, or press once",
    pushToTalk: "Hold",
    toggle: "Toggle",
  },

  history: {
    title: "Recent dictations",
    note: (n: number) =>
      `The last ${n} dictations are kept on this computer, in case text went to the wrong place.`,
    empty: "Nothing yet. Your dictations will appear here.",
    copy: "Copy",
    copied: "Copied",
    delete: "Delete",
    clearHelp: "Change how many are kept in Settings → Privacy.",
    addReplacement: "Add as replacement",
    notKept: (mode: "medical" | "everyday") =>
      `${mode === "medical" ? "Medical" : "Everyday"} dictations aren't kept.`,
    keepingNothing:
      "Dictations aren't kept on this computer. Change this in Settings → Privacy.",
  },

  autoText: {
    title: "Replacements",
    note: `After every dictation, ${APP_NAME} swaps the words on the left for the words on the right, anywhere in a sentence. Only whole words are swapped, so “U” never changes “US”. Works in Medical and Everyday Dictation.`,
    empty:
      "No replacements yet. Add one below, for example “afib” → “atrial fibrillation”.",
    from: "When it writes",
    to: "Change it to",
    fromPlaceholder: "When it writes…",
    toPlaceholder: "Change it to…",
    on: "On",
    exactCase: "Exact capitals",
    anyCase: "Any capitals",
    exactCaseOnly: "Exact capitals only",
    caseHelp: "Click to switch between exact capitals and any capitals",
    add: "Add",
    update: "Update",
    delete: (from: string) => `Delete “${from}”`,
    movedTitle: "Your Words list has moved here",
    movedNote: `${APP_NAME} no longer guesses at similar words. For each word below, add what it writes when it gets it wrong. Until then, the word changes nothing.`,
    moved: "Moved from Words",
    movedPlaceholder: "What does it write?",
    movedLabel: (word: string) => `What does it write instead of “${word}”?`,
    tip: "Tip: in Recent, select a word and choose “Add as replacement”.",
    tryTitle: "Try it",
    tryNote: "Nothing is saved or pasted.",
    tryPlaceholder: "Type a sentence, for example: Start a pixa ban 5 mg QD",
    reviewNote:
      "A replacement changes every dictation that matches it. Check new ones here first, especially drug names and doses.",
  },

  teach: {
    title: "Teach a word by voice",
    note: `For names and other words that ${APP_NAME} gets wrong. Type the word, then say it a few times. From then on it is typed that way nearly every time you say it, in Medical and Everyday Dictation. Still check names when you proofread.`,
    placeholder: "Type the word as it should be written…",
    start: "Teach",
    again: "Teach again",
    forget: (word: string) => `Forget “${word}”`,
    step: (n: number) => `${n} of ${n > 4 ? 6 : 4}`,
    /** Beside that, once the microphone hears. */
    speak: "Speak now",
    /** What to say, by the good recordings so far. The sentences are read out,
     * because a word sounds different in the middle of one. The last two are
     * only for a word that comes out different each time. */
    say: [
      (word: string) => `Say “${word}”.`,
      (word: string) => `Say “${word}” again.`,
      (word: string) => `Now read this out: ${THIS_MORNING(word)}`,
      (word: string) => `And this: ${THE_REPORT(word)}`,
      (word: string) =>
        `It sounded different each time. Read this again: ${THIS_MORNING(word)}`,
      (word: string) => `And this again: ${THE_REPORT(word)}`,
    ],
    tryAgain: "Try again",
    cancel: "Cancel",
    done: (word: string) => `Done. Say “${word}” in a dictation to try it.`,
    problems: {
      nothing: "No words were heard.",
      silent: "No sound came from the microphone. Is it muted?",
      no_microphone: "The microphone couldn't be opened.",
      different: "That sounded different from the time before. Say it again.",
      not_in_sentence:
        "The word wasn't heard in that sentence. Read it again, or cancel and start over.",
      stopped: "Stopped. Choose Try again to go on.",
      too_many: "No more words can be taught. Forget one first.",
      failed: "Something went wrong. Please try again.",
    } satisfies Record<TeachProblem, string>,
    tip: "Very short words are easily mistaken for others. Teach them with the word before, such as “Dr. Borg”. If a word is typed where you didn't say it, forget it and teach it again.",
  },

  help: {
    commandsTitle: "Spoken commands",
    commandsIntro:
      "Say these words where you want the punctuation. Everything else you say is typed as words.",
    say: "Say",
    get: "You get",
    headingsTitle: "Section headings",
    headingsBody:
      "MedASR recognises common section names, such as “impression” or “plan”, and writes them in capitals. Follow them with “colon”: “impression colon no acute findings period” gives “IMPRESSION: No acute findings.”",
    tipsTitle: "Tips for accuracy",
    tips: [
      `The floating microphone shows what ${APP_NAME} is doing: blue is ready, grey is getting ready, red is listening, amber is writing. The red ring grows with your voice. If it stays grey with an exclamation mark, no sound is arriving: check that the microphone isn’t muted. While you dictate, a stethoscope on it means Medical Dictation and an envelope means Everyday Dictation.`,
      `If ${APP_NAME} knows that your text didn't go in, or heard no words, a card beside the floating microphone says so, and a red “!” stays on the microphone until you choose Dismiss or dictate again. It can't always know, so check that your words are there.`,
      "To throw a dictation away, right-click the floating microphone and choose Discard Dictation. You can bring it back for 10 minutes from the same menu. Esc doesn't discard it; it goes to the app you are in.",
      "Speak at a steady pace in full phrases, as you would for a transcriptionist.",
      "Use a headset or dictation microphone; laptop microphones pick up the room.",
      "Spell out unusual drug names in a review. If one keeps coming out wrong, teach it by voice under Auto Text.",
      "If your computer has 8 GB of memory or more, try the second typist, in Settings. It corrects words that don't exist and wrong dates, and a card beside the floating microphone lists what to check.",
      "Everyday Dictation, for letters and emails, writes its own punctuation. It also follows spoken period, comma, colon, semicolon, question mark, exclamation mark, new line and new paragraph; pause before “period”, “colon” and “new line”.",
      "Medical Dictation does not write people’s names reliably. Its model was trained on recordings with names removed, so where you say a doctor’s name it often leaves a blank, “___”. Teach it the names you use often, by voice under Auto Text. Type the others, or dictate them with Everyday Dictation.",
      "Dates and very new drug names are the most common mistakes. Always proofread.",
    ],
    aboutTitle: "About",
    version: (v: string) => `${APP_NAME} ${v}`,
    aboutBody: `${APP_NAME} is Handy, the free, open-source dictation app, customised for medical dictation. It runs Google's MedASR model on this computer through transcribe.cpp.`,
    disclaimer: `${APP_NAME} is a typing aid, not a medical device. You are responsible for reviewing everything it types.`,
    medasrCredit:
      "MedASR by Google, under the Health AI Developer Foundations terms.",
    handyCredit: `Handy, by CJ Pais and contributors, does the recording, transcription and typing. ${APP_NAME} depends on it and takes its updates. Both are MIT licensed.`,
    openData: "Open data folder",
    openLogs: "Open logs",
    links: {
      terms: "Google's terms",
      medasr: "About MedASR",
      handy: "Handy",
    },
  },
};

interface CardWords {
  title: string;
  sentence: string;
}

/** The card beside the floating microphone, for each dictation notice and
 * message. Which button goes with it is decided in card.rs. */
const CARDS: Record<
  Exclude<
    CardText,
    // Not about a dictation, or never raised here.
    "FileTranscriptionFailed" | "FilePostProcessFailed" | "PostProcessFailed"
  >,
  CardWords
> = {
  DiscardedMedical: {
    title: "Discarded",
    sentence: "Medical, dictated just now.",
  },
  DiscardedEveryday: {
    title: "Discarded",
    sentence: "Everyday, dictated just now.",
  },
  NoSound: {
    title: "No sound from the microphone",
    sentence: "Is it muted?",
  },
  CheckWords: {
    title: "Check these words",
    sentence: "Your text has the words in bold.",
  },
  WritingItNow: {
    title: "Writing it now",
    sentence: "It goes in where your cursor is.",
  },
  BringBackNeedsClick: {
    title: "Not written yet",
    sentence: "Click where your text should go, then bring it back.",
  },
  PasteFailed: {
    title: "Your text didn't go in",
    sentence: "Click where it should go, then paste it again.",
  },
  PasteBlockedElevated: {
    title: "Your text didn't go in",
    sentence: `That app runs as administrator, so ${APP_NAME} can't paste into it. Click in another app, then paste it again.`,
  },
  TypingStopped: {
    title: "Only part went in",
    sentence:
      "Typing stopped partway. Delete the part that was typed, then use Paste Last Dictation.",
  },
  PasteLastNeedsClick: {
    title: "Nothing pasted yet",
    sentence: "Click where your text should go, then paste it.",
  },
  NothingHeld: {
    title: "That dictation is gone",
    sentence: "It is held for only 10 minutes. Please dictate it again.",
  },
  NoWordsHeard: {
    title: "No words heard",
    sentence: "Is the right microphone close to you?",
  },
  MicrophoneSilent: {
    title: "No sound from the microphone",
    sentence: "Is it muted, or is another one chosen?",
  },
  MicrophoneStopped: {
    title: "The microphone stopped",
    sentence:
      "Anything you say after that isn't heard. Check the end of your text.",
  },
  NoMicrophone: {
    title: "No microphone found",
    sentence: "Plug one in, then dictate again.",
  },
  MicPermissionDenied: {
    title: "The microphone is blocked",
    sentence: `Allow it in ${ON_A_MAC ? "System Settings, under Privacy & Security" : "Windows Settings, under Privacy & security"}, Microphone.`,
  },
  RecordingFailed: {
    title: "Recording didn't start",
    sentence: "Nothing was recorded. Try again, or try another microphone.",
  },
  ModelLoadFailed: {
    title: "The speech model didn't load",
    sentence: `Dictation can't be written without it. Try again, or restart ${APP_NAME}.`,
  },
  NoModelSelected: {
    title: "No speech model yet",
    sentence: `Open ${APP_NAME} to download it.`,
  },
  TranscriptionFailed: {
    title: "Your dictation wasn't written",
    sentence: "Something went wrong. Please try again.",
  },
  TranscriptionOutOfMemory: {
    title: "Your dictation wasn't written",
    sentence:
      "This computer ran out of memory. Close some programs, then try again.",
  },
};

export const cardText = (text: CardText): CardWords | undefined =>
  (CARDS as Partial<Record<CardText, CardWords>>)[text];

export const CARD_BUTTONS: Record<CardButton, string> = {
  PasteAgain: "Paste again",
  Microphone: "Microphone",
  BringBack: "Bring it back",
  TryAgain: "Try again",
};

/** How a keyboard shortcut can start and stop dictation. Medical and
 * Everyday Dictation each choose one. */
export const SHORTCUT_BEHAVIOURS: {
  value: ShortcutActivation;
  label: string;
  description: string;
}[] = [
  {
    value: "hold_or_double_tap",
    label: S.shortcutBehaviour.holdOrDoubleTap,
    description: S.dictate.holdOrDoubleTap,
  },
  {
    value: "hold_or_toggle",
    label: S.shortcutBehaviour.holdOrToggle,
    description: S.dictate.holdOrToggle,
  },
  {
    value: "push_to_talk",
    label: S.shortcutBehaviour.pushToTalk,
    description: S.dictate.pushToTalk,
  },
  {
    value: "toggle",
    label: S.shortcutBehaviour.toggle,
    description: S.dictate.toggle,
  },
];

/** What a shortcut behaviour does, for the Dictate tab. */
export const behaviourText = (activation: ShortcutActivation) =>
  SHORTCUT_BEHAVIOURS.find((b) => b.value === activation)?.description ??
  S.dictate.holdOrDoubleTap;

/** The microphone button's own behaviours. Double-tap is left out: one
 * press of a button already means "start". */
/** The ways of putting text into other apps that Settings offers, in order. */
export const PASTE_METHODS = (
  ["ctrl_v", "shift_insert", "direct"] as const satisfies readonly PasteMethod[]
).filter((method) => !(ON_A_MAC && method === "shift_insert"));

export const MIC_BUTTON_BEHAVIOURS: {
  value: ShortcutActivation;
  label: string;
  description: string;
}[] = [
  {
    value: "hold_or_toggle",
    label: S.micButton.holdOrToggle,
    description: S.dictate.holdOrToggle,
  },
  {
    value: "push_to_talk",
    label: S.micButton.pushToTalk,
    description: S.dictate.pushToTalk,
  },
  { value: "toggle", label: S.micButton.toggle, description: S.dictate.toggle },
];

/** Spoken commands and what they produce, for the Help table. */
export const SPOKEN_COMMANDS: [string, string][] = [
  ["period  /  full stop", "."],
  ["comma", ","],
  ["colon", ":"],
  ["semicolon", ";"],
  ["question mark", "?"],
  ["exclamation point", "!"],
  ["new line", "line break"],
  ["new paragraph", "blank line"],
  ["number one  …  number two", "numbered list"],
  ["open bracket  …  close bracket", "( … )"],
  ["open paren  …  close paren", "( … )"],
  ["hyphen  /  dash", "-  /  –"],
  ["slash", "/"],
  ["percent", "%"],
  ["point  (5 point 5)", "5.5"],
];
