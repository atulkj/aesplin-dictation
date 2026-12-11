import React, { useEffect, useRef, useState } from "react";
import { emitTo, listen } from "@tauri-apps/api/event";
import { commands } from "@/bindings";
import { OPEN_TAB_EVENT } from "@/aesplin/strings";

type State = "idle" | "recording" | "transcribing";

const LABEL: Record<State, string> = {
  idle: "Aesplin Dictation is ready. Hold to dictate, or click to start and click again to stop.",
  recording: "Listening. Release, or click again, to stop.",
  transcribing: "Writing…",
};

/** The always-on-top microphone: grip to drag, button to dictate. */
export const FloatingMic: React.FC = () => {
  const [state, setState] = useState<State>("idle");
  const pressed = useRef(false);

  useEffect(() => {
    commands.isRecording().then((recording) => {
      if (recording) setState("recording");
    });
    const unlisten = listen<string>("dictation-state", (event) => {
      const next = event.payload as State;
      if (next === "idle" || next === "recording" || next === "transcribing")
        setState(next);
    });
    return () => {
      unlisten.then((u) => u());
    };
  }, []);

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

  // Right-click opens the main window on Settings.
  const openSettings = (e: React.MouseEvent) => {
    e.preventDefault();
    commands.showMainWindowCommand();
    emitTo("main", OPEN_TAB_EVENT, "settings");
  };

  return (
    <div className="fm" data-state={state} onContextMenu={openSettings}>
      <div
        className="fm-grip"
        data-tauri-drag-region
        title="Drag to move. Right-click for settings."
      >
        <span data-tauri-drag-region />
        <span data-tauri-drag-region />
        <span data-tauri-drag-region />
      </div>
      <button
        type="button"
        className="fm-button"
        aria-label={LABEL[state]}
        title={LABEL[state]}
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
      </button>
    </div>
  );
};
