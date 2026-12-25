interface Props {
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  label?: string;
}

export function Switch({ checked, onChange, disabled = false, label }: Props) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className="relative inline-flex h-[20px] w-[34px] shrink-0 items-center rounded-full border-0 p-[2px] transition-colors"
      style={{
        background: checked ? "var(--accent-strong)" : "var(--switch-off)",
        cursor: disabled ? "not-allowed" : "pointer",
        opacity: disabled ? 0.5 : 1,
      }}
    >
      <span
        className="block h-4 w-4 rounded-full bg-white shadow transition-transform"
        style={{
          transform: checked ? "translateX(14px)" : "translateX(0px)",
        }}
      />
    </button>
  );
}
