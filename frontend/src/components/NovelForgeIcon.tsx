type NovelForgeIconName =
  | "dashboard"
  | "project"
  | "novel"
  | "publish"
  | "settings"
  | "chevronLeft"
  | "chevronRight";

export function NovelForgeIcon({
  name,
  className = "h-5 w-5",
  strokeWidth = 1.8,
}: {
  name: NovelForgeIconName;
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
      {name === "publish" ? <><path {...common} d="M12 4v12M7 9l5-5 5 5" /><path {...common} d="M5 15v4h14v-4" /></> : null}
      {name === "settings" ? <><circle {...common} cx="12" cy="12" r="3" /><path {...common} d="M12 3v3M12 18v3M4.2 7.5l2.6 1.5M17.2 15l2.6 1.5M19.8 7.5 17.2 9M6.8 15l-2.6 1.5" /></> : null}
      {name === "chevronLeft" ? <path {...common} d="m14.5 6-6 6 6 6" /> : null}
      {name === "chevronRight" ? <path {...common} d="m9.5 6 6 6-6 6" /> : null}
    </svg>
  );
}
