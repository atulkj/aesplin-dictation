import React, { useEffect, useState } from "react";
import { version } from "@tauri-apps/plugin-os";
import { commands, type TypingPermission } from "@/bindings";
import { Button } from "@/components/ui/Button";
import { S } from "./strings";

/** Whether the computer lets Aesplin type, asked every second until it does.
 * Only a Mac ever says no. */
export const useTypingPermission = () => {
  const [permission, setPermission] = useState<TypingPermission>();
  useEffect(() => {
    if (permission === "allowed") return;
    const check = () => commands.typingPermission().then(setPermission);
    check();
    const timer = setInterval(check, 1000);
    return () => clearInterval(timer);
  }, [permission]);
  return permission;
};

/** From this version of macOS an app is allowed everywhere or in chosen apps. */
const choosesApps = () => {
  const [major, minor = 0] = version().split(".").map(Number);
  return major > 27 || (major === 27 && minor >= 3);
};

/** How to let Aesplin type, for a Mac. */
export const TypingPermissionCard: React.FC<{
  permission: TypingPermission | undefined;
}> = ({ permission }) => {
  const allowed = permission === "allowed";
  return (
    <section
      className={`rounded-lg border border-line p-4 flex flex-col gap-3 ${
        allowed ? "bg-background" : "bg-warning-wash"
      }`}
    >
      <h2 className="text-body font-semibold">{S.typing.title}</h2>
      <p className="text-small text-ink-2">{S.typing.why}</p>
      {allowed ? (
        <p className="text-small font-medium text-moss">{S.typing.allowed}</p>
      ) : (
        <>
          <p className="text-small">
            {permission === "some_apps"
              ? S.typing.someApps
              : choosesApps()
                ? S.typing.stepsChoosingApps
                : S.typing.steps}
          </p>
          <Button
            size="sm"
            className="self-start"
            onClick={() => commands.askTypingPermission()}
          >
            {S.typing.allow}
          </Button>
        </>
      )}
    </section>
  );
};
