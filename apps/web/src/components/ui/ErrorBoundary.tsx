/** Route-level error boundary — renders a terminal-style fallback and a retry. */
import { Component, type ReactNode } from "react";

type Props = { children: ReactNode; resetKey?: string };
type State = { error: Error | null };

export class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidUpdate(prev: Props) {
    if (prev.resetKey !== this.props.resetKey && this.state.error) {
      this.setState({ error: null });
    }
  }

  render() {
    if (this.state.error) {
      return (
        <div role="alert" className="m-3 rounded-[var(--radius-terminal)] border border-[var(--color-red)] bg-[var(--color-surface)] p-4 font-mono">
          <div className="text-[var(--color-red)]">PANEL FAULT</div>
          <p className="my-2 text-[var(--color-text-muted)]">{this.state.error.message}</p>
          <button
            type="button"
            onClick={() => this.setState({ error: null })}
            className="min-h-[44px] border border-[var(--color-cyan)] px-3 text-[var(--color-cyan)]"
          >
            RETRY
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}
