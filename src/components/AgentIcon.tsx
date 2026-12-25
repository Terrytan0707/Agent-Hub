interface Props {
  agentId: string;
  displayName?: string;
  size?: number;
  dim?: boolean;
}

function hashHue(id: string): number {
  let h = 0;
  for (let i = 0; i < id.length; i++) {
    h = (h * 31 + id.charCodeAt(i)) >>> 0;
  }
  return h % 360;
}

function initials(name: string): string {
  const clean = name.trim();
  if (!clean) return "?";
  const parts = clean.split(/[\s\-_]+/).filter(Boolean);
  if (parts.length >= 2) {
    return (parts[0][0] + parts[1][0]).toUpperCase();
  }
  return clean.slice(0, 2).toUpperCase();
}

export function AgentIcon({ agentId, displayName, size = 18, dim = false }: Props) {
  const id = agentId.toLowerCase();
  const title = displayName || agentId;

  const baseStyle: React.CSSProperties = {
    width: size,
    height: size,
    borderRadius: Math.max(4, Math.round(size * 0.28)),
    display: "inline-flex",
    alignItems: "center",
    justifyContent: "center",
    flexShrink: 0,
    opacity: dim ? 0.35 : 1,
    filter: dim ? "grayscale(1)" : "none",
  };

  if (id === "antigravity" || id === "gemini-cli") {
    return (
      <span
        title={title}
        style={{
          ...baseStyle,
          background: "linear-gradient(135deg, #1d2b4a, #243b6b)",
          border: "1px solid rgba(96, 165, 250, 0.32)",
        }}
      >
        <svg width={size * 0.68} height={size * 0.68} viewBox="0 0 16 16" fill="none">
          <path
            d="M8 1.5L9.8 6.2L14.5 8L9.8 9.8L8 14.5L6.2 9.8L1.5 8L6.2 6.2L8 1.5Z"
            fill="#60a5fa"
          />
        </svg>
      </span>
    );
  }

  if (id === "codex") {
    return (
      <span
        title={title}
        style={{
          ...baseStyle,
          background: "#e8edf5",
          border: "1px solid rgba(255,255,255,0.35)",
        }}
      >
        <svg width={size * 0.7} height={size * 0.7} viewBox="0 0 16 16" fill="none">
          <circle cx="8" cy="8" r="5" stroke="#1e293b" strokeWidth="1.9" />
          <path d="M5.6 8.2L7.4 10L10.6 6.2" stroke="#1e293b" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </span>
    );
  }

  if (id === "claude-code") {
    return (
      <span
        title={title}
        style={{
          ...baseStyle,
          background: "rgba(249, 115, 22, 0.16)",
          border: "1px solid rgba(249, 115, 22, 0.38)",
        }}
      >
        <svg width={size * 0.68} height={size * 0.68} viewBox="0 0 16 16" fill="none">
          <path
            d="M8 1.8V14.2M1.8 8H14.2M3.6 3.6L12.4 12.4M12.4 3.6L3.6 12.4"
            stroke="#fb923c"
            strokeWidth="1.8"
            strokeLinecap="round"
          />
        </svg>
      </span>
    );
  }

  if (id === "deepseek-harness") {
    return (
      <span
        title={title}
        style={{
          ...baseStyle,
          background: "rgba(99, 102, 241, 0.18)",
          border: "1px solid rgba(129, 140, 248, 0.38)",
        }}
      >
        <svg width={size * 0.7} height={size * 0.7} viewBox="0 0 16 16" fill="none">
          <path
            d="M3.5 3.5H7.6C10.5 3.5 12.5 5.4 12.5 8C12.5 10.6 10.5 12.5 7.6 12.5H3.5V3.5Z"
            stroke="#818cf8"
            strokeWidth="1.9"
            strokeLinejoin="round"
          />
          <circle cx="8" cy="8" r="1.4" fill="#a5b4fc" />
        </svg>
      </span>
    );
  }

  if (id === "cursor") {
    return (
      <span
        title={title}
        style={{
          ...baseStyle,
          background: "rgba(20, 184, 166, 0.16)",
          border: "1px solid rgba(45, 212, 191, 0.35)",
        }}
      >
        <svg width={size * 0.68} height={size * 0.68} viewBox="0 0 16 16" fill="none">
          <path d="M8 1.8L13.4 4.9V11.1L8 14.2L2.6 11.1V4.9L8 1.8Z" stroke="#2dd4bf" strokeWidth="1.5" />
          <path d="M8 5L10.8 10H5.2L8 5Z" fill="#2dd4bf" />
        </svg>
      </span>
    );
  }

  if (id === "opencode") {
    return (
      <span
        title={title}
        style={{
          ...baseStyle,
          background: "rgba(16, 185, 129, 0.16)",
          border: "1px solid rgba(52, 211, 153, 0.35)",
        }}
      >
        <svg width={size * 0.68} height={size * 0.68} viewBox="0 0 16 16" fill="none">
          <path d="M3 5L6.5 8L3 11M8.2 11H13" stroke="#34d399" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </span>
    );
  }

  if (id === "windsurf") {
    return (
      <span
        title={title}
        style={{
          ...baseStyle,
          background: "rgba(6, 182, 212, 0.16)",
          border: "1px solid rgba(34, 211, 238, 0.35)",
        }}
      >
        <svg width={size * 0.7} height={size * 0.7} viewBox="0 0 16 16" fill="none">
          <path d="M2.5 10.5C4.5 7 6.5 10.5 8.5 7C10.5 3.5 12 7 13.5 5.5" stroke="#22d3ee" strokeWidth="1.8" strokeLinecap="round" />
        </svg>
      </span>
    );
  }

  if (id === "copilot") {
    return (
      <span
        title={title}
        style={{
          ...baseStyle,
          background: "rgba(59, 130, 246, 0.16)",
          border: "1px solid rgba(96, 165, 250, 0.35)",
        }}
      >
        <svg width={size * 0.7} height={size * 0.7} viewBox="0 0 16 16" fill="none">
          <rect x="2.4" y="5.2" width="11.2" height="5.8" rx="2.9" stroke="#60a5fa" strokeWidth="1.6" />
          <circle cx="6" cy="8.1" r="1.1" fill="#60a5fa" />
          <circle cx="10" cy="8.1" r="1.1" fill="#60a5fa" />
        </svg>
      </span>
    );
  }

  const hue = hashHue(id);
  return (
    <span
      title={title}
      style={{
        ...baseStyle,
        background: `hsla(${hue}, 55%, 45%, 0.18)`,
        border: `1px solid hsla(${hue}, 60%, 60%, 0.36)`,
        color: `hsl(${hue}, 75%, 72%)`,
        fontSize: Math.max(8, Math.round(size * 0.48)),
        fontWeight: 700,
        lineHeight: 1,
      }}
    >
      {initials(title)}
    </span>
  );
}
