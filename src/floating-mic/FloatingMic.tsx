import React, { useEffect, useRef, useState } from "react";
import { emit, listen } from "@tauri-apps/api/event";
import { commands, events, type Notice } from "@/bindings";

type State = "idle" | "recording" | "transcribing";

type Mode = "medical" | "everyday";

const LABEL: Record<State, string> = {
  idle: "Aesplin Dictation is ready. Hold to dictate, or click to start and click again to stop.",
  recording: "Listening. Release, or click again, to stop.",
  transcribing: "Writing…",
};

/** Everyday Dictation (letters, emails) names itself while it runs. */
const EVERYDAY_LABEL: Record<State, string> = {
  ...LABEL,
  recording:
    "Everyday Dictation is listening. Release, or click again, to stop.",
  transcribing: "Everyday Dictation is writing…",
};

/** The always-on-top microphone: grip to drag, button to dictate. */
export const FloatingMic: React.FC = () => {
  const [state, setState] = useState<State>("idle");
  const [mode, setMode] = useState<Mode>("medical");
  const [failed, setFailed] = useState(false);
  const pressed = useRef(false);

  // The "!", until the last dictation's failure is dismissed (see card.rs).
  useEffect(() => {
    const show = (notices: Notice[]) =>
      setFailed(notices.some((notice) => notice.source === "dictation"));
    const unlisten = events.noticesChanged.listen((event) =>
      show(event.payload.notices),
    );
    unlisten.then(commands.getActiveNotices).then(show);
    return () => {
      unlisten.then((u) => u());
    };
  }, []);

  useEffect(() => {
    commands.isRecording().then((recording) => {
      if (recording) setState("recording");
    });
    const unlisten = listen<string>("dictation-state", (event) => {
      const next = event.payload as State;
      if (next === "idle" || next === "recording" || next === "transcribing")
        setState(next);
    });
    // Sent when a dictation starts, before it shows as recording.
    const unlistenMode = listen<string>("dictation-mode", (event) => {
      setMode(event.payload === "everyday" ? "everyday" : "medical");
    });
    return () => {
      unlisten.then((u) => u());
      unlistenMode.then((u) => u());
    };
  }, []);

  const everyday = mode === "everyday" && state !== "idle";
  const label = (everyday ? EVERYDAY_LABEL : LABEL)[state];

  // Press and release go to the backend like the keyboard shortcut does, so
  // a short click locks dictation on and a long hold is push-to-talk.
  const press = (e: React.PointerEvent<HTMLButtonElement>) => {
    if (e.button !== 0 || pressed.current) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    pressed.current = true;
    commands.floatingMicPress(true);
  };
  const release = () => {
    if (!pressed.current) return;
    pressed.current = false;
    commands.floatingMicPress(false);
  };

  // Right-click shows the tray icon's menu (floating_mic.rs, MENU_EVENT).
  const openMenu = (e: React.MouseEvent) => {
    e.preventDefault();
    emit("floating-mic-menu");
  };

  return (
    <div
      className="fm"
      data-state={state}
      data-everyday={everyday || undefined}
      onContextMenu={openMenu}
    >
      <div
        className="fm-grip"
        data-tauri-drag-region
        title="Drag to move. Right-click for the menu."
      >
        <span data-tauri-drag-region />
        <span data-tauri-drag-region />
        <span data-tauri-drag-region />
      </div>
      <button
        type="button"
        className="fm-button"
        aria-label={label}
        title={label}
        onPointerDown={press}
        onPointerUp={release}
        onPointerCancel={release}
        onLostPointerCapture={release}
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <rect
            x="8.5"
            y="2.5"
            width="7"
            height="12"
            rx="3.5"
            fill="currentColor"
          />
          <path
            d="M5.5 11.5a6.5 6.5 0 0 0 13 0M12 18v3.2M8.5 21.3h7"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
          />
        </svg>
        {state !== "idle" &&
          (everyday ? (
            <svg className="fm-badge" viewBox="0 0 16 16" aria-hidden="true">
              <circle cx="8" cy="8" r="7" />
              <rect x="4" y="5.25" width="8" height="5.5" rx="0.75" />
              <path d="M4 5.25 8 8.5l4-3.25" />
            </svg>
          ) : (
            <svg className="fm-badge" viewBox="0 0 16 16" aria-hidden="true">
              <circle cx="8" cy="8" r="7" />
              <path d="M4.25 4v2.25a2.25 2.25 0 0 0 4.5 0V4M6.5 8.5v1a2.25 2.25 0 0 0 4.5 0v-.75" />
              <circle cx="11" cy="7.5" r="1.25" />
            </svg>
          ))}
        {failed && <span className="fm-failed" aria-hidden="true" />}
      </button>
    </div>
  );
};
