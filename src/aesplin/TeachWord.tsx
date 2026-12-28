import React, { useEffect, useRef, useState } from "react";
import { Channel } from "@tauri-apps/api/core";
import { AudioLines, Trash2 } from "lucide-react";
import { commands, type TeachProgress } from "@/bindings";
import { Button } from "@/components/ui/Button";
import { Input } from "@/components/ui/Input";
import { SettingsGroup } from "@/components/ui/SettingsGroup";
import { S } from "./strings";
import { useDictationStatus } from "./useDictationStatus";

/** How long the page shows what to say next before it listens again. */
const PAUSE_MS = 600;

/** Teaching a word by voice, and the words that were taught (see
 * taught_words in Rust). One click starts a lesson; it then goes from one
 * recording to the next by itself, and stops only when one didn't count. */
export const TeachWord: React.FC = () => {
  const { status, modelDownloaded } = useDictationStatus();
  const dictating = status === "recording" || status === "transcribing";
  const [words, setWords] = useState<string[]>([]);
  const [text, setText] = useState("");
  // The word being taught, and how far that is.
  const [word, setWord] = useState<string | null>(null);
  const [progress, setProgress] = useState<TeachProgress | null>(null);
  const [recording, setRecording] = useState(false);
  // A microphone can take a while to start.
  const [hears, setHears] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  // Goes up with each start and cancel, so an older lesson stops.
  const lesson = useRef(0);

  const refresh = () => commands.listTaughtWords().then(setWords);

  const cancel = () => {
    lesson.current += 1;
    setWord(null);
    setMessage(null);
    // It may have been saved just before.
    commands.cancelTeaching().then(refresh);
  };

  useEffect(() => {
    refresh();
    // Leaving the tab ends a lesson.
    return () => {
      lesson.current += 1;
      commands.cancelTeaching();
    };
  }, []);

  /** Records until the word is saved or a recording didn't count. */
  const listen = async (word: string) => {
    const mine = ++lesson.current;
    setMessage(null);
    for (;;) {
      setRecording(true);
      setHears(false);
      const microphone = new Channel<null>(
        () => mine === lesson.current && setHears(true),
      );
      const progress = await commands.teachWord(word, microphone);
      if (mine !== lesson.current) return;
      setRecording(false);
      setHears(false);
      setProgress(progress);
      if (progress.done) {
        setWord(null);
        setText("");
        setMessage(S.teach.done(word));
        await refresh();
        return;
      }
      if (progress.problem) {
        setMessage(S.teach.problems[progress.problem]);
        return;
      }
      await new Promise((resolve) => setTimeout(resolve, PAUSE_MS));
      if (mine !== lesson.current) return;
    }
  };

  const start = (word: string) => {
    setWord(word);
    setProgress(null);
    listen(word);
  };

  const forget = async (word: string) => {
    const result = await commands.forgetTaughtWord(word);
    setMessage(result.status === "error" ? S.teach.problems.failed : null);
    await refresh();
  };

  const canTeach =
    modelDownloaded &&
    !dictating &&
    word === null &&
    /[\p{L}\p{N}]/u.test(text);

  return (
    <SettingsGroup title={S.teach.title} description={S.teach.note}>
      {words.length > 0 && (
        <ul className="px-4 py-2 flex flex-col">
          {words.map((taught) => (
            <li key={taught} className="flex items-center gap-2 text-sm">
              <AudioLines className="w-4 h-4 text-ink-3" aria-hidden />
              <span className="flex-1 min-w-0 break-words font-medium select-text">
                {taught}
              </span>
              <Button
                variant="ghost"
                size="sm"
                disabled={!modelDownloaded || dictating || word !== null}
                onClick={() => start(taught)}
              >
                {S.teach.again}
              </Button>
              <Button
                variant="danger-ghost"
                size="sm"
                disabled={word !== null}
                onClick={() => forget(taught)}
                aria-label={S.teach.forget(taught)}
                title={S.teach.forget(taught)}
              >
                <Trash2 className="w-4 h-4" aria-hidden />
              </Button>
            </li>
          ))}
        </ul>
      )}
      <div className="px-4 py-3 flex flex-col gap-2">
        {word === null ? (
          <form
            className="flex items-center gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              if (canTeach) start(text.trim());
            }}
          >
            <Input
              className="flex-1 min-w-0"
              value={text}
              onChange={(e) => setText(e.target.value)}
              placeholder={S.teach.placeholder}
              aria-label={S.teach.placeholder}
            />
            <Button type="submit" size="md" disabled={!canTeach}>
              {S.teach.start}
            </Button>
          </form>
        ) : (
          <div className="flex items-center justify-between gap-3 rounded-lg bg-wash p-3">
            <div className="flex flex-col gap-1">
              <span className="text-xs text-ink-3">
                {S.teach.step((progress?.said ?? 0) + 1)}
                {hears && ` · ${S.teach.speak}`}
              </span>
              <span className="flex items-center gap-2 text-sm">
                <span
                  className={`inline-block shrink-0 w-2.5 h-2.5 rounded-full ${
                    hears ? "bg-background-ui animate-pulse" : "bg-line"
                  }`}
                />
                {S.teach.say[progress?.said ?? 0](word)}
              </span>
            </div>
            <div className="flex gap-2">
              {!recording && message && (
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={dictating}
                  onClick={() => listen(word)}
                >
                  {S.teach.tryAgain}
                </Button>
              )}
              <Button variant="ghost" size="sm" onClick={cancel}>
                {S.teach.cancel}
              </Button>
            </div>
          </div>
        )}
        {message && (
          <p
            className={`text-xs ${word === null ? "text-ink-2" : "text-warning"}`}
          >
            {message}
          </p>
        )}
        <p className="text-xs text-ink-3">{S.teach.tip}</p>
      </div>
    </SettingsGroup>
  );
};
