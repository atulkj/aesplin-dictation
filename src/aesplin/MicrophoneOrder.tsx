import React, { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { ChevronDown, ChevronUp, Plus, X } from "lucide-react";
import {
  commands,
  type MicrophoneOrder,
  type MicrophoneState,
} from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import { S } from "./strings";

/** The microphone list and what is plugged in (see microphone_order.rs).
 * Looks again when a microphone is plugged in or out, when the window comes to
 * the front, and after each dictation, but not while one is starting. */
const useMicrophoneOrder = () => {
  const [order, setOrder] = useState<MicrophoneOrder | null>(null);
  const latest = useRef(0);

  const refresh = useCallback(async () => {
    const request = ++latest.current;
    const result = await commands.getMicrophoneOrder();
    if (request === latest.current && result.status === "ok")
      setOrder(result.data);
  }, []);

  useEffect(() => {
    refresh();
    window.addEventListener("focus", refresh);
    navigator.mediaDevices?.addEventListener("devicechange", refresh);
    const unlisten = listen<string>("dictation-state", (event) => {
      if (event.payload === "idle") refresh();
    });
    return () => {
      window.removeEventListener("focus", refresh);
      navigator.mediaDevices?.removeEventListener("devicechange", refresh);
      unlisten.then((u) => u());
    };
  }, [refresh]);

  return { order, refresh };
};

/** One line on the Dictate tab, only when the first microphone isn't used. */
export const MicrophoneInUse: React.FC = () => {
  const { order } = useMicrophoneOrder();
  const first = order?.listed[0];
  if (!order || !first?.state || first.state === "in_use") return null;
  const used = order.listed.find((m) => m.state === "in_use")?.name ?? null;
  return (
    <span className="text-small font-medium" role="status">
      {order.windows_default === "not_plugged_in"
        ? S.microphones.noMicrophone
        : S.microphones.usingInstead(
            used,
            first.name,
            first.state === "would_not_open",
          )}
    </span>
  );
};

const BADGE: Record<MicrophoneState, string> = {
  in_use: "bg-moss-wash border-transparent text-moss",
  plugged_in: "border-line text-ink-2",
  not_plugged_in: "bg-wash border-transparent text-ink-2",
  would_not_open: "bg-warning-wash border-transparent text-warning",
};

const Row: React.FC<{
  rank: number;
  name: string;
  state?: MicrophoneState | null;
  badge?: string;
  children?: React.ReactNode;
}> = ({ rank, name, state, badge, children }) => (
  <li className="flex items-center gap-3 px-4 py-2 text-sm">
    <span className="w-4 shrink-0 text-ink-3 tabular-nums">{rank}</span>
    <span className="flex-1 min-w-0 break-words">{name}</span>
    {(state || badge) && (
      <span
        className={`shrink-0 rounded-full border px-2.5 py-0.5 text-xs font-medium ${BADGE[state ?? "plugged_in"]}`}
      >
        {state ? S.microphones.states[state] : badge}
      </span>
    )}
    <span className="flex items-center justify-end w-[76px] shrink-0">
      {children}
    </span>
  </li>
);

const RowButton: React.FC<{
  label: string;
  off?: boolean;
  onClick: () => void;
  children: React.ReactNode;
}> = ({ label, off = false, onClick, children }) => (
  <button
    type="button"
    aria-label={label}
    title={label}
    // Not `disabled`, which would drop keyboard focus when a row reaches the
    // top or bottom.
    aria-disabled={off}
    onClick={() => !off && onClick()}
    className={`p-1 rounded focus-visible:outline-2 focus-visible:outline-background-ui ${
      off
        ? "opacity-30 cursor-default"
        : "text-ink-2 cursor-pointer hover:bg-wash hover:text-text"
    }`}
  >
    {children}
  </button>
);

/** Settings: the doctor's microphones, first to last. */
export const MicrophoneOrderSetting: React.FC = () => {
  const { refreshSettings } = useSettings();
  const { order, refresh } = useMicrophoneOrder();
  const [adding, setAdding] = useState(false);
  const saving = useRef(false);
  const addButton = useRef<HTMLButtonElement>(null);
  if (!order) return null;

  const names = order.listed.map((m) => m.name);

  const save = async (next: string[]) => {
    if (saving.current) return;
    saving.current = true;
    try {
      await commands.changeMicrophoneOrder(next);
      await Promise.all([refresh(), refreshSettings()]);
    } finally {
      saving.current = false;
    }
  };

  const swap = (a: number, b: number) => {
    const next = [...names];
    [next[a], next[b]] = [next[b], next[a]];
    save(next);
  };

  return (
    <div>
      <div className="px-4 pt-3 pb-2">
        <h3 className="text-sm font-medium">{S.microphones.title}</h3>
        <p className="text-small text-ink-2">{S.microphones.note}</p>
      </div>
      <ol
        aria-label={S.microphones.title}
        className="divide-y divide-line border-y border-line"
      >
        {order.listed.map(({ name, state }, i) => (
          <Row key={name} rank={i + 1} name={name} state={state}>
            <RowButton
              label={S.microphones.moveUp(name)}
              off={i === 0}
              onClick={() => swap(i, i - 1)}
            >
              <ChevronUp className="w-4 h-4" aria-hidden />
            </RowButton>
            <RowButton
              label={S.microphones.moveDown(name)}
              off={i === names.length - 1}
              onClick={() => swap(i, i + 1)}
            >
              <ChevronDown className="w-4 h-4" aria-hidden />
            </RowButton>
            <RowButton
              label={S.microphones.remove(name)}
              onClick={() => {
                addButton.current?.focus();
                save(names.filter((n) => n !== name));
              }}
            >
              <X className="w-4 h-4" aria-hidden />
            </RowButton>
          </Row>
        ))}
        <Row
          rank={names.length + 1}
          name={S.microphones.windowsDefault}
          state={
            order.windows_default === "plugged_in"
              ? null
              : order.windows_default
          }
          badge={S.microphones.alwaysLast}
        />
      </ol>
      <button
        ref={addButton}
        type="button"
        aria-expanded={adding}
        onClick={() => {
          setAdding(!adding);
          refresh();
        }}
        className="flex items-center gap-1.5 mx-3 my-2 px-1 py-1 rounded text-sm font-medium text-background-ui cursor-pointer hover:underline focus-visible:outline-2 focus-visible:outline-background-ui"
      >
        <Plus className="w-4 h-4" aria-hidden />
        {S.microphones.add}
      </button>
      {adding && (
        <div className="px-4 pb-3 flex flex-col items-start gap-1">
          {order.can_add?.map((name) => (
            <button
              key={name}
              type="button"
              onClick={() => {
                setAdding(false);
                addButton.current?.focus();
                save([...names, name]);
              }}
              className="w-full text-start rounded border border-line px-3 py-1.5 text-sm cursor-pointer hover:bg-wash focus-visible:outline-2 focus-visible:outline-background-ui"
            >
              {name}
            </button>
          ))}
          {!order.can_add?.length && (
            <p className="text-small text-ink-2">
              {order.can_add ? S.microphones.noneToAdd : S.microphones.cantList}
            </p>
          )}
        </div>
      )}
    </div>
  );
};
