import React from "react";
import { commands } from "@/bindings";
import { Dropdown } from "@/components/ui/Dropdown";
import { SettingContainer } from "@/components/ui/SettingContainer";
import { useSettings } from "@/hooks/useSettings";
import { EVERYDAY_MODELS, S } from "./strings";
import { useModelDownload } from "./useModelDownload";

const OFF = "off";

/** Four or fewer cores, or under 8 GB of memory: the full model would be
 * slow here. (The browser reports memory rounded, at most 8.) */
const prefersLight = () => {
  const memory = (navigator as Navigator & { deviceMemory?: number })
    .deviceMemory;
  return navigator.hardwareConcurrency <= 4 || (memory ?? 8) < 8;
};

/** Turn Everyday Dictation on with the Light or Better model, or off, and
 * download the chosen model. */
export const EverydaySettings: React.FC = () => {
  const { getSetting, refreshSettings } = useSettings();
  const model = getSetting("everyday_model") ?? "";
  const { download, downloading, state } = useModelDownload(model);

  const change = async (value: string) => {
    const id = value === OFF ? "" : value;
    await commands.changeEverydayModelSetting(id);
    await refreshSettings();
    download(id);
  };

  return (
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
        {model && <div className="text-sm text-ink-2">{state}</div>}
        <p className="text-xs text-ink-3">{S.everyday.credit}</p>
      </div>
    </SettingContainer>
  );
};
