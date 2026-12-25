interface Props {
  size?: number;
}

export function BrandLogo({ size = 26 }: Props) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 32 32"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      aria-label="Agent Hub"
      style={{ flexShrink: 0 }}
    >
      <rect
        x="1"
        y="1"
        width="30"
        height="30"
        rx="8.5"
        fill="var(--bg)"
        stroke="var(--border-strong)"
        strokeWidth="1.2"
      />
      {/* Links from central hub to 3 equilateral satellite nodes (abstract A) */}
      <line x1="16" y1="17.2" x2="16" y2="8.2" stroke="var(--accent)" strokeWidth="1.9" strokeLinecap="round" />
      <line x1="16" y1="17.2" x2="8.4" y2="22.4" stroke="var(--accent)" strokeWidth="1.9" strokeLinecap="round" />
      <line x1="16" y1="17.2" x2="23.6" y2="22.4" stroke="var(--accent)" strokeWidth="1.9" strokeLinecap="round" />
      {/* Subtle outer bridge forming triangle/A silhouette */}
      <line x1="16" y1="8.2" x2="8.4" y2="22.4" stroke="var(--accent)" strokeOpacity="0.32" strokeWidth="1.2" strokeLinecap="round" />
      <line x1="16" y1="8.2" x2="23.6" y2="22.4" stroke="var(--accent)" strokeOpacity="0.32" strokeWidth="1.2" strokeLinecap="round" />
      {/* Outer nodes */}
      <circle cx="16" cy="8.2" r="2.7" fill="var(--accent)" />
      <circle cx="8.4" cy="22.4" r="2.7" fill="var(--accent)" />
      <circle cx="23.6" cy="22.4" r="2.7" fill="var(--accent)" />
      {/* Central hub core */}
      <circle cx="16" cy="17.2" r="3.6" fill="var(--accent)" />
      <circle cx="16" cy="17.2" r="1.45" fill="var(--bg)" />
    </svg>
  );
}
