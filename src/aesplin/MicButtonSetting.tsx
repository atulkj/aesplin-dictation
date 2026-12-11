import React, { useState } from "react";
import { commands } from "@/bindings";
import { Button } from "@/components/ui/Button";
import { SettingContainer } from "@/components/ui/SettingContainer";
import { useSettings } from "@/hooks/useSettings";
import { S } from "./strings";

/** Learn the record button on a dictation microphone, or remove it. */
export const MicButtonSetting: React.FC = () => {
  const { getSetting, refreshSettings } = useSettings();
  const [waiting, setWaiting] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const binding = getSetting("mic_button") ?? null;

  const learn = async () => {
    setMessage(null);
    setWaiting(true);
    try {
      const result = await commands.learnMicButton();
      if (result.status === "error") setMessage(result.error);
      else if (!result.data) setMessage(S.micButton.notFound);
    } finally {
      setWaiting(false);
      await refreshSettings();
    }
  };

  const remove = async () => {
    await commands.forgetMicButton();
    setMessage(null);
    await refreshSettings();
  };

  return (
    <SettingContainer
      title={S.micButton.title}
      description={S.micButton.description}
      descriptionMode="tooltip"
      grouped
      layout="stacked"
    >
      <div className="flex flex-col gap-2">
        {waiting ? (
          <div className="flex items-center justify-between gap-3 rounded-lg bg-wash p-3">
            <span className="flex items-center gap-2 text-sm">
              <span className="inline-block w-2.5 h-2.5 rounded-full bg-background-ui animate-pulse" />
              {S.micButton.waiting}
            </span>
            <Button
              variant="ghost"
              size="sm"
              onClick={() => commands.cancelMicButtonLearning()}
            >
              {S.micButton.cancel}
            </Button>
          </div>
        ) : (
          <div className="flex items-center justify-between gap-3">
            <span className="text-sm text-ink-2">
              {binding
                ? S.micButton.learned(binding.device_name)
                : S.micButton.none}
            </span>
            <div className="flex gap-2">
              {binding && (
                <Button variant="ghost" size="sm" onClick={remove}>
                  {S.micButton.remove}
                </Button>
              )}
              <Button variant="secondary" size="sm" onClick={learn}>
                {binding ? S.micButton.change : S.micButton.setUp}
              </Button>
            </div>
          </div>
        )}
        {message && <p className="text-xs text-warning">{message}</p>}
        <p className="text-xs text-ink-3">{S.micButton.keystrokeTip}</p>
      </div>
    </SettingContainer>
  );
};
