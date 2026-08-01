import { describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { createSyncOrchestrator } from "./syncOrchestrator";

describe("createSyncOrchestrator", () => {
  it("start() triggers an immediate drain_and_push and pull_and_apply", async () => {
    invokeMock.mockResolvedValue(0);
    const orchestrator = createSyncOrchestrator();

    orchestrator.start();
    await Promise.resolve();
    await Promise.resolve();

    expect(invokeMock).toHaveBeenCalledWith("drain_and_push");
    expect(invokeMock).toHaveBeenCalledWith("pull_and_apply");
    orchestrator.stop();
  });

  it("stop() prevents further invoke calls from the timer", async () => {
    vi.useFakeTimers();
    invokeMock.mockResolvedValue(0);
    const orchestrator = createSyncOrchestrator();

    orchestrator.start();
    // Let the immediate start()-triggered call (not the interval) fully
    // settle before stopping, so the assertion below only covers calls
    // that would have come from the timer.
    await vi.advanceTimersByTimeAsync(0);
    orchestrator.stop();
    invokeMock.mockClear();
    await vi.advanceTimersByTimeAsync(60_000);

    expect(invokeMock).not.toHaveBeenCalled();
    vi.useRealTimers();
  });
});
