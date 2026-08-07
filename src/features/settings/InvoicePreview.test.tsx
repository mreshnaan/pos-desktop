import { describe, it, expect, vi } from "vitest";
import { render, waitFor } from "@testing-library/react";
import { InvoicePreview } from "./InvoicePreview";
import { DEFAULT_INVOICING } from "@/data/schemas";

vi.mock("pdfmake/build/pdfmake", () => ({
  default: {
    createPdf: () => ({
      getDataUrl: () => Promise.resolve("data:application/pdf;base64,FAKE"),
    }),
    addVirtualFileSystem: vi.fn(),
    addFonts: vi.fn(),
  },
}));
vi.mock("pdfmake/build/vfs_fonts", () => ({ default: {} }));

describe("InvoicePreview", () => {
  it("renders an iframe with the generated PDF data URL", async () => {
    const { container } = render(
      <InvoicePreview invoicing={DEFAULT_INVOICING} business={{ name: "Nova Mart" }} />,
    );
    await waitFor(() => {
      const iframe = container.querySelector("iframe");
      expect(iframe?.getAttribute("src")).toBe("data:application/pdf;base64,FAKE");
    });
  });

  it("shows an unavailable message if PDF generation throws", async () => {
    const pdfMake = (await import("pdfmake/build/pdfmake")).default as any;
    pdfMake.createPdf = () => {
      throw new Error("boom");
    };
    const { findByText } = render(
      <InvoicePreview invoicing={DEFAULT_INVOICING} business={{ name: "Nova Mart" }} />,
    );
    expect(await findByText(/preview unavailable/i)).toBeInTheDocument();
  });
});
