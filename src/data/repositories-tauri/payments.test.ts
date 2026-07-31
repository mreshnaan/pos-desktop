import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { paymentsRepo } from "./payments";

describe("paymentsRepo (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("receive() calls receive_payment with the same fields the feature UI passes", async () => {
    invokeMock.mockResolvedValue(undefined);

    await paymentsRepo.receive({ customerId: "c1", amountCents: 1500, method: "card", by: "user-1" });

    expect(invokeMock).toHaveBeenCalledWith("receive_payment", {
      customerId: "c1", amountCents: 1500, method: "card", receivedBy: "user-1",
    });
  });
});
