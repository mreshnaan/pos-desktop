import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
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

  it("offers all 9 numbered templates as options", async () => {
    render(<InvoicingTab />);
    const user = userEvent.setup();
    const comboboxes = screen.getAllByRole("combobox");
    await user.click(comboboxes[0]); // First combobox is the template selector
    for (let n = 1; n <= 9; n++) {
      expect(screen.getByRole("option", { name: `Invoice Template ${n}` })).toBeInTheDocument();
    }
  });

  it("saves the accent color, font, and visibility toggles", async () => {
    render(<InvoicingTab />);
    const user = userEvent.setup();

    // Accent color is a fixed set of theme swatches (role="radio"), not a
    // freeform color input -- click a named preset instead.
    await user.click(screen.getByRole("radio", { name: "Navy" }));

    await user.click(screen.getByLabelText(/show business address/i));
    await user.click(screen.getByRole("button", { name: /save/i }));

    expect(invokeMock).toHaveBeenCalledWith(
      "save_invoicing_settings",
      expect.objectContaining({ accentColor: "#1f3a93", showBusinessContact: false }),
    );
  });

  it("resets the accent color back to Default when the template is changed", async () => {
    render(<InvoicingTab />);
    const user = userEvent.setup();

    await user.click(screen.getByRole("radio", { name: "Navy" }));
    expect(screen.getByRole("radio", { name: "Navy" })).toHaveAttribute("aria-checked", "true");

    const comboboxes = screen.getAllByRole("combobox");
    await user.click(comboboxes[0]);
    await user.click(screen.getByRole("option", { name: "Invoice Template 4" }));

    expect(screen.getByRole("radio", { name: "Default" })).toHaveAttribute("aria-checked", "true");
  });

  it("persists the quote prefix and validity fields", async () => {
    const user = userEvent.setup();
    render(<InvoicingTab />);

    const quotePrefixInput = await screen.findByLabelText("Quotation number prefix");
    await user.clear(quotePrefixInput);
    await user.type(quotePrefixInput, "EST");

    const validityInput = screen.getByLabelText("Quote validity (days)");
    await user.clear(validityInput);
    await user.type(validityInput, "30");

    await user.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "save_invoicing_settings",
        expect.objectContaining({ quotePrefix: "EST", quoteValidityDays: 30 }),
      );
    });
  });
});
