import React from "react";
import {
  commands,
  type DictationMode,
  type ShortcutActivation,
} from "@/bindings";
import { Dropdown } from "@/components/ui/Dropdown";
import { SettingContainer } from "@/components/ui/SettingContainer";
import { useSettings } from "@/hooks/useSettings";
import { S, SHORTCUT_BEHAVIOURS } from "./strings";

/** How Medical or Everyday Dictation's keyboard shortcut starts and stops
 * dictation: each has its own setting. */
export const ShortcutBehaviourSetting: React.FC<{ mode: DictationMode }> = ({
  mode,
}) => {
  const { getSetting, updateSetting, refreshSettings } = useSettings();
  const everyday = mode === "everyday";
  const selected =
    (everyday
      ? getSetting("everyday_shortcut_activation")
      : getSetting("shortcut_activation")) ?? "hold_or_double_tap";

  const change = async (value: string) => {
    const activation = value as ShortcutActivation;
    if (everyday) {
      await commands.changeEverydayShortcutActivationSetting(activation);
      await refreshSettings();
    } else {
      await updateSetting("shortcut_activation", activation);
    }
  };

  return (
    <SettingContainer
      title={
        everyday
          ? S.shortcutBehaviour.everydayTitle
          : S.shortcutBehaviour.medicalTitle
      }
      description={
        everyday
          ? S.shortcutBehaviour.everydayDescription
          : S.shortcutBehaviour.medicalDescription
      }
      descriptionMode="tooltip"
      grouped
    >
      <Dropdown
        options={SHORTCUT_BEHAVIOURS}
        menuClassName="right-0 w-80 max-w-[calc(100vw-2rem)]"
        selectedValue={selected}
        onSelect={change}
      />
    </SettingContainer>
  );
};
