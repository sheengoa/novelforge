type SheengoIconName =
  | "dashboard"
  | "project"
  | "novel"
  | "music"
  | "comic"
  | "commerce"
  | "publish"
  | "settings"
  | "moonlight"
  | "level"
  | "chevronLeft"
  | "chevronRight";

export function SheengoIcon({
  name,
  className = "h-5 w-5",
  strokeWidth = 1.8,
}: {
  name: SheengoIconName;
  className?: string;
  strokeWidth?: number;
}) {
  const common = {
    fill: "none",
    stroke: "currentColor",
    strokeWidth,
    strokeLinecap: "round" as const,
    strokeLinejoin: "round" as const,
  };

  return (
    <svg aria-hidden="true" viewBox="0 0 24 24" className={className}>
      {name === "dashboard" ? <path {...common} d="M5 5h6v6H5zM13 5h6v4h-6zM5 13h4v6H5zM11 13h8v6h-8z" /> : null}
      {name === "project" ? <path {...common} d="M4 7h6l2 2h8v9a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2z" /> : null}
      {name === "novel" ? <><path {...common} d="M6 4h9a3 3 0 0 1 3 3v13H8a2 2 0 0 1-2-2z" /><path {...common} d="M9 8h6M9 12h5M9 16h4" /></> : null}
      {name === "music" ? <><path {...common} d="M9 18V6l9-2v12" /><circle {...common} cx="6.5" cy="18" r="2.5" /><circle {...common} cx="15.5" cy="16" r="2.5" /></> : null}
      {name === "comic" ? <><path {...common} d="M5 5h14v11H9l-4 4z" /><path {...common} d="M8 9h3M13 9h3M8 13h8" /></> : null}
      {name === "commerce" ? <><path {...common} d="M6 8h15l-2 8H8z" /><path {...common} d="M6 8 5 5H3" /><circle {...common} cx="9" cy="20" r="1" /><circle {...common} cx="17" cy="20" r="1" /></> : null}
      {name === "publish" ? <><path {...common} d="M12 4v12M7 9l5-5 5 5" /><path {...common} d="M5 15v4h14v-4" /></> : null}
      {name === "settings" ? <><circle {...common} cx="12" cy="12" r="3" /><path {...common} d="M12 3v3M12 18v3M4.2 7.5l2.6 1.5M17.2 15l2.6 1.5M19.8 7.5 17.2 9M6.8 15l-2.6 1.5" /></> : null}
      {name === "moonlight" ? <path {...common} d="M18.5 15.5A8 8 0 0 1 8.5 5.5 7 7 0 1 0 18.5 15.5z" /> : null}
      {name === "level" ? <path {...common} d="m12 4 2.2 4.5 5 .7-3.6 3.5.9 5-4.5-2.4-4.5 2.4.9-5-3.6-3.5 5-.7z" /> : null}
      {name === "chevronLeft" ? <path {...common} d="m14.5 6-6 6 6 6" /> : null}
      {name === "chevronRight" ? <path {...common} d="m9.5 6 6 6-6 6" /> : null}
    </svg>
  );
}
