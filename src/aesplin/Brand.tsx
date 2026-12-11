import React from "react";
import { APP_NAME } from "./strings";

/** The microphone mark, drawn so it follows the theme colour. */
export const MicMark: React.FC<{ className?: string; title?: string }> = ({
  className = "",
  title,
}) => (
  <svg
    viewBox="0 0 24 24"
    className={className}
    role={title ? "img" : undefined}
    aria-hidden={title ? undefined : true}
    aria-label={title}
  >
    <rect x="8.5" y="2.5" width="7" height="12" rx="3.5" fill="currentColor" />
    <path
      d="M5.5 11.5a6.5 6.5 0 0 0 13 0"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
    />
    <path
      d="M12 18v3.2M8.5 21.3h7"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
    />
  </svg>
);

/** Logo tile and name, for the window header and setup. */
export const Brand: React.FC<{ size?: "sm" | "lg" }> = ({ size = "sm" }) => {
  const tile =
    size === "lg" ? "w-12 h-12 rounded-[12px]" : "w-8 h-8 rounded-[8px]";
  const icon = size === "lg" ? "w-7 h-7" : "w-5 h-5";
  const name = size === "lg" ? "text-[26px]" : "text-[17px]";
  return (
    <div className="flex items-center gap-2.5">
      <span
        className={`${tile} flex items-center justify-center bg-background-ui text-white shadow-sm`}
      >
        <MicMark className={icon} />
      </span>
      <span className={`${name} font-semibold tracking-tight`}>{APP_NAME}</span>
    </div>
  );
};
