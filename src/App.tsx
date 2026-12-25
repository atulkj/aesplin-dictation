import { useEffect, useRef, useState } from "react";
import "./App.css";
import { commands } from "@/bindings";
import { NoticePanel } from "@/components/notices/NoticePanel";
import { useSettingsStore } from "./stores/settingsStore";
import { Setup } from "./aesplin/Setup";
import { MainWindow } from "./aesplin/MainWindow";

type View = "loading" | "setup" | "main";

/** Aesplin: first-run setup, then the single main window. */
function App() {
  const [view, setView] = useState<View>("loading");
  const refreshAudioDevices = useSettingsStore((s) => s.refreshAudioDevices);
  const initialized = useRef(false);

  useEffect(() => {
    commands
      .getAppSettings()
      .then((result) => {
        const done = result.status === "ok" && result.data.onboarding_completed;
        setView(done ? "main" : "setup");
      })
      .catch(() => setView("setup"));
  }, []);

  // Keyboard shortcuts, typing and the microphone list start once set up.
  useEffect(() => {
    if (view !== "main" || initialized.current) return;
    initialized.current = true;
    commands.startInput();
    refreshAudioDevices();
  }, [view, refreshAudioDevices]);

  if (view === "loading") return null;

  return (
    <>
      {view === "setup" ? (
        <Setup onDone={() => setView("main")} />
      ) : (
        <MainWindow />
      )}
      <NoticePanel />
    </>
  );
}

export default App;
