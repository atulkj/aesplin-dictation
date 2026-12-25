import React, { useState } from "react";
import { Button } from "@/components/ui/Button";
import { useModelStore } from "@/stores/modelStore";
import { S } from "./strings";

/** Whether `model` is downloaded, in words, with a button when it isn't.
 * `download` takes an id, since the choice may be newer than `model`. */
export const useModelDownload = (model: string) => {
  const info = useModelStore((s) => s.models.find((m) => m.id === model));
  const downloading = useModelStore((s) => model in s.downloadingModels);
  const verifying = useModelStore((s) => model in s.verifyingModels);
  const progress = useModelStore((s) => s.downloadProgress[model]);
  const downloadModel = useModelStore((s) => s.downloadModel);
  const [failed, setFailed] = useState(false);

  /** Does nothing if it is downloaded already. */
  const download = async (id: string) => {
    setFailed(false);
    const chosen = useModelStore.getState().models.find((m) => m.id === id);
    if (chosen && !chosen.is_downloaded && !(await downloadModel(id)))
      setFailed(true);
  };

  let state: React.ReactNode = S.download.ready;
  if (downloading)
    state = S.download.downloading(Math.round(progress?.percentage ?? 0));
  else if (verifying) state = S.download.verifying;
  else if (failed || (info && !info.is_downloaded))
    state = (
      <span className="flex items-center justify-between gap-3">
        <span className={failed ? "text-warning" : undefined}>
          {failed ? S.download.failed : S.download.notDownloaded}
        </span>
        <Button variant="secondary" size="sm" onClick={() => download(model)}>
          {S.download.download}
        </Button>
      </span>
    );

  return { download, downloading, state };
};
