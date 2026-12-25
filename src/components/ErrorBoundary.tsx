import { Component, ErrorInfo, ReactNode } from "react";
import { Warning, ArrowClockwise, Copy } from "@phosphor-icons/react";

interface Props {
  children: ReactNode;
}

interface State {
  error: Error | null;
}

export class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("Agent Hub UI Error:", error, info);
  }

  render() {
    if (!this.state.error) return this.props.children;
    const message = this.state.error.message || "Unexpected UI error";
    return (
      <div className="flex h-full w-full flex-col items-center justify-center gap-4 p-8 text-center">
        <Warning size={40} weight="duotone" style={{ color: "var(--danger)" }} />
        <div className="max-w-lg space-y-1">
          <h2 className="text-base font-semibold">界面遇到了一个错误</h2>
          <p className="break-words text-sm" style={{ color: "var(--text-muted)" }}>
            {message}
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            className="btn btn-primary"
            onClick={() => {
              this.setState({ error: null });
              window.location.reload();
            }}
          >
            <ArrowClockwise size={15} /> 重新加载
          </button>
          <button
            className="btn"
            onClick={() => navigator.clipboard?.writeText(`${message}\n${this.state.error?.stack ?? ""}`)}
          >
            <Copy size={15} /> 复制错误信息
          </button>
        </div>
      </div>
    );
  }
}
