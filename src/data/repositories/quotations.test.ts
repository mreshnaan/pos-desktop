import { describe, expect, it, vi, beforeEach } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

import { nextQuoteNo, quotationsRepo } from "./quotations";

describe("nextQuoteNo", () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it("produces a distinct sequence from nextInvoiceNo's own key", () => {
    localStorage.setItem("novapos.deviceCode", "A");
    const first = nextQuoteNo("QUO");
    const second = nextQuoteNo("QUO");
    expect(first).not.toBe(second);
    expect(localStorage.getItem("novapos.deviceSeq")).toBeNull();
  });
});

describe("quotationsRepo.create", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    localStorage.clear();
  });

  it("throws when there are no lines", async () => {
    await expect(
      quotationsRepo.create({ lines: [], type: "retail", expiresAt: "2026-08-23", createdBy: "u1", prefix: "QUO" }),
    ).rejects.toThrow("Quote is empty");
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("computes totals and calls create_quotation with them", async () => {
    invokeMock.mockResolvedValue({
      id: "q1", quoteNo: "QUO-260809-X001", type: "retail", customerId: null, customerName: null,
      subtotalCents: 200, lineDiscountCents: 0, invoiceDiscountCents: 0, discountTotalCents: 0,
      taxRatePct: null, taxCents: 0, grandTotalCents: 200, status: "open", expiresAt: "2026-08-23",
      convertedSaleId: null, createdBy: "u1", date: "2026-08-09T00:00:00.000Z", lines: [],
    });

    const result = await quotationsRepo.create({
      lines: [{ productId: "p1", name: "Widget", qty: 2, unitPriceCents: 100 }],
      type: "retail",
      expiresAt: "2026-08-23",
      createdBy: "u1",
      prefix: "QUO",
    });

    expect(result).toEqual({ id: "q1", quoteNo: "QUO-260809-X001" });
    expect(invokeMock).toHaveBeenCalledWith(
      "create_quotation",
      expect.objectContaining({ input: expect.objectContaining({ subtotalCents: 200, grandTotalCents: 200 }) }),
    );
  });
});
