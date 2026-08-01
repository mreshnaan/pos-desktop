import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { ledgerRepo } from "./ledger";

describe("ledgerRepo (Tauri-backed)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("listForCustomer calls list_ledger_for_customer and maps the response", async () => {
    invokeMock.mockResolvedValue([
      [{ id: "l1", customerId: "c1", kind: "payment", refId: "p1", label: "Payment (cash)", amountCents: -1500, date: "2026-01-01T00:00:00Z" }],
      "next-cursor",
    ]);

    const page = await ledgerRepo.listForCustomer("c1", undefined, 25);

    expect(invokeMock).toHaveBeenCalledWith("list_ledger_for_customer", {
      customerId: "c1", after: undefined, pageSize: 25,
    });
    expect(page.rows[0].label).toBe("Payment (cash)");
    expect(page.cursor).toBe("next-cursor");
  });
});
