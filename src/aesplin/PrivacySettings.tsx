import React, { useState } from "react";
import { commands, type KeepDictations } from "@/bindings";
import { Button } from "@/components/ui/Button";
import { Dropdown } from "@/components/ui/Dropdown";
import { SettingContainer } from "@/components/ui/SettingContainer";
import { HistoryLimit } from "@/components/settings/HistoryLimit";
import { RecordingRetentionPeriodSelector } from "@/components/settings/RecordingRetentionPeriod";
import { useSettings } from "@/hooks/useSettings";
import { S } from "./strings";

const KEEP_CHOICES: KeepDictations[] = [
  "text_and_audio",
  "text_only",
  "nothing",
];

/** What dictations leave on this computer, and a way to remove it all. */
export const PrivacySettings: React.FC = () => {
  const { getSetting, refreshSettings } = useSettings();
  const [busy, setBusy] = useState(false);
  const keep = getSetting("keep_dictations") ?? "text_only";

  const change = async (value: string) => {
    setBusy(true);
    try {
      await commands.changeKeepDictationsSetting(value as KeepDictations);
      await refreshSettings();
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <SettingContainer
        title={S.privacy.keepTitle}
        description={S.privacy.keepDescription}
        grouped
      >
        <Dropdown
          options={KEEP_CHOICES.map((value) => ({
            value,
            label: S.privacy.keepOptions[value],
          }))}
          selectedValue={keep}
          onSelect={change}
          disabled={busy}
        />
      </SettingContainer>
      {keep !== "nothing" && (
        <>
          <HistoryLimit grouped />
          <RecordingRetentionPeriodSelector grouped />
        </>
      )}
      <DeleteAllHistory />
    </>
  );
};

/** Two clicks, so a stray one can't empty History. */
const DeleteAllHistory: React.FC = () => {
  const [step, setStep] = useState<"ready" | "confirm" | "deleted">("ready");
  const [error, setError] = useState<string | null>(null);

  const click = async () => {
    if (step !== "confirm") {
      setError(null);
      setStep("confirm");
      return;
    }
    const result = await commands.deleteAllHistory();
    if (result.status === "error") {
      setError(result.error);
      setStep("ready");
    } else {
      setStep("deleted");
    }
  };

  return (
    <SettingContainer
      title={S.privacy.deleteTitle}
      description={S.privacy.deleteDescription}
      grouped
    >
      <div className="flex flex-col items-end gap-1">
        <Button
          variant={step === "confirm" ? "danger" : "danger-ghost"}
          size="sm"
          onClick={click}
          onBlur={() => setStep((s) => (s === "confirm" ? "ready" : s))}
        >
          {step === "confirm"
            ? S.privacy.confirm
            : step === "deleted"
              ? S.privacy.deleted
              : S.privacy.delete}
        </Button>
        {error && <p className="text-xs text-warning">{error}</p>}
      </div>
    </SettingContainer>
  );
};
