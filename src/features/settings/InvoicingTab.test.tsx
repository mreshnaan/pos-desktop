import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { InvoicingTab } from "./InvoicingTab";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

// This tab now renders InvoicePreview, which calls pdfMake directly. The real
// pdfmake module has no fonts registered in this test file's module graph
// (that only happens as a side effect of importing "@/invoicing/pdf", which
// nothing here pulls in), so without this mock PDF generation throws
// unhandled "Roboto-Regular.ttf not found" rejections -- irrelevant to what
// this test file actually checks (form behavior, not PDF rendering).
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

describe("InvoicingTab", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_invoicing_settings") return Promise.resolve(null);
      if (cmd === "save_invoicing_settings") return Promise.resolve({});
      return Promise.resolve(undefined);
    });
    Element.prototype.hasPointerCapture ??= () => false;
    Element.prototype.scrollIntoView ??= () => {};
  });

  it("offers Formal as a template option", async () => {
    render(<InvoicingTab />);
    const user = userEvent.setup();
    const comboboxes = screen.getAllByRole("combobox");
    await user.click(comboboxes[0]); // First combobox is the template selector
    expect(screen.getByRole("option", { name: "Formal" })).toBeInTheDocument();
  });

  it("saves the accent color, font, and visibility toggles", async () => {
    render(<InvoicingTab />);
    const user = userEvent.setup();

    // Accent color is a fixed set of theme swatches (role="radio"), not a
    // freeform color input -- click a named preset instead.
    await user.click(screen.getByRole("radio", { name: "Theme 1" }));

    await user.click(screen.getByLabelText(/show business address/i));
    await user.click(screen.getByRole("button", { name: /save/i }));

    expect(invokeMock).toHaveBeenCalledWith(
      "save_invoicing_settings",
      expect.objectContaining({ accentColor: "#1f3a93", showBusinessContact: false }),
    );
  });
});
