import React, { useState } from "react";
import {
  commands,
  type DictationMode,
  type ShortcutActivation,
} from "@/bindings";
import { Button } from "@/components/ui/Button";
import { Dropdown } from "@/components/ui/Dropdown";
import { SettingContainer } from "@/components/ui/SettingContainer";
import { useSettings } from "@/hooks/useSettings";
import { MIC_BUTTON_BEHAVIOURS, S } from "./strings";

/** Learn the record button (or slide switch) on a dictation microphone, or
 * remove it, and choose how a button starts and stops dictation. A slide
 * switch always works like holding the button. */
export const MicButtonSetting: React.FC = () => {
  const { getSetting, refreshSettings } = useSettings();
  const [waiting, setWaiting] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const binding = getSetting("mic_button") ?? null;
  const behaviour = getSetting("mic_button_activation") ?? "hold_or_toggle";
  const everydayOn = !!getSetting("everyday_model");
  const mode = getSetting("mic_button_mode") ?? "medical";

  const changeBehaviour = async (value: string) => {
    await commands.changeMicButtonActivationSetting(
      value as ShortcutActivation,
    );
    await refreshSettings();
  };

  const changeMode = async (value: string) => {
    await commands.changeMicButtonModeSetting(value as DictationMode);
    await refreshSettings();
  };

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
    <>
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
                {!binding
                  ? S.micButton.none
                  : binding.slider
                    ? S.micButton.learnedSlider(binding.device_name)
                    : S.micButton.learned(binding.device_name)}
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
          {binding?.slider && !waiting && (
            <p className="text-xs text-ink-2">{S.micButton.slider}</p>
          )}
          <p className="text-xs text-ink-3">{S.micButton.keystrokeTip}</p>
        </div>
      </SettingContainer>
      {binding && !binding.slider && (
        <SettingContainer
          title={S.micButton.behaviourTitle}
          description={S.micButton.behaviourDescription}
          descriptionMode="tooltip"
          grouped
        >
          <Dropdown
            options={MIC_BUTTON_BEHAVIOURS}
            menuClassName="right-0 w-80 max-w-[calc(100vw-2rem)]"
            selectedValue={behaviour}
            onSelect={changeBehaviour}
          />
        </SettingContainer>
      )}
      {binding && everydayOn && (
        <SettingContainer
          title={S.everyday.micButtonTitle}
          description={S.everyday.micButtonDescription}
          descriptionMode="tooltip"
          grouped
        >
          <Dropdown
            options={[
              { value: "medical", label: S.everyday.medical },
              { value: "everyday", label: S.everyday.everyday },
            ]}
            selectedValue={mode}
            onSelect={changeMode}
          />
        </SettingContainer>
      )}
    </>
  );
};
