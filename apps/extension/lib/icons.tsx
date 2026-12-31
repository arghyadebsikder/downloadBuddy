/** Line icons of the design, on a 24x24 grid and drawn in the current text colour. */
const PATHS = {
  download: <path d="M12 4v11M7 10.5l5 5 5-5M5 20h14" />,
  options: (
    <>
      <path d="M4 7h10M18 7h2M4 17h2M10 17h10" />
      <circle cx="16" cy="7" r="2" />
      <circle cx="8" cy="17" r="2" />
    </>
  ),
  chevron: <path d="M7 10l5 5 5-5" />,
  folder: <path d="M3.5 7A1.5 1.5 0 0 1 5 5.5h4l2 2.5h8a1.5 1.5 0 0 1 1.5 1.5V17a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.500 17z" />,
  video: (
    <>
      <rect x="3.5" y="5.5" width="17" height="13" rx="2.5" />
      <path d="M10.5 9.5v5l4-2.5z" />
    </>
  ),
  music: (
    <>
      <circle cx="8" cy="17" r="2.5" />
      <circle cx="17" cy="15" r="2.5" />
      <path d="M10.5 17V6l9-2v11" />
    </>
  ),
  document: (
    <>
      <path d="M6.5 3.5h7l4 4v13h-11z" />
      <path d="M13.5 3.5v4h4M9.5 12.5h5M9.5 16h5" />
    </>
  ),
  archive: (
    <>
      <rect x="4.5" y="4" width="15" height="16" rx="2" />
      <path d="M12 4v3M12 9v2M10.5 14h3v3h-3z" />
    </>
  ),
  program: (
    <>
      <rect x="4" y="4" width="16" height="16" rx="4" />
      <path d="M4 9h16" />
    </>
  ),
  file: (
    <>
      <path d="M6.5 3.5h7l4 4v13h-11z" />
      <path d="M13.5 3.5v4h4" />
    </>
  ),
};

export type IconName = keyof typeof PATHS;

export function Icon({ name, size = 20, stroke = 1.8 }: { name: IconName; size?: number; stroke?: number }) {
  return (
    <svg className="icon" width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={stroke} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {PATHS[name]}
    </svg>
  );
}

export function Logo({ size = 26 }: { size?: number }) {
  return (
    <span className="logo" style={{ width: size, height: size }}>
      <Icon name="download" size={Math.round(size * 0.62)} stroke={2.4} />
    </span>
  );
}

/** The size comes from the class around it; a picture that fails to load leaves the placeholder. */
export function Thumb({ src, className }: { src?: string | null; className?: string }) {
  return (
    <span className={`thumb ${className ?? ""}`}>
      <Icon name="video" size={26} />
      {src ? <img key={src} src={src} alt="" onError={(e) => ((e.target as HTMLImageElement).style.display = "none")} /> : null}
    </span>
  );
}
