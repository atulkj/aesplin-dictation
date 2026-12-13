import React, { useState } from "react";
import { commands, type PasteMethod } from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import { PASTE_METHODS, S } from "./strings";

/** How dictated text gets into the other app: two paste shortcuts, or typed. */
export const PasteMethodSetting: React.FC = () => {
  const { getSetting, refreshSettings } = useSettings();
  const [busy, setBusy] = useState(false);
  const selected = getSetting("paste_method") ?? "ctrl_v";

  const change = async (method: PasteMethod) => {
    setBusy(true);
    try {
      await commands.changePasteMethodSetting(method);
      await refreshSettings();
    } finally {
      setBusy(false);
    }
  };

  return (
    <div role="radiogroup" aria-label={S.settings.pasteMethod}>
      {PASTE_METHODS.map((method) => (
        <label
          key={method}
          className={`flex gap-3 px-4 py-3 border-t border-line first:border-t-0 ${
            busy ? "cursor-wait" : "cursor-pointer"
          }`}
        >
          <input
            type="radio"
            name="paste-method"
            className="mt-1 shrink-0 accent-background-ui"
            checked={selected === method}
            disabled={busy}
            onChange={() => change(method)}
          />
          <span>
            <span className="text-sm font-medium">
              {S.pasteMethod.title[method]}
            </span>
            {method === "ctrl_v" && (
              <span className="ml-2 text-xs text-ink-3">
                {S.pasteMethod.recommended}
              </span>
            )}
            <span className="block text-xs text-ink-3 mt-0.5">
              {S.pasteMethod.description[method]}
            </span>
          </span>
        </label>
      ))}
    </div>
  );
};
