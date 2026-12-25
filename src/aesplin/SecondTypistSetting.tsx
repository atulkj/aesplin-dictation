import React from "react";
import { commands } from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import { CommandToggle } from "./CommandToggle";
import { EVERYDAY_MODELS, S } from "./strings";
import { useModelDownload } from "./useModelDownload";

const MODEL = EVERYDAY_MODELS.light;

/** 4 GB of memory or less, as the browser rounds it. */
const tooLittleMemory = () =>
  ((navigator as Navigator & { deviceMemory?: number }).deviceMemory ?? 8) <= 4;

/** Switches the second typist on or off, and downloads its model. */
export const SecondTypistSetting: React.FC = () => {
  const { getSetting } = useSettings();
  const on = getSetting("second_typist") ?? false;
  const { download, state } = useModelDownload(MODEL);

  const save = async (enabled: boolean) => {
    await commands.changeSecondTypistSetting(enabled);
    if (enabled) download(MODEL);
  };

  return (
    <div>
      <CommandToggle
        checked={on}
        save={save}
        label={S.secondTypist.title}
        description={S.secondTypist.description}
      />
      <div className="flex flex-col gap-1 px-4 pb-2">
        {tooLittleMemory() && (
          <p className="text-xs text-ink-3">{S.secondTypist.lowMemory}</p>
        )}
        {on && getSetting("floating_mic") === false && (
          <p className="text-xs text-ink-3">{S.secondTypist.noFloatingMic}</p>
        )}
        {on && <div className="text-sm text-ink-2">{state}</div>}
      </div>
    </div>
  );
};
