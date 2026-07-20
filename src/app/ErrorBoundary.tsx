import { Component, type ReactNode } from "react";

export class ErrorBoundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  state = { error: null as Error | null };
  static getDerivedStateFromError(error: Error) {
    return { error };
  }
  render() {
    if (this.state.error) {
      return (
        <div className="p-8">
          <h1 className="text-xl font-bold text-red-600">Something went wrong</h1>
          <p className="mt-2 text-sm text-gray-600">{String(this.state.error)}</p>
          <button
            className="mt-4 rounded bg-gray-900 px-4 py-2 text-white"
            onClick={() => {
              this.setState({ error: null });
              location.assign("/");
            }}
          >
            Back to Dashboard
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}
