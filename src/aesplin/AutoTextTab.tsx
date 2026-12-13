import React, { useEffect, useState } from "react";
import { ArrowRight, Trash2 } from "lucide-react";
import { commands, type Replacement } from "@/bindings";
import { Button } from "@/components/ui/Button";
import { Input } from "@/components/ui/Input";
import { SettingsGroup } from "@/components/ui/SettingsGroup";
import { Switch } from "@/components/ui/Switch";
import { useSettings } from "@/hooks/useSettings";
import { S } from "./strings";

/** "a  Pixa ban" and "a pixa ban" are the same "when it writes". */
const key = (from: string) => from.trim().toLowerCase().split(/\s+/).join(" ");

/** The Auto Text tab: the doctor's replacement pairs (see replacements.rs).
 * `prefill` is a word chosen in Recent, put in "When it writes". */
export const AutoTextTab: React.FC<{ prefill: string }> = ({ prefill }) => {
  const { getSetting, refreshSettings } = useSettings();
  const pairs = getSetting("replacements") ?? [];
  const [from, setFrom] = useState(prefill);
  const [to, setTo] = useState("");
  const [exactCase, setExactCase] = useState(false);
  const [busy, setBusy] = useState(false);
  const [sample, setSample] = useState("");
  const [preview, setPreview] = useState("");

  const save = async (next: Replacement[]) => {
    setBusy(true);
    try {
      await commands.changeReplacementsSetting(next);
      await refreshSettings();
    } finally {
      setBusy(false);
    }
  };

  const change = (index: number, patch: Partial<Replacement>) =>
    save(pairs.map((p, i) => (i === index ? { ...p, ...patch } : p)));

  // Adding a pair whose "when it writes" is already listed updates that one.
  const existing = pairs.findIndex((p) => key(p.from) === key(from));
  const canAdd = !busy && from.trim() !== "" && to.trim() !== "";

  const add = async () => {
    if (!canAdd) return;
    const pair: Replacement = {
      from: from.trim(),
      to: to.trim(),
      exact_case: exactCase,
      enabled: true,
    };
    await save(
      existing >= 0
        ? pairs.map((p, i) => (i === existing ? pair : p))
        : [...pairs, pair],
    );
    setFrom("");
    setTo("");
    setExactCase(false);
  };

  // The "Try it" box runs the same code as a real dictation.
  const pairsJson = JSON.stringify(pairs);
  useEffect(() => {
    let current = true;
    if (!sample.trim()) {
      setPreview("");
      return;
    }
    commands
      .previewReplacements(sample, JSON.parse(pairsJson))
      .then((text) => current && setPreview(text))
      .catch(() => current && setPreview(""));
    return () => {
      current = false;
    };
  }, [sample, pairsJson]);

  return (
    <>
      <SettingsGroup title={S.autoText.title} description={S.autoText.note}>
        {pairs.length === 0 ? (
          <p className="px-4 py-3 text-small text-ink-3">{S.autoText.empty}</p>
        ) : (
          <div className="px-4 pt-3 pb-1 grid grid-cols-[auto_1fr_auto_1fr_auto_auto] gap-x-3 gap-y-2 items-center text-sm">
            <span className="text-xs text-ink-3">{S.autoText.on}</span>
            <span className="text-xs text-ink-3">{S.autoText.from}</span>
            <span />
            <span className="text-xs text-ink-3">{S.autoText.to}</span>
            <span />
            <span />
            {pairs.map((pair, index) => {
              const off = pair.enabled === false;
              const words = off ? "text-ink-3 line-through" : "";
              return (
                <React.Fragment key={`${index}-${pair.from}`}>
                  <Switch
                    checked={!off}
                    onChange={(on) => change(index, { enabled: on })}
                    disabled={busy}
                    ariaLabel={`${S.autoText.on}: ${pair.from}`}
                  />
                  <span className={`break-words select-text ${words}`}>
                    {pair.from}
                  </span>
                  <ArrowRight className="w-4 h-4 text-ink-3" aria-hidden />
                  <span
                    className={`break-words font-medium select-text ${words}`}
                  >
                    {pair.to}
                  </span>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() =>
                      change(index, { exact_case: !pair.exact_case })
                    }
                    title={S.autoText.caseHelp}
                    className={`text-xs whitespace-nowrap rounded-full border px-2 py-0.5 cursor-pointer ${
                      pair.exact_case
                        ? "border-background-ui text-text"
                        : "border-line text-ink-3"
                    }`}
                  >
                    {pair.exact_case
                      ? S.autoText.exactCase
                      : S.autoText.anyCase}
                  </button>
                  <Button
                    variant="danger-ghost"
                    size="sm"
                    disabled={busy}
                    onClick={() => save(pairs.filter((_, i) => i !== index))}
                    aria-label={S.autoText.delete(pair.from)}
                    title={S.autoText.delete(pair.from)}
                  >
                    <Trash2 className="w-4 h-4" aria-hidden />
                  </Button>
                </React.Fragment>
              );
            })}
          </div>
        )}
        <form
          className="px-4 py-3 flex flex-col gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            add();
          }}
        >
          <div className="flex items-center gap-2">
            <Input
              className="flex-1 min-w-0"
              value={from}
              onChange={(e) => setFrom(e.target.value)}
              placeholder={S.autoText.fromPlaceholder}
              aria-label={S.autoText.from}
            />
            <ArrowRight className="w-4 h-4 text-ink-3 shrink-0" aria-hidden />
            <Input
              className="flex-1 min-w-0"
              value={to}
              onChange={(e) => setTo(e.target.value)}
              placeholder={S.autoText.toPlaceholder}
              aria-label={S.autoText.to}
              autoFocus={prefill !== ""}
            />
            <Button type="submit" size="md" disabled={!canAdd}>
              {existing >= 0 ? S.autoText.update : S.autoText.add}
            </Button>
          </div>
          <label className="flex items-center gap-2 text-small cursor-pointer">
            <input
              type="checkbox"
              checked={exactCase}
              onChange={(e) => setExactCase(e.target.checked)}
            />
            {S.autoText.exactCaseOnly}
          </label>
          <p className="text-xs text-ink-3">{S.autoText.tip}</p>
        </form>
      </SettingsGroup>

      <SettingsGroup
        title={S.autoText.tryTitle}
        description={S.autoText.tryNote}
      >
        <div className="px-4 py-3 flex flex-col gap-2">
          <Input
            value={sample}
            onChange={(e) => setSample(e.target.value)}
            placeholder={S.autoText.tryPlaceholder}
            aria-label={S.autoText.tryTitle}
          />
          {preview && (
            <p className="text-small whitespace-pre-wrap select-text">
              {preview}
            </p>
          )}
          <p className="text-xs text-ink-3">{S.autoText.reviewNote}</p>
        </div>
      </SettingsGroup>
    </>
  );
};
