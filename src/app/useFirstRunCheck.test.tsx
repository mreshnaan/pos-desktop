import { describe, it, expect, vi, beforeEach } from "vitest";
import { renderHook, waitFor } from "@testing-library/react";
import { useFirstRunCheck } from "./App";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

const getStatusMock = vi.fn();
vi.mock("@/data/repositories/remoteConfig", () => ({
  remoteConfigRepo: { getStatus: () => getStatusMock() },
}));

describe("useFirstRunCheck", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    getStatusMock.mockReset();
  });

  it("needed when there are no local users and no remote configured", async () => {
    invokeMock.mockResolvedValue(false);
    getStatusMock.mockResolvedValue({ configured: false, connected: false });

    const { result } = renderHook(() => useFirstRunCheck());

    await waitFor(() => expect(result.current).toBe("needed"));
  });

  it("not-needed when local users already exist", async () => {
    invokeMock.mockResolvedValue(true);
    getStatusMock.mockResolvedValue({ configured: false, connected: false });

    const { result } = renderHook(() => useFirstRunCheck());

    await waitFor(() => expect(result.current).toBe("not-needed"));
  });

  it("not-needed when a remote is configured, even with no local users yet", async () => {
    invokeMock.mockResolvedValue(false);
    getStatusMock.mockResolvedValue({ configured: true, connected: true });

    const { result } = renderHook(() => useFirstRunCheck());

    await waitFor(() => expect(result.current).toBe("not-needed"));
  });

  it("not-needed when both local users and a configured remote exist", async () => {
    invokeMock.mockResolvedValue(true);
    getStatusMock.mockResolvedValue({ configured: true, connected: true });

    const { result } = renderHook(() => useFirstRunCheck());

    await waitFor(() => expect(result.current).toBe("not-needed"));
  });

  it("fails open to not-needed if has_any_local_users rejects", async () => {
    invokeMock.mockRejectedValue(new Error("ipc error"));
    getStatusMock.mockResolvedValue({ configured: false, connected: false });

    const { result } = renderHook(() => useFirstRunCheck());

    await waitFor(() => expect(result.current).toBe("not-needed"));
  });

  it("fails open to not-needed if getStatus rejects", async () => {
    invokeMock.mockResolvedValue(false);
    getStatusMock.mockRejectedValue(new Error("ipc error"));

    const { result } = renderHook(() => useFirstRunCheck());

    await waitFor(() => expect(result.current).toBe("not-needed"));
  });
});
