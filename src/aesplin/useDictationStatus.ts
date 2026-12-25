import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { commands, type TypingPermission } from "@/bindings";
import { useModelStore } from "@/stores/modelStore";
import { isMedasrModel } from "./strings";
import { useTypingPermission } from "./TypingPermission";

export type DictationState = "idle" | "recording" | "transcribing";

export type Status =
  | "ready"
  | "not_allowed"
  | "recording"
  | "transcribing"
  | "loading"
  | "not_downloaded"
  | "load_failed";

interface ModelStateEvent {
  event_type: string;
  model_id?: string;
  error?: string;
}

/** How often to re-check whether the model is loaded while it isn't. */
const LOAD_POLL_MS = 2000;

/** What the app is doing right now, for the status line and icon. */
export function useDictationStatus(): {
  status: Status;
  modelDownloaded: boolean;
  typing: TypingPermission | undefined;
} {
  const typing = useTypingPermission();
  const [dictation, setDictation] = useState<DictationState>("idle");
  const [loaded, setLoaded] = useState(false);
  const [loading, setLoading] = useState(false);
  const [loadFailed, setLoadFailed] = useState(false);
  const models = useModelStore((s) => s.models);
  const modelsLoading = useModelStore((s) => s.loading);
  // A failed load un-selects the model, so "not selected" means it failed.
  const selected = isMedasrModel(useModelStore((s) => s.currentModel));
  const modelDownloaded = models.some(
    (m) => isMedasrModel(m.id) && m.is_downloaded,
  );

  useEffect(() => {
    let cancelled = false;
    const unlisteners: Promise<() => void>[] = [];

    commands.isRecording().then((recording) => {
      if (!cancelled && recording) setDictation("recording");
    });

    unlisteners.push(
      listen<string>("dictation-state", (event) => {
        const next = event.payload as DictationState;
        if (next === "idle" || next === "recording" || next === "transcribing")
          setDictation(next);
      }),
    );
    unlisteners.push(
      listen<ModelStateEvent>("model-state-changed", (event) => {
        // Everyday Dictation's model reports its own failures as notices;
        // this status is MedASR's.
        const id = event.payload.model_id;
        if (id && !isMedasrModel(id)) return;
        switch (event.payload.event_type) {
          case "loading_started":
            setLoading(true);
            setLoadFailed(false);
            break;
          case "loading_completed":
            setLoading(false);
            setLoaded(true);
            setLoadFailed(false);
            break;
          case "loading_failed":
            setLoading(false);
            setLoaded(false);
            setLoadFailed(true);
            break;
          case "unloaded":
            setLoading(false);
            setLoaded(false);
            break;
        }
      }),
    );

    return () => {
      cancelled = true;
      unlisteners.forEach((p) => p.then((unlisten) => unlisten()));
    };
  }, []);

  // Until the model is in memory, keep asking: events sent before this
  // window opened are missed.
  useEffect(() => {
    if (loaded) return;
    let cancelled = false;
    const check = () =>
      commands.getModelLoadStatus().then((r) => {
        if (!cancelled && r.status === "ok" && r.data.is_loaded) {
          setLoaded(true);
          setLoading(false);
          setLoadFailed(false);
        }
      });
    check();
    const timer = setInterval(check, LOAD_POLL_MS);
    return () => {
      cancelled = true;
      clearInterval(timer);
    };
  }, [loaded]);

  let status: Status;
  if (dictation === "recording") status = "recording";
  else if (dictation === "transcribing") status = "transcribing";
  else if (typing && typing !== "allowed") status = "not_allowed";
  else if (modelsLoading) status = "loading";
  else if (!modelDownloaded) status = "not_downloaded";
  else if (loaded) status = "ready";
  else if (loading) status = "loading";
  else if (loadFailed || !selected) status = "load_failed";
  // Not in memory yet, but it loads on the first dictation.
  else status = "ready";

  return { status, modelDownloaded, typing };
}
