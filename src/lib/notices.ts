import type { TFunction } from "i18next";
import { platform } from "@tauri-apps/plugin-os";
import type { NoticeCode } from "@/bindings";

interface NoticeDisplay {
  title: string;
  // Without one, the Live overlay shows the notice's detail instead.
  explanation?: (t: TFunction) => string;
}

// Aesplin: the Paste Last Dictation shortcut, unless the user changed it.
const PASTE_LAST = {
  shortcut: `${platform() === "macos" ? "Option" : "Alt"} + Shift + V`,
};

// See "Error notices" in AGENTS.md for how to add a code.
const NOTICE_DISPLAY: Record<NoticeCode, NoticeDisplay> = {
  TranscriptionFailed: {
    title: "errors.transcriptionFailedTitle",
  },
  PasteFailed: {
    title: "errors.pasteFailedTitle",
    explanation: (t) => t("errors.pasteFailed", PASTE_LAST),
  },
  PasteBlockedElevated: {
    title: "errors.pasteBlockedElevatedTitle",
    explanation: (t) => t("errors.pasteBlockedElevated"),
  },
  NoMicrophone: {
    title: "errors.noInputDeviceTitle",
    explanation: (t) => t("errors.noInputDevice"),
  },
  MicrophoneSilent: {
    title: "errors.microphoneSilentTitle",
    explanation: (t) => t("errors.microphoneSilent"),
  },
  MicPermissionDenied: {
    title: "errors.micPermissionDeniedTitle",
    explanation: (t) =>
      t(`errors.micPermissionDenied.${platform()}`, {
        defaultValue: t("errors.micPermissionDenied.generic"),
      }),
  },
  RecordingFailed: {
    title: "errors.recordingFailedTitle",
  },
  ModelLoadFailed: {
    title: "errors.modelLoadFailedTitle",
    explanation: (t) => t("errors.modelLoadFailed"),
  },
  NoModelSelected: {
    title: "errors.noModelSelectedTitle",
    explanation: (t) => t("errors.noModelSelected"),
  },
  PostProcessFailed: {
    title: "errors.postProcessFailedTitle",
    explanation: (t) => t("errors.postProcessFailed"),
  },
  FileTranscriptionFailed: {
    title: "errors.fileTranscriptionFailedTitle",
  },
  FilePostProcessFailed: {
    title: "errors.filePostProcessFailedTitle",
    explanation: (t) => t("errors.filePostProcessFailed"),
  },
  // Aesplin: a dictation that ran out of memory says what to do.
  TranscriptionOutOfMemory: {
    title: "errors.transcriptionOutOfMemoryTitle",
    explanation: (t) => t("errors.transcriptionOutOfMemory"),
  },
  // Aesplin: Direct typing stopped because another window came to the front.
  TypingStopped: {
    title: "errors.typingStoppedTitle",
    explanation: (t) => t("errors.typingStopped", PASTE_LAST),
  },
  // Aesplin: Paste Last Dictation, from the tray icon's menu.
  PasteLastNeedsClick: {
    title: "errors.pasteLastNeedsClickTitle",
    explanation: (t) => t("errors.pasteLastNeedsClick", PASTE_LAST),
  },
  // Aesplin: see `card.rs`, whose card has shorter words for all of these.
  NoWordsHeard: {
    title: "errors.noWordsHeardTitle",
    explanation: (t) => t("errors.noWordsHeard"),
  },
  MicrophoneStopped: {
    title: "errors.microphoneStoppedTitle",
    explanation: (t) => t("errors.microphoneStopped"),
  },
  NothingHeld: {
    title: "errors.nothingHeldTitle",
    explanation: (t) => t("errors.nothingHeld"),
  },
  BringBackNeedsClick: {
    title: "errors.bringBackNeedsClickTitle",
    explanation: (t) => t("errors.bringBackNeedsClick"),
  },
};

export const noticeDisplay = (code: NoticeCode) => NOTICE_DISPLAY[code];
