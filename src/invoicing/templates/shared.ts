import type { Style, Content, ContentText, TableCell } from "pdfmake/interfaces";
import type { BusinessSettings, InvoicingSettings, QuotationDoc } from "@/data/schemas";
import { DEFAULT_INVOICING } from "@/data/schemas";
import { formatMoney } from "@/domain/money";
import type { PrintableSale } from "./types";

export function documentWord(documentType: "invoice" | "quotation"): "Invoice" | "Quotation" {
  return documentType === "quotation" ? "Quotation" : "Invoice";
}

export function documentHeading(documentType: "invoice" | "quotation", spaced = false): string {
  const word = documentType === "quotation" ? "QUOTATION" : "INVOICE";
  return spaced ? word.split("").join(" ") : word;
}

export function pdfFontName(fontFamily: InvoicingSettings["fontFamily"]): string {
  return fontFamily === "serif" ? "Serif" : "Roboto";
}

// invoicingSettingsSchema (src/data/schemas.ts) validates accentColor with
// /^#[0-9a-fA-F]{6}$/, so every caller is guaranteed a 6-digit hex string --
// no need to handle 3-digit shorthand or named CSS colors here.
function hexToRgb(hex: string): { r: number; g: number; b: number } {
  const n = parseInt(hex.slice(1), 16);
  return { r: (n >> 16) & 255, g: (n >> 8) & 255, b: n & 255 };
}

function toHex2(n: number): string {
  return Math.max(0, Math.min(255, Math.round(n)))
    .toString(16)
    .padStart(2, "0");
}

// Blends a hex color toward white by `amount` (0-1) -- shared by
// deriveAccentPalette's tint below and by templates that need a second,
// differently-weighted tint of the same accent (e.g. template4's two-tone
// wave footer).
export function mixWithWhite(hex: string, amount: number): string {
  const { r, g, b } = hexToRgb(hex);
  const mix = (c: number) => c + (255 - c) * amount;
  return `#${toHex2(mix(r))}${toHex2(mix(g))}${toHex2(mix(b))}`;
}

// Derives a coordinated palette from the single admin-picked accent color,
// rather than every template reusing the raw accent hex directly as a fill
// AND a text color (which breaks readability for light accent picks, e.g.
// white text on a pale-yellow fill) -- one color in, a readable theme out.
export interface AccentPalette {
  // A light tint of the accent for table zebra-striping / soft fills --
  // mixed 88% toward white, so it stays subtle regardless of how saturated
  // the picked accent is.
  tint: string;
  // Black or white, whichever contrasts better against a solid `accent`
  // fill -- perceived-brightness luminance (ITU-R BT.601 coefficients,
  // 0.299/0.587/0.114, not WCAG's 0.2126/0.7152/0.0722 formula), close
  // enough for choosing between two fixed text colors, not for precise
  // WCAG contrast-ratio compliance.
  onAccent: string;
}

export function deriveAccentPalette(accentColor: string): AccentPalette {
  const { r, g, b } = hexToRgb(accentColor);
  const luminance = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
  return {
    tint: mixWithWhite(accentColor, 0.88),
    onAccent: luminance > 0.6 ? "#1a1a1a" : "#ffffff",
  };
}

// Each template has a native color matching its reference design -- stays
// the default until the admin picks a different Theme swatch ("Default" IS
// DEFAULT_INVOICING.accentColor, see TEMPLATE_THEME_PRESETS in InvoicingTab.tsx).
export function templateAccent(currentAccentColor: string, nativeColor: string): string {
  return currentAccentColor === DEFAULT_INVOICING.accentColor ? nativeColor : currentAccentColor;
}

// Real logo when set; otherwise a vector placeholder box (no binary asset
// needed) so templates 4-9 never render blank space where a logo goes.
// Switches to the real logo automatically once the user uploads one.
export function businessLogoOrPlaceholder(
  business: BusinessSettings,
  size: number,
  align: "left" | "center" | "right" = "left",
): Content {
  // Fixed-width column so both the real logo and the placeholder's "LOGO"
  // caption position the same way. A columns node ignores `alignment`, so
  // positioning within a wider container uses "*"-width spacer columns.
  const box = business.logoDataUrl
    ? { width: size, image: business.logoDataUrl }
    : {
        width: size,
        stack: [
          { canvas: [{ type: "rect", x: 0, y: 0, w: size, h: size, r: 4, color: "#e5e5e5" }] },
          {
            text: "LOGO",
            fontSize: size / 5,
            color: "#999999",
            alignment: "center" as const,
            relativePosition: { x: 0, y: -(size / 2 + size / 10) },
          },
        ],
      };
  const spacer = { width: "*" as const, text: "" };
  const columns = align === "center" ? [spacer, box, spacer] : align === "right" ? [spacer, box] : [box];
  return { columns } as Content;
}

export function accentHeading(color: string, fontSize: number): Style {
  return { fontSize, bold: true, color };
}

// ContentText[] (not the wider Content[]) so a caller can object-spread each
// element (e.g. to add alignment) without a `Spread types may only be
// created from object types` error -- Content's union includes primitives
// like plain strings, which aren't spreadable.
export function businessContactLines(business: BusinessSettings, show: boolean): ContentText[] {
  if (!show) return [];
  return [{ text: business.address ?? "" }, { text: business.phone ?? "" }];
}

// "" (not {}) for the hidden case -- pdfmake's Content union requires every
// object variant to carry its own discriminant field (e.g. ContentText's
// `text` is required, not optional), so a bare {} doesn't type-check. An
// empty string is a valid Content value and renders as nothing.
export function footerNoteBlock(business: BusinessSettings, show: boolean): Content {
  if (!show) return "";
  return {
    text: business.footerNote ?? "Thank you for your business!",
    margin: [0, 30, 0, 0],
    italics: true,
    alignment: "center" as const,
  };
}

export function taxBreakdownRow(sale: PrintableSale, show: boolean): TableCell[][] {
  if (!show || sale.taxCents <= 0) return [];
  return [
    [
      `Tax ${sale.taxRatePct ?? 0}%`,
      { text: formatMoney(sale.taxCents), alignment: "right" as const },
    ],
  ];
}

// ContentText[] (not the wider Content[]) for the same reason as
// businessContactLines above -- lets a caller object-spread each element.
export function cashierLine(cashierName: string | undefined, show: boolean): ContentText[] {
  if (!show || !cashierName) return [];
  return [{ text: `Cashier: ${cashierName}` }];
}

// A quotation carries no cost/profit data (see QuotationLineInput in
// quotations.ts), so its lines are SaleLine minus unitCostCents -- filled
// with 0 here the same way quotationsRepo.create does, since no template
// ever reads unitCostCents for rendering.
export function quotationToPrintable(quote: QuotationDoc): PrintableSale {
  return {
    invoiceNo: quote.quoteNo,
    type: quote.type,
    customerName: quote.customerName,
    lines: quote.lines.map((l) => ({ ...l, unitCostCents: 0 })),
    subtotalCents: quote.subtotalCents,
    discountTotalCents: quote.discountTotalCents,
    taxRatePct: quote.taxRatePct,
    taxCents: quote.taxCents,
    grandTotalCents: quote.grandTotalCents,
    date: quote.date,
  };
}
