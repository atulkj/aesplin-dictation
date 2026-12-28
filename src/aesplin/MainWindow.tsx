import React, { useEffect, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { getVersion } from "@tauri-apps/api/app";
import { listen } from "@tauri-apps/api/event";
import { commands, events, type HistoryEntry } from "@/bindings";
import { Button } from "@/components/ui/Button";
import { SettingsGroup } from "@/components/ui/SettingsGroup";
import { Keycaps } from "@/components/shared/Keycaps";
import { ShortcutInput } from "@/components/settings/ShortcutInput";
import { AudioFeedback } from "@/components/settings/AudioFeedback";
import { MuteWhileRecording } from "@/components/settings/MuteWhileRecording";
import { ShowOverlay } from "@/components/settings/ShowOverlay";
import { AutostartToggle } from "@/components/settings/AutostartToggle";
import { StartHidden } from "@/components/settings/StartHidden";
import SecureInputWarning from "@/components/SecureInputWarning";
import { useSettings } from "@/hooks/useSettings";
import { useOsType } from "@/hooks/useOsType";
import { useModelStore } from "@/stores/modelStore";
import { Brand, MicMark } from "./Brand";
import { MicButtonSetting } from "./MicButtonSetting";
import { MicrophoneInUse, MicrophoneOrderSetting } from "./MicrophoneOrder";
import { FloatingMicSetting } from "./FloatingMicSetting";
import { PrivacySettings } from "./PrivacySettings";
import { PasteMethodSetting } from "./PasteMethodSetting";
import { EverydaySettings } from "./EverydaySettings";
import { ShortcutBehaviourSetting } from "./ShortcutBehaviourSetting";
import { CommandToggle } from "./CommandToggle";
import { SecondTypistSetting } from "./SecondTypistSetting";
import { AutoTextTab } from "./AutoTextTab";
import { TypingPermissionCard } from "./TypingPermission";
import { useDictationStatus, type Status } from "./useDictationStatus";
import {
  behaviourText,
  HANDY_URL,
  isMedasrModel,
  MIC_BUTTON_BEHAVIOURS,
  MEDASR_URL,
  MODEL_ID,
  S,
  SPOKEN_COMMANDS,
  TERMS_URL,
} from "./strings";

type Tab = "dictate" | "settings" | "autotext" | "history" | "help";
const TABS: Tab[] = ["dictate", "settings", "autotext", "history", "help"];

/** The one window: status and practice box, settings, replacement pairs,
 * recent dictations, help. */
export const MainWindow: React.FC = () => {
  const [tab, setTab] = useState<Tab>("dictate");
  // A word chosen in Recent with "Add as replacement".
  const [replacementFrom, setReplacementFrom] = useState("");
  const { status, modelDownloaded, typing } = useDictationStatus();
  const currentModel = useModelStore((s) => s.currentModel);
  const selectModel = useModelStore((s) => s.selectModel);

  // "Microphone" on the card beside the floating microphone (card.rs).
  useEffect(() => {
    const unlisten = listen("open-microphone-settings", () => {
      setTab("settings");
      setTimeout(() =>
        document
          .getElementById("microphone-settings")
          ?.scrollIntoView({ block: "start" }),
      );
    });
    return () => {
      unlisten.then((u) => u());
    };
  }, []);

  // Self-heal: MedASR on disk but not selected (e.g. settings were reset).
  useEffect(() => {
    if (!modelDownloaded || isMedasrModel(currentModel)) return;
    const onDisk = useModelStore
      .getState()
      .models.find((m) => isMedasrModel(m.id) && m.is_downloaded);
    if (onDisk) selectModel(onDisk.id);
  }, [modelDownloaded, currentModel, selectModel]);

  return (
    <div className="h-screen flex flex-col bg-background text-text select-none cursor-default">
      <header className="flex items-center justify-between px-5 pt-4 pb-3 border-b border-line">
        <Brand />
        <StatusPill status={status} />
      </header>
      <nav className="flex gap-1 px-4 pt-2 border-b border-line" role="tablist">
        {TABS.map((t) => (
          <button
            key={t}
            type="button"
            role="tab"
            aria-selected={tab === t}
            onClick={() => {
              setReplacementFrom("");
              setTab(t);
            }}
            className={`px-3 py-2 text-sm font-medium border-b-2 -mb-px cursor-pointer transition-colors ${
              tab === t
                ? "border-background-ui text-text"
                : "border-transparent text-ink-3 hover:text-text"
            }`}
          >
            {S.tabs[t]}
          </button>
        ))}
      </nav>
      <main className="flex-1 overflow-y-auto">
        <div className="max-w-[640px] mx-auto p-5 flex flex-col gap-5">
          {status === "not_allowed" && (
            <TypingPermissionCard permission={typing} />
          )}
          <SecureInputWarning />
          {tab === "dictate" && (
            <DictateTab
              status={status}
              onShowHelp={() => setTab("help")}
              onShowSettings={() => setTab("settings")}
            />
          )}
          {tab === "settings" && <SettingsTab />}
          {tab === "autotext" && <AutoTextTab prefill={replacementFrom} />}
          {tab === "history" && (
            <HistoryTab
              onAddReplacement={(from) => {
                setReplacementFrom(from);
                setTab("autotext");
              }}
            />
          )}
          {tab === "help" && <HelpTab />}
        </div>
      </main>
    </div>
  );
};

const STATUS_STYLE: Record<Status, { text: string; dot: string }> = {
  ready: { text: S.status.ready, dot: "bg-moss" },
  not_allowed: { text: S.status.notAllowed, dot: "bg-warning" },
  recording: { text: S.status.recording, dot: "bg-error animate-pulse" },
  transcribing: {
    text: S.status.transcribing,
    dot: "bg-warning animate-pulse",
  },
  loading: { text: S.status.loading, dot: "bg-warning animate-pulse" },
  not_downloaded: { text: S.status.notDownloaded, dot: "bg-error" },
  load_failed: { text: S.status.loadFailed, dot: "bg-error" },
};

const StatusPill: React.FC<{ status: Status }> = ({ status }) => {
  const style = STATUS_STYLE[status];
  return (
    <span
      className="flex items-center gap-2 rounded-full border border-line px-3 py-1 text-small"
      role="status"
      aria-live="polite"
    >
      <span className={`w-2.5 h-2.5 rounded-full ${style.dot}`} />
      {style.text}
    </span>
  );
};

const Card: React.FC<{ children: React.ReactNode; className?: string }> = ({
  children,
  className = "",
}) => (
  <section
    className={`rounded-lg border border-line bg-background p-4 ${className}`}
  >
    {children}
  </section>
);

const DictateTab: React.FC<{
  status: Status;
  onShowHelp: () => void;
  onShowSettings: () => void;
}> = ({ status, onShowHelp, onShowSettings }) => {
  const { getSetting } = useSettings();
  const osType = useOsType();
  const downloadModel = useModelStore((s) => s.downloadModel);
  const selectModel = useModelStore((s) => s.selectModel);
  const downloading = useModelStore((s) => MODEL_ID in s.downloadingModels);
  const progress = useModelStore((s) => s.downloadProgress[MODEL_ID]);
  const [text, setText] = useState("");

  const binding = getSetting("bindings")?.transcribe?.current_binding ?? "";
  const everydayBinding = getSetting("everyday_model")
    ? (getSetting("bindings")?.transcribe_everyday?.current_binding ?? "")
    : "";
  const activationText = behaviourText(
    getSetting("shortcut_activation") ?? "hold_or_double_tap",
  );
  const everydayActivationText = behaviourText(
    getSetting("everyday_shortcut_activation") ?? "hold_or_double_tap",
  );
  const micButton = getSetting("mic_button") ?? null;
  const micButtonActivation =
    getSetting("mic_button_activation") ?? "hold_or_toggle";
  const micButtonText =
    micButton &&
    S.dictate.micButton(
      micButton.device_name,
      micButton.slider
        ? S.micButton.slider
        : (MIC_BUTTON_BEHAVIOURS.find((b) => b.value === micButtonActivation)
            ?.description ?? S.dictate.holdOrToggle),
    );

  const active = status === "recording" || status === "transcribing";
  const circle =
    status === "recording"
      ? "bg-error text-white"
      : status === "transcribing"
        ? "bg-warning text-white"
        : status === "ready"
          ? "bg-background-ui text-white"
          : "bg-wash text-ink-3";

  return (
    <>
      <Card className="flex items-center gap-5">
        <span
          className={`shrink-0 w-16 h-16 rounded-full flex items-center justify-center transition-colors ${circle} ${active ? "animate-pulse" : ""}`}
        >
          <MicMark className="w-8 h-8" />
        </span>
        <div className="flex flex-col gap-2 min-w-0">
          <span className="text-xs font-medium uppercase tracking-wide text-ink-3">
            {S.dictate.shortcutLabel}
          </span>
          <div className="flex items-center gap-3 flex-wrap">
            {binding && <Keycaps binding={binding} osType={osType} />}
            <button
              type="button"
              className="text-small text-ink-2 underline underline-offset-2 cursor-pointer hover:text-text"
              onClick={onShowSettings}
            >
              {S.dictate.change}
            </button>
          </div>
          <span className="text-small text-ink-2">{activationText}</span>
          {everydayBinding && (
            <>
              <span className="text-xs font-medium uppercase tracking-wide text-ink-3">
                {S.dictate.everydayLabel}
              </span>
              <div className="flex items-center gap-3 flex-wrap">
                <Keycaps binding={everydayBinding} osType={osType} />
                <span className="text-small text-ink-2">
                  {S.dictate.everydayHint}
                </span>
              </div>
              <span className="text-small text-ink-2">
                {everydayActivationText}
              </span>
            </>
          )}
          {getSetting("floating_mic") !== false && (
            <span className="text-small text-ink-2">
              {S.dictate.floatingMicHint}
            </span>
          )}
          {micButton && (
            <span className="text-small text-ink-2">{micButtonText}</span>
          )}
          <MicrophoneInUse />
        </div>
      </Card>

      {status === "load_failed" && (
        <Card className="flex items-center justify-between gap-3 bg-error-wash">
          <span className="text-small">{S.status.loadFailedHelp}</span>
          <Button
            size="sm"
            className="shrink-0"
            onClick={() => selectModel(MODEL_ID)}
          >
            {S.status.tryAgain}
          </Button>
        </Card>
      )}

      {status === "not_downloaded" && (
        <Card className="flex items-center justify-between gap-3 bg-warning-wash">
          <span className="text-small">
            {downloading && progress
              ? `${S.setup.downloading} ${Math.round(progress.percentage)}%`
              : S.status.notDownloaded}
          </span>
          {!downloading && (
            <Button size="sm" onClick={() => downloadModel(MODEL_ID)}>
              {S.status.downloadNow}
            </Button>
          )}
        </Card>
      )}

      <Card className="flex flex-col gap-2">
        <h2 className="text-sm font-semibold">{S.dictate.whereTitle}</h2>
        <p className="text-small text-ink-2 leading-relaxed">
          {S.dictate.whereBody}
        </p>
        <button
          type="button"
          className="self-start text-small text-background-ui underline underline-offset-2 cursor-pointer"
          onClick={onShowHelp}
        >
          {S.dictate.commandsLink}
        </button>
      </Card>

      <Card className="flex flex-col gap-2">
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-semibold">{S.dictate.testTitle}</h2>
          {text && (
            <Button variant="ghost" size="sm" onClick={() => setText("")}>
              {S.dictate.clear}
            </Button>
          )}
        </div>
        <textarea
          rows={6}
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder={S.dictate.testPlaceholder}
          className="w-full resize-y rounded-lg border border-line-strong bg-background p-3 text-body select-text cursor-text focus:outline-none focus:ring-2 focus:ring-logo-primary"
        />
      </Card>
    </>
  );
};

const SettingsTab: React.FC = () => {
  const { getSetting } = useSettings();
  const everydayOn = !!getSetting("everyday_model");
  return (
    <>
      <SettingsGroup
        title={S.settings.medical}
        description={S.settings.medicalNote}
      >
        <ShortcutInput shortcutId="transcribe" grouped />
        <ShortcutBehaviourSetting mode="medical" />
        <CommandToggle
          checked={getSetting("medical_auto_punctuation") ?? false}
          save={commands.changeMedicalAutoPunctuationSetting}
          label={S.settings.autoPunctuationTitle}
          description={S.settings.autoPunctuationDescription}
        />
        <SecondTypistSetting />
      </SettingsGroup>
      <SettingsGroup
        title={S.settings.everyday}
        description={S.settings.everydayNote}
      >
        <EverydaySettings />
        {everydayOn && (
          <>
            <ShortcutInput shortcutId="transcribe_everyday" grouped />
            <ShortcutBehaviourSetting mode="everyday" />
            <CommandToggle
              checked={getSetting("everyday_spoken_punctuation") ?? true}
              save={commands.changeEverydaySpokenPunctuationSetting}
              label={S.everyday.punctuationTitle}
              description={S.everyday.punctuationDescription}
            />
          </>
        )}
      </SettingsGroup>
      <SettingsGroup title={S.settings.controls}>
        <FloatingMicSetting />
        <CommandToggle
          checked={getSetting("cursor_dot") ?? false}
          save={commands.changeCursorDotSetting}
          label={S.floatingMic.dotTitle}
          description={S.floatingMic.dotDescription}
        />
        <MicButtonSetting />
      </SettingsGroup>
      <SettingsGroup
        title={S.settings.pasteMethod}
        description={S.settings.pasteMethodNote}
      >
        <PasteMethodSetting />
        <ShortcutInput
          shortcutId="paste_last_dictation"
          descriptionMode="inline"
          grouped
        />
      </SettingsGroup>
      <div id="microphone-settings">
        <SettingsGroup title={S.settings.microphone}>
          <MicrophoneOrderSetting />
          <AudioFeedback grouped />
          <CommandToggle
            checked={getSetting("pause_media_while_dictating") ?? false}
            save={commands.changePauseMediaSetting}
            label={S.settings.pauseMediaTitle}
            description={S.settings.pauseMediaDescription}
          />
          <MuteWhileRecording grouped />
          <ShowOverlay grouped />
        </SettingsGroup>
      </div>
      <SettingsGroup title={S.settings.startup}>
        <AutostartToggle grouped />
        <StartHidden grouped />
      </SettingsGroup>
      <SettingsGroup
        title={S.settings.privacy}
        description={S.settings.privacyNote}
      >
        <PrivacySettings />
      </SettingsGroup>
    </>
  );
};

const formatTime = (timestamp: number) => {
  // History timestamps are seconds since the epoch.
  const date = new Date(timestamp * 1000);
  return date.toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
};

const entryText = (entry: HistoryEntry) =>
  entry.post_processed_text ?? entry.transcription_text;

/** The text selected inside `element`, if any. */
const selectedTextIn = (element: Element | null) => {
  const selection = window.getSelection();
  if (!element || !selection || selection.isCollapsed) return "";
  const node = selection.anchorNode;
  return node && element.contains(node) ? selection.toString().trim() : "";
};

const HistoryTab: React.FC<{ onAddReplacement: (from: string) => void }> = ({
  onAddReplacement,
}) => {
  const { getSetting } = useSettings();
  const [entries, setEntries] = useState<HistoryEntry[]>([]);
  const [copiedId, setCopiedId] = useState<number | null>(null);
  const limit = getSetting("history_limit") ?? 5;
  // Each dictation mode keeps its own choice; Everyday only counts while on.
  const everydayOn = !!getSetting("everyday_model");
  const medicalKept =
    (getSetting("medical_keep_dictations") ?? "nothing") !== "nothing";
  const everydayKept =
    (getSetting("keep_dictations") ?? "text_only") !== "nothing";
  const keepingNothing = !medicalKept && !(everydayOn && everydayKept);
  const notKept = !everydayOn
    ? null
    : !medicalKept
      ? "medical"
      : !everydayKept
        ? "everyday"
        : null;

  const load = async () => {
    const result = await commands.getHistoryEntries(null, 50);
    if (result.status === "ok") setEntries(result.data.entries);
  };

  useEffect(() => {
    load();
    const unlisten = events.historyUpdatePayload.listen(() => load());
    return () => {
      unlisten.then((u) => u());
    };
  }, []);

  const copy = async (entry: HistoryEntry) => {
    await navigator.clipboard.writeText(entryText(entry));
    setCopiedId(entry.id);
    setTimeout(() => setCopiedId((id) => (id === entry.id ? null : id)), 1500);
  };

  const remove = async (entry: HistoryEntry) => {
    await commands.deleteHistoryEntry(entry.id);
    load();
  };

  return (
    <>
      <div className="flex flex-col gap-1">
        <h2 className="text-body font-semibold">{S.history.title}</h2>
        <p className="text-small text-ink-3">
          {keepingNothing
            ? S.history.keepingNothing
            : [
                S.history.note(limit),
                notKept && S.history.notKept(notKept),
                S.history.clearHelp,
              ]
                .filter(Boolean)
                .join(" ")}
        </p>
      </div>
      {entries.length === 0 ? (
        <Card>
          <p className="text-small text-ink-3">{S.history.empty}</p>
        </Card>
      ) : (
        entries.map((entry) => (
          <Card key={entry.id} className="flex flex-col gap-2">
            <div className="flex items-center justify-between gap-3">
              <span className="text-xs text-ink-3 tabular-nums">
                {formatTime(entry.timestamp)}
              </span>
              <div className="flex gap-1">
                <Button
                  variant="ghost"
                  size="sm"
                  // Keep the selected word selected while the button is pressed.
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={(e) =>
                    onAddReplacement(
                      selectedTextIn(
                        e.currentTarget
                          .closest("section")
                          ?.querySelector("[data-entry-text]") ?? null,
                      ),
                    )
                  }
                >
                  {S.history.addReplacement}
                </Button>
                <Button variant="ghost" size="sm" onClick={() => copy(entry)}>
                  {copiedId === entry.id ? S.history.copied : S.history.copy}
                </Button>
                <Button
                  variant="danger-ghost"
                  size="sm"
                  onClick={() => remove(entry)}
                >
                  {S.history.delete}
                </Button>
              </div>
            </div>
            <p
              data-entry-text
              className="text-small whitespace-pre-wrap select-text cursor-text"
            >
              {entryText(entry)}
            </p>
          </Card>
        ))
      )}
    </>
  );
};

const HelpTab: React.FC = () => {
  const [version, setVersion] = useState("");
  useEffect(() => {
    getVersion()
      .then(setVersion)
      .catch(() => setVersion(""));
  }, []);

  return (
    <>
      <Card className="flex flex-col gap-3">
        <h2 className="text-body font-semibold">{S.help.commandsTitle}</h2>
        <p className="text-small text-ink-2">{S.help.commandsIntro}</p>
        <table className="w-full text-small">
          <thead>
            <tr className="text-start text-xs uppercase tracking-wide text-ink-3">
              <th className="text-start font-medium pb-1">{S.help.say}</th>
              <th className="text-start font-medium pb-1">{S.help.get}</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-line">
            {SPOKEN_COMMANDS.map(([say, get]) => (
              <tr key={say}>
                <td className="py-1.5 pe-4">“{say}”</td>
                <td
                  className={`py-1.5 ${/[a-z]/.test(get) ? "text-ink-2" : "font-mono"}`}
                >
                  {get}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </Card>

      <Card className="flex flex-col gap-2">
        <h2 className="text-body font-semibold">{S.help.headingsTitle}</h2>
        <p className="text-small text-ink-2 leading-relaxed">
          {S.help.headingsBody}
        </p>
      </Card>

      <Card className="flex flex-col gap-2">
        <h2 className="text-body font-semibold">{S.help.tipsTitle}</h2>
        <ul className="list-disc ps-5 flex flex-col gap-1 text-small text-ink-2">
          {S.help.tips.map((tip) => (
            <li key={tip}>{tip}</li>
          ))}
        </ul>
      </Card>

      <Card className="flex flex-col gap-2">
        <h2 className="text-body font-semibold">{S.help.aboutTitle}</h2>
        {version && (
          <p className="text-small font-medium">{S.help.version(version)}</p>
        )}
        <p className="text-small text-ink-2">{S.help.aboutBody}</p>
        <p className="text-small text-ink-2">{S.help.medasrCredit}</p>
        <p className="text-small text-ink-2">{S.help.handyCredit}</p>
        <p className="text-small font-medium">{S.help.disclaimer}</p>
        <div className="flex flex-wrap gap-2 pt-1">
          <Button
            variant="secondary"
            size="sm"
            onClick={() => openUrl(TERMS_URL)}
          >
            {S.help.links.terms}
          </Button>
          <Button
            variant="secondary"
            size="sm"
            onClick={() => openUrl(MEDASR_URL)}
          >
            {S.help.links.medasr}
          </Button>
          <Button
            variant="secondary"
            size="sm"
            onClick={() => openUrl(HANDY_URL)}
          >
            {S.help.links.handy}
          </Button>
          <Button
            variant="secondary"
            size="sm"
            onClick={() => commands.openAppDataDir()}
          >
            {S.help.openData}
          </Button>
          <Button
            variant="secondary"
            size="sm"
            onClick={() => commands.openLogDir()}
          >
            {S.help.openLogs}
          </Button>
        </div>
      </Card>
    </>
  );
};
