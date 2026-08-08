import { describe, expect, it, vi, beforeEach } from "vitest";
import { toast } from "sonner";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

const getBufferMock = vi.fn();
vi.mock("pdfmake/build/pdfmake", () => ({
  default: {
    createPdf: () => ({ getBuffer: getBufferMock }),
    addVirtualFileSystem: vi.fn(),
    addFonts: vi.fn(),
  },
}));
vi.mock("pdfmake/build/vfs_fonts", () => ({ default: {} }));

import { downloadInvoicePdf } from "./printService";
import { DEFAULT_INVOICING } from "@/data/schemas";

const SALE = {
  invoiceNo: "INV-260808-A001",
  type: "retail" as const,
  lines: [],
  subtotalCents: 0,
  lineDiscountCents: 0,
  invoiceDiscountCents: 0,
  discountTotalCents: 0,
  taxCents: 0,
  grandTotalCents: 0,
  currency: "LKR" as const,
  paidCents: 0,
  balanceCents: 0,
  paymentMethod: "cash" as const,
  status: "paid" as const,
  cashierUid: "u1",
  date: "2026-08-08T00:00:00.000Z",
};

describe("downloadInvoicePdf", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    getBufferMock.mockReset();
    vi.mocked(toast.success).mockReset();
    vi.mocked(toast.error).mockReset();
  });

  it("gets the PDF bytes from pdfmake and saves them via the native command", async () => {
    getBufferMock.mockResolvedValue(new Uint8Array([1, 2, 3]));
    invokeMock.mockResolvedValue("C:\\Users\\test\\Downloads\\INV-260808-A001.pdf");

    await downloadInvoicePdf(SALE, { name: "My Shop" }, DEFAULT_INVOICING, "Cashier One");

    expect(invokeMock).toHaveBeenCalledWith("save_bytes_to_downloads", {
      bytes: [1, 2, 3],
      filename: "INV-260808-A001.pdf",
    });
    expect(toast.success).toHaveBeenCalledWith("Saved C:\\Users\\test\\Downloads\\INV-260808-A001.pdf");
  });

  it("shows an error toast when the save fails", async () => {
    getBufferMock.mockResolvedValue(new Uint8Array([1]));
    invokeMock.mockRejectedValue(new Error("disk full"));

    await downloadInvoicePdf(SALE, { name: "My Shop" }, DEFAULT_INVOICING, "Cashier One");

    expect(toast.error).toHaveBeenCalledWith("Failed to save invoice PDF: disk full");
  });
});
