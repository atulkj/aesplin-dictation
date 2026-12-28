import React, { useEffect, useState } from "react";
import { ArrowRight, Trash2 } from "lucide-react";
import { commands, type Replacement } from "@/bindings";
import { Button } from "@/components/ui/Button";
import { Input } from "@/components/ui/Input";
import { SettingsGroup } from "@/components/ui/SettingsGroup";
import { Switch } from "@/components/ui/Switch";
import { useSettings } from "@/hooks/useSettings";
import { S } from "./strings";
import { TeachWord } from "./TeachWord";

/** "a  Pixa ban" and "a pixa ban" are the same "when it writes". */
const key = (from: string) => from.trim().toLowerCase().split(/\s+/).join(" ");

/** A word from the old Words list, waiting for its "when it writes". */
const isWaiting = (p: Replacement) => p.from.trim() === "";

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
  const isListed = (from: string) =>
    from.trim() !== "" && pairs.some((p) => key(p.from) === key(from));

  // A word waiting for its "when it writes" has it now, so it stops waiting.
  const addPair = (pair: Replacement) => {
    const next = pairs.filter((p) => !isWaiting(p) || p.to !== pair.to);
    const at = next.findIndex((p) => key(p.from) === key(pair.from));
    if (at >= 0) next[at] = pair;
    else next.push(pair);
    return save(next);
  };

  const canAdd = !busy && from.trim() !== "" && to.trim() !== "";

  const add = async () => {
    if (!canAdd) return;
    await addPair({
      from: from.trim(),
      to: to.trim(),
      exact_case: exactCase,
      enabled: true,
    });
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
      {pairs.some(isWaiting) && (
        <>
          <div className="px-4 py-3 rounded-lg border border-logo-primary bg-logo-primary/15">
            <h2 className="text-sm font-semibold">{S.autoText.movedTitle}</h2>
            <p className="text-small text-ink-2">{S.autoText.movedNote}</p>
          </div>
          <SettingsGroup title={S.autoText.moved}>
            {pairs.map(
              (pair, index) =>
                isWaiting(pair) && (
                  <MovedWord
                    key={pair.to}
                    word={pair.to}
                    busy={busy}
                    isListed={isListed}
                    add={(from) => addPair({ ...pair, from, enabled: true })}
                    remove={() => save(pairs.filter((_, i) => i !== index))}
                  />
                ),
            )}
          </SettingsGroup>
        </>
      )}

      <TeachWord />

      <SettingsGroup title={S.autoText.title} description={S.autoText.note}>
        {pairs.every(isWaiting) ? (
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
              if (isWaiting(pair)) return null;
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
              {isListed(from) ? S.autoText.update : S.autoText.add}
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

/** One word from the old Words list. Saying what is written for it turns it
 * into an ordinary pair, switched on. */
const MovedWord: React.FC<{
  word: string;
  busy: boolean;
  isListed: (from: string) => boolean;
  add: (from: string) => void;
  remove: () => void;
}> = ({ word, busy, isListed, add, remove }) => {
  const [from, setFrom] = useState("");
  const canAdd = !busy && from.trim() !== "";
  return (
    <form
      className="px-4 py-2 flex items-center gap-3 text-sm"
      onSubmit={(e) => {
        e.preventDefault();
        if (canAdd) add(from.trim());
      }}
    >
      <Input
        className="flex-1 min-w-0"
        value={from}
        onChange={(e) => setFrom(e.target.value)}
        placeholder={S.autoText.movedPlaceholder}
        aria-label={S.autoText.movedLabel(word)}
      />
      <ArrowRight className="w-4 h-4 text-ink-3 shrink-0" aria-hidden />
      <span className="flex-1 min-w-0 break-words font-medium select-text">
        {word}
      </span>
      <Button type="submit" size="sm" disabled={!canAdd}>
        {isListed(from) ? S.autoText.update : S.autoText.add}
      </Button>
      <Button
        type="button"
        variant="danger-ghost"
        size="sm"
        disabled={busy}
        onClick={remove}
        aria-label={S.autoText.delete(word)}
        title={S.autoText.delete(word)}
      >
        <Trash2 className="w-4 h-4" aria-hidden />
      </Button>
    </form>
  );
};
