import React, { useEffect, useRef, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { platform } from "@tauri-apps/plugin-os";
import { requestMicrophonePermission } from "tauri-plugin-macos-permissions-api";
import { commands } from "@/bindings";
import { Button } from "@/components/ui/Button";
import { MicrophoneDropdown } from "@/components/settings/MicrophoneSelector";
import { Keycaps } from "@/components/shared/Keycaps";
import { useSettings } from "@/hooks/useSettings";
import { useOsType } from "@/hooks/useOsType";
import { useModelStore } from "@/stores/modelStore";
import { Brand } from "./Brand";
import { TypingPermissionCard, useTypingPermission } from "./TypingPermission";
import { isMedasrModel, MODEL_ID, S, TERMS_URL } from "./strings";

type Step = "welcome" | "download" | "try";
const STEPS: Step[] = ["welcome", "download", "try"];

/** First run: agree to Google's terms, download MedASR, pick a microphone, try it. */
export const Setup: React.FC<{ onDone: () => void }> = ({ onDone }) => {
  // Only in this test branch: opens at the second page. Agreeing to Google's
  // terms on the first is a person's to do, never a test's.
  const [step, setStep] = useState<Step>("download");
  const index = STEPS.indexOf(step);

  return (
    <div className="h-screen overflow-y-auto bg-background text-text select-none cursor-default">
      <div className="max-w-[560px] mx-auto px-8 py-8 flex flex-col gap-6">
        <div className="flex items-center justify-between">
          <Brand />
          <span className="text-small text-ink-3">
            {S.setup.step(index + 1, STEPS.length)}
          </span>
        </div>
        {step === "welcome" && <Welcome onNext={() => setStep("download")} />}
        {step === "download" && (
          <Download
            onBack={() => setStep("welcome")}
            onNext={() => setStep("try")}
          />
        )}
        {step === "try" && <TryIt onDone={onDone} />}
      </div>
    </div>
  );
};

const Card: React.FC<{ children: React.ReactNode; className?: string }> = ({
  children,
  className = "",
}) => (
  <div
    className={`rounded-panel border border-line bg-background p-5 ${className}`}
  >
    {children}
  </div>
);

const Welcome: React.FC<{ onNext: () => void }> = ({ onNext }) => {
  const [agreed, setAgreed] = useState(false);
  return (
    <>
      <div className="flex flex-col gap-3">
        <h1 className="text-title font-semibold">{S.setup.welcomeTitle}</h1>
        <p className="text-body text-ink-2 leading-relaxed">
          {S.setup.welcomeBody}
        </p>
      </div>
      <Card className="flex flex-col gap-3">
        <h2 className="text-body font-semibold">{S.setup.termsTitle}</h2>
        <ul className="list-disc ps-5 flex flex-col gap-1.5 text-small text-ink-2 leading-relaxed">
          {S.setup.termsPoints.map((point) => (
            <li key={point}>{point}</li>
          ))}
        </ul>
        <button
          type="button"
          className="self-start text-small text-background-ui underline underline-offset-2 cursor-pointer"
          onClick={() => openUrl(TERMS_URL)}
        >
          {S.setup.readTerms}
        </button>
        <label className="flex items-start gap-3 pt-2 cursor-pointer">
          <input
            type="checkbox"
            className="mt-1 w-4 h-4 accent-[var(--color-background-ui)] cursor-pointer"
            checked={agreed}
            onChange={(e) => setAgreed(e.target.checked)}
          />
          <span className="text-small leading-relaxed">{S.setup.agree}</span>
        </label>
      </Card>
      <div className="flex justify-end">
        <Button size="lg" disabled={!agreed} onClick={onNext}>
          {S.setup.agreeAndDownload}
        </Button>
      </div>
    </>
  );
};

const formatMb = (bytes: number) => `${Math.round(bytes / 1_000_000)} MB`;

const Download: React.FC<{ onBack: () => void; onNext: () => void }> = ({
  onBack,
  onNext,
}) => {
  const models = useModelStore((s) => s.models);
  const currentModel = useModelStore((s) => s.currentModel);
  const downloading = useModelStore((s) => MODEL_ID in s.downloadingModels);
  const verifying = useModelStore((s) => MODEL_ID in s.verifyingModels);
  const progress = useModelStore((s) => s.downloadProgress[MODEL_ID]);
  const downloadModel = useModelStore((s) => s.downloadModel);
  const selectModel = useModelStore((s) => s.selectModel);
  const [failed, setFailed] = useState(false);
  const [slow, setSlow] = useState(false);
  const started = useRef(false);
  const typing = useTypingPermission();
  const mayType = typing === "allowed";

  const modelsLoading = useModelStore((s) => s.loading);
  const info = models.find((m) => m.id === MODEL_ID);
  const downloaded = !!info?.is_downloaded;
  // MedASR missing from the model list would otherwise wait forever.
  const missing = !modelsLoading && !info;

  const start = async () => {
    setFailed(false);
    const ok = await downloadModel(MODEL_ID);
    if (!ok) setFailed(true);
  };

  // Start the download as soon as this step opens.
  useEffect(() => {
    if (!info || downloaded || started.current) return;
    started.current = true;
    if (!info.is_downloading) start();
  }, [info, downloaded]);

  // No bytes for a while usually means a network that blocks the host.
  const noBytesYet = downloading && !(progress && progress.downloaded > 0);
  useEffect(() => {
    if (!noBytesYet) {
      setSlow(false);
      return;
    }
    const timer = setTimeout(() => setSlow(true), 45_000);
    return () => clearTimeout(timer);
  }, [noBytesYet]);

  // Make MedASR the active model once it's on disk.
  useEffect(() => {
    if (downloaded && !isMedasrModel(currentModel)) selectModel(MODEL_ID);
  }, [downloaded, currentModel, selectModel]);

  const percent = downloaded ? 100 : Math.round(progress?.percentage ?? 0);
  let label: string = S.setup.downloading;
  if (downloaded) label = S.setup.downloaded;
  else if (verifying) label = S.setup.verifying;
  else if ((failed || missing) && !downloading) label = S.setup.downloadStopped;

  return (
    <>
      <h1 className="text-title font-semibold">{S.setup.downloadTitle}</h1>
      <Card className="flex flex-col gap-3">
        <div className="flex items-center justify-between text-small">
          <span className="font-medium">{label}</span>
          {!downloaded && progress && progress.total > 0 && (
            <span className="text-ink-3 tabular-nums">
              {formatMb(progress.downloaded)} / {formatMb(progress.total)}
            </span>
          )}
        </div>
        <div
          className="h-2 rounded-full bg-wash overflow-hidden"
          role="progressbar"
          aria-valuenow={percent}
          aria-valuemin={0}
          aria-valuemax={100}
        >
          <div
            className={`h-full rounded-full transition-[width] duration-300 ${downloaded ? "bg-moss" : "bg-background-ui"}`}
            style={{ width: `${percent}%` }}
          />
        </div>
        {slow && !failed && !downloaded && (
          <p className="text-small text-ink-2">{S.setup.stillConnecting}</p>
        )}
        {(failed || missing) && !downloading && !downloaded && (
          <div className="flex items-center justify-between gap-3 text-small">
            <span className="text-error">{S.setup.downloadFailed}</span>
            <Button
              variant="secondary"
              size="sm"
              className="shrink-0"
              onClick={start}
            >
              {S.setup.retry}
            </Button>
          </div>
        )}
      </Card>
      <MicrophoneCard />
      {platform() === "macos" && <TypingPermissionCard permission={typing} />}
      <div className="flex justify-between">
        <Button variant="ghost" onClick={onBack}>
          {S.setup.back}
        </Button>
        <Button
          size="lg"
          disabled={!downloaded || !mayType}
          title={
            !downloaded
              ? S.setup.waitForDownload
              : !mayType
                ? S.setup.waitForTyping
                : undefined
          }
          onClick={onNext}
        >
          {S.setup.continue}
        </Button>
      </div>
    </>
  );
};

const MicrophoneCard: React.FC = () => {
  const [blocked, setBlocked] = useState(false);
  const os = platform();
  const { refreshAudioDevices } = useSettings();

  const check = async () => {
    try {
      if (os === "macos") {
        setBlocked(await commands.macMicrophoneBlocked());
        return;
      }
      if (os !== "windows") return;
      const status = await commands.getWindowsMicrophonePermissionStatus();
      setBlocked(status.supported && status.overall_access === "denied");
    } catch {
      setBlocked(false);
    }
  };

  useEffect(() => {
    // A Mac asks once, and its answer brings this window back to the front.
    if (os === "macos") requestMicrophonePermission();
    check();
    refreshAudioDevices();
    window.addEventListener("focus", check);
    return () => window.removeEventListener("focus", check);
  }, []);

  return (
    <Card className="flex flex-col gap-3">
      <h2 className="text-body font-semibold">{S.setup.microphoneTitle}</h2>
      <p className="text-small text-ink-2">{S.setup.microphoneHint}</p>
      <MicrophoneDropdown />
      {blocked && (
        <div className="flex flex-col gap-2 rounded-lg bg-warning-wash p-3 text-small">
          <span>{S.setup.micBlocked}</span>
          <div className="flex gap-2">
            <Button
              variant="warning"
              size="sm"
              onClick={() => commands.openMicrophonePrivacySettings()}
            >
              {S.setup.openMicSettings}
            </Button>
            <Button variant="ghost" size="sm" onClick={check}>
              {S.setup.checkAgain}
            </Button>
          </div>
        </div>
      )}
    </Card>
  );
};

const TryIt: React.FC<{ onDone: () => void }> = ({ onDone }) => {
  const { getSetting, updateSetting } = useSettings();
  const osType = useOsType();
  const [autostart, setAutostart] = useState(true);
  const [finishing, setFinishing] = useState(false);
  const boxRef = useRef<HTMLTextAreaElement>(null);
  const binding = getSetting("bindings")?.transcribe?.current_binding ?? "";

  // The shortcut has to work here already, so the user can try it.
  useEffect(() => {
    commands.startInput();
    boxRef.current?.focus();
  }, []);

  const finish = async () => {
    setFinishing(true);
    try {
      await updateSetting("autostart_enabled", autostart);
      await commands.completeOnboarding();
    } finally {
      onDone();
    }
  };

  return (
    <>
      <div className="flex flex-col gap-2">
        <h1 className="text-title font-semibold">{S.setup.tryTitle}</h1>
        <p className="text-body text-ink-2">{S.setup.tryIntro}</p>
      </div>
      <Card className="flex flex-col gap-4">
        <div className="flex items-center gap-3 flex-wrap">
          {binding && <Keycaps binding={binding} osType={osType} />}
          <span className="text-small text-ink-2">{S.setup.tapNote}</span>
        </div>
        <p className="text-small">
          <span className="text-ink-3">{S.setup.trySay} </span>
          <span className="font-medium">{S.setup.tryExample}</span>
        </p>
        <textarea
          ref={boxRef}
          rows={5}
          placeholder={S.setup.tryPlaceholder}
          className="w-full resize-none rounded-lg border border-line-strong bg-background p-3 text-body select-text cursor-text focus:outline-none focus:ring-2 focus:ring-logo-primary"
        />
      </Card>
      <label className="flex items-center gap-3 cursor-pointer">
        <input
          type="checkbox"
          className="w-4 h-4 accent-[var(--color-background-ui)] cursor-pointer"
          checked={autostart}
          onChange={(e) => setAutostart(e.target.checked)}
        />
        <span className="text-small">{S.setup.autostart}</span>
      </label>
      <div className="flex justify-end">
        <Button size="lg" disabled={finishing} onClick={finish}>
          {S.setup.finish}
        </Button>
      </div>
    </>
  );
};
