import React, { useState } from "react";
import { commands } from "@/bindings";
import { Button } from "@/components/ui/Button";
import { ToggleSwitch } from "@/components/ui/ToggleSwitch";
import { SettingContainer } from "@/components/ui/SettingContainer";
import { useSettings } from "@/hooks/useSettings";
import { S } from "./strings";

/** Show or hide the floating microphone, and put it back in its corner. */
export const FloatingMicSetting: React.FC = () => {
  const { getSetting, refreshSettings } = useSettings();
  const [busy, setBusy] = useState(false);
  const enabled = getSetting("floating_mic") ?? true;

  const change = async (on: boolean) => {
    setBusy(true);
    try {
      await commands.changeFloatingMicSetting(on);
      await refreshSettings();
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <ToggleSwitch
        checked={enabled}
        onChange={change}
        isUpdating={busy}
        label={S.floatingMic.title}
        description={S.floatingMic.description}
        grouped
      />
      {enabled && (
        <SettingContainer
          title={S.floatingMic.positionTitle}
          description={S.floatingMic.positionDescription}
          grouped
        >
          <Button
            variant="secondary"
            size="sm"
            onClick={async () => {
              await commands.resetFloatingMicPosition();
              await refreshSettings();
            }}
          >
            {S.floatingMic.reset}
          </Button>
        </SettingContainer>
      )}
    </>
  );
};
