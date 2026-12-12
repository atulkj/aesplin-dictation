import React, { useState } from "react";
import { commands } from "@/bindings";
import { Button } from "@/components/ui/Button";
import { Dropdown } from "@/components/ui/Dropdown";
import { SettingContainer } from "@/components/ui/SettingContainer";
import { ToggleSwitch } from "@/components/ui/ToggleSwitch";
import { useSettings } from "@/hooks/useSettings";
import { useModelStore } from "@/stores/modelStore";
import { EVERYDAY_MODELS, S } from "./strings";

const OFF = "off";

/** Four or fewer cores, or under 8 GB of memory: the full model would be
 * slow here. (The browser reports memory rounded, at most 8.) */
const prefersLight = () => {
  const memory = (navigator as Navigator & { deviceMemory?: number })
    .deviceMemory;
  return navigator.hardwareConcurrency <= 4 || (memory ?? 8) < 8;
};

/** Turn Everyday Dictation on with the Light or Better model, or off, and
 * download the chosen model. While it is on, turn its spoken punctuation on
 * or off. */
export const EverydaySettings: React.FC = () => {
  const { getSetting, refreshSettings } = useSettings();
  const model = getSetting("everyday_model") ?? "";
  const info = useModelStore((s) => s.models.find((m) => m.id === model));
  const downloading = useModelStore((s) => model in s.downloadingModels);
  const verifying = useModelStore((s) => model in s.verifyingModels);
  const progress = useModelStore((s) => s.downloadProgress[model]);
  const downloadModel = useModelStore((s) => s.downloadModel);
  const [failed, setFailed] = useState(false);
  const punctuation = getSetting("everyday_spoken_punctuation") ?? true;
  const [punctuationBusy, setPunctuationBusy] = useState(false);

  const changePunctuation = async (on: boolean) => {
    setPunctuationBusy(true);
    try {
      await commands.changeEverydaySpokenPunctuationSetting(on);
      await refreshSettings();
    } finally {
      setPunctuationBusy(false);
    }
  };

  const download = async (id: string) => {
    setFailed(false);
    if (!(await downloadModel(id))) setFailed(true);
  };

  const change = async (value: string) => {
    const id = value === OFF ? "" : value;
    setFailed(false);
    await commands.changeEverydayModelSetting(id);
    await refreshSettings();
    const chosen = useModelStore.getState().models.find((m) => m.id === id);
    if (chosen && !chosen.is_downloaded) download(id);
  };

  let state: React.ReactNode = null;
  if (model) {
    if (downloading)
      state = S.everyday.downloading(Math.round(progress?.percentage ?? 0));
    else if (verifying) state = S.everyday.verifying;
    else if (failed || (info && !info.is_downloaded))
      state = (
        <span className="flex items-center justify-between gap-3">
          <span className={failed ? "text-warning" : undefined}>
            {failed ? S.everyday.downloadFailed : S.everyday.notDownloaded}
          </span>
          <Button variant="secondary" size="sm" onClick={() => download(model)}>
            {S.everyday.download}
          </Button>
        </span>
      );
    else state = S.everyday.ready;
  }

  return (
    <>
      <SettingContainer
        title={S.everyday.modelTitle}
        description={S.everyday.modelDescription}
        grouped
        layout="stacked"
      >
        <div className="flex flex-col gap-2">
          <Dropdown
            options={[
              { value: OFF, label: S.everyday.off },
              { value: EVERYDAY_MODELS.light, label: S.everyday.light },
              { value: EVERYDAY_MODELS.better, label: S.everyday.better },
            ]}
            selectedValue={model || OFF}
            onSelect={change}
            disabled={downloading}
          />
          {model !== EVERYDAY_MODELS.light && prefersLight() && (
            <p className="text-xs text-ink-3">{S.everyday.recommendLight}</p>
          )}
          {state && <div className="text-sm text-ink-2">{state}</div>}
          <p className="text-xs text-ink-3">{S.everyday.credit}</p>
        </div>
      </SettingContainer>
      {model && (
        <ToggleSwitch
          checked={punctuation}
          onChange={changePunctuation}
          isUpdating={punctuationBusy}
          label={S.everyday.punctuationTitle}
          description={S.everyday.punctuationDescription}
          grouped
        />
      )}
    </>
  );
};
