import React, { useState } from "react";
import { ToggleSwitch } from "@/components/ui/ToggleSwitch";
import { useSettings } from "@/hooks/useSettings";

/** An on/off setting saved by its own command, then re-read. */
export const CommandToggle: React.FC<{
  checked: boolean;
  save: (on: boolean) => Promise<void>;
  label: string;
  description: string;
}> = ({ checked, save, label, description }) => {
  const { refreshSettings } = useSettings();
  const [busy, setBusy] = useState(false);

  const change = async (on: boolean) => {
    setBusy(true);
    try {
      await save(on);
      await refreshSettings();
    } finally {
      setBusy(false);
    }
  };

  return (
    <ToggleSwitch
      checked={checked}
      onChange={change}
      isUpdating={busy}
      label={label}
      description={description}
      grouped
    />
  );
};
