import { describe, expect, it } from "vitest";
import {
  pdfFontName,
  accentHeading,
  businessContactLines,
  footerNoteBlock,
  taxBreakdownRow,
  cashierLine,
  deriveAccentPalette,
  templateAccent,
  businessLogoOrPlaceholder,
} from "./shared";
import type { BusinessSettings, SaleDoc } from "@/data/schemas";
import { DEFAULT_INVOICING } from "@/data/schemas";

const business: BusinessSettings = { name: "Nova Mart", address: "123 Main St", phone: "0771234567" };

const sale: SaleDoc = {
  invoiceNo: "INV-260720-A001",
  type: "retail",
  lines: [],
  subtotalCents: 100000,
  lineDiscountCents: 0,
  invoiceDiscountCents: 0,
  discountTotalCents: 0,
  taxRatePct: 10,
  taxCents: 10000,
  grandTotalCents: 110000,
  currency: "LKR",
  paidCents: 110000,
  balanceCents: 0,
  paymentMethod: "cash",
  status: "paid",
  cashierUid: "u",
  date: "2026-07-20T10:00:00.000Z",
};

describe("pdfFontName", () => {
  it("maps sans to Roboto and serif to Serif", () => {
    expect(pdfFontName("sans")).toBe("Roboto");
    expect(pdfFontName("serif")).toBe("Serif");
  });
});

describe("accentHeading", () => {
  it("includes the given color and font size", () => {
    const style = accentHeading("#ff5500", 20);
    expect(style.color).toBe("#ff5500");
    expect(style.fontSize).toBe(20);
  });
});

describe("businessContactLines", () => {
  it("returns address/phone lines when shown", () => {
    const lines = businessContactLines(business, true);
    expect(JSON.stringify(lines)).toContain("123 Main St");
    expect(JSON.stringify(lines)).toContain("0771234567");
  });
  it("returns an empty array when hidden", () => {
    expect(businessContactLines(business, false)).toEqual([]);
  });
});

describe("footerNoteBlock", () => {
  it("returns a text block with the footer note when shown", () => {
    const block = footerNoteBlock({ ...business, footerNote: "Custom note" }, true);
    expect(JSON.stringify(block)).toContain("Custom note");
  });
  it("returns an empty string when hidden", () => {
    expect(footerNoteBlock(business, false)).toBe("");
  });
});

describe("taxBreakdownRow", () => {
  it("returns a tax row when shown and tax is present", () => {
    const rows = taxBreakdownRow(sale, true);
    expect(rows.length).toBe(1);
  });
  it("returns an empty array when hidden even if tax is present", () => {
    expect(taxBreakdownRow(sale, false)).toEqual([]);
  });
  it("returns an empty array when shown but there's no tax", () => {
    expect(taxBreakdownRow({ ...sale, taxCents: 0 }, true)).toEqual([]);
  });
});

describe("cashierLine", () => {
  it("returns a line with the cashier name when shown and provided", () => {
    const line = cashierLine("Jane Cashier", true);
    expect(JSON.stringify(line)).toContain("Jane Cashier");
  });
  it("returns an empty array when hidden", () => {
    expect(cashierLine("Jane Cashier", false)).toEqual([]);
  });
  it("returns an empty array when shown but no name is available", () => {
    expect(cashierLine(undefined, true)).toEqual([]);
  });
});

describe("deriveAccentPalette", () => {
  it("picks white text on a dark accent", () => {
    const palette = deriveAccentPalette("#1f3a93");
    expect(palette.onAccent).toBe("#ffffff");
  });

  it("picks dark text on a light accent", () => {
    const palette = deriveAccentPalette("#f5f0c0");
    expect(palette.onAccent).toBe("#1a1a1a");
  });

  it("derives a tint whose every channel is lighter than the accent's corresponding channel", () => {
    const accent = "#1f3a93";
    const palette = deriveAccentPalette(accent);
    expect(palette.tint).toMatch(/^#[0-9a-f]{6}$/);
    for (let i = 0; i < 3; i++) {
      const accentChannel = parseInt(accent.slice(1 + i * 2, 3 + i * 2), 16);
      const tintChannel = parseInt(palette.tint.slice(1 + i * 2, 3 + i * 2), 16);
      expect(tintChannel).toBeGreaterThan(accentChannel);
    }
  });

  it("keeps black accents readable (white text) instead of the pure-black edge case flipping the formula", () => {
    const palette = deriveAccentPalette("#000000");
    expect(palette.onAccent).toBe("#ffffff");
  });
});

describe("templateAccent", () => {
  it("returns the template's native color when accentColor is still the untouched default", () => {
    expect(templateAccent(DEFAULT_INVOICING.accentColor, "#1e3a8a")).toBe("#1e3a8a");
  });

  it("returns the admin's picked color once it differs from the default", () => {
    expect(templateAccent("#ff5500", "#1e3a8a")).toBe("#ff5500");
  });
});

describe("businessLogoOrPlaceholder", () => {
  it("renders the real logo image when logoDataUrl is set", () => {
    const withLogo = { ...business, logoDataUrl: "data:image/png;base64,FAKE" };
    const node = businessLogoOrPlaceholder(withLogo, 40);
    expect(JSON.stringify(node)).toContain("FAKE");
  });

  it("renders a placeholder box (not a real image) when no logo is set", () => {
    const node = businessLogoOrPlaceholder(business, 40);
    const json = JSON.stringify(node);
    expect(json).not.toContain('"image"');
    expect(json).toContain("LOGO");
  });

  // Regression: `align` was once applied to the placeholder box only, so a
  // real logo silently ignored it and rendered flush-left regardless of the
  // caller's requested alignment -- both branches must wrap in the same
  // number of spacer columns for a given align.
  it.each([
    ["left", 1],
    ["center", 3],
    ["right", 2],
  ] as const)("wraps both the logo and the placeholder in %s alignment identically", (align, columnCount) => {
    const withLogo = { ...business, logoDataUrl: "data:image/png;base64,FAKE" };
    const logoNode = businessLogoOrPlaceholder(withLogo, 40, align) as { columns: unknown[] };
    const placeholderNode = businessLogoOrPlaceholder(business, 40, align) as { columns: unknown[] };
    expect(logoNode.columns).toHaveLength(columnCount);
    expect(placeholderNode.columns).toHaveLength(columnCount);
  });
});
