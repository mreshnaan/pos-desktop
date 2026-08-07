import type { Style, Content, ContentText, TableCell } from "pdfmake/interfaces";
import type { BusinessSettings, InvoicingSettings, SaleDoc } from "@/data/schemas";
import { formatMoney } from "@/domain/money";

export function pdfFontName(fontFamily: InvoicingSettings["fontFamily"]): string {
  return fontFamily === "serif" ? "Serif" : "Roboto";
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

export function taxBreakdownRow(sale: SaleDoc, show: boolean): TableCell[][] {
  if (!show || sale.taxCents <= 0) return [];
  return [
    [
      `Tax ${sale.taxRatePct ?? 0}%`,
      { text: formatMoney(sale.taxCents), alignment: "right" as const },
    ],
  ];
}

export function cashierLine(cashierName: string | undefined, show: boolean): Content[] {
  if (!show || !cashierName) return [];
  return [{ text: `Cashier: ${cashierName}` }];
}
