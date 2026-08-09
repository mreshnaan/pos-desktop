import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import { businessContactLines, businessLogoOrPlaceholder, cashierLine, deriveAccentPalette, documentHeading, footerNoteBlock, taxBreakdownRow, templateAccent } from "./shared";

// Matches "Red Modern Company Invoice": a two-tone (accent + dark)
// geometric triangle corner, Montserrat headings, PT Serif body/table
// text, Brittany-script "Thank You!" -- confirmed as the one template
// using three distinct font families. Native color: deep red.
export const template7: InvoiceTemplate = (sale, business, invoicing, cashierName, documentType) => {
  const accent = templateAccent(invoicing.accentColor, "#9c1c3c");
  const palette = deriveAccentPalette(accent);
  return {
    pageSize: "A4",
    pageMargins: [44, 110, 44, 50],
    content: [
      {
        absolutePosition: { x: 0, y: 0 },
        canvas: [
          {
            type: "polyline",
            points: [
              { x: 300, y: 0 },
              { x: 595, y: 0 },
              { x: 595, y: 140 },
            ],
            closePath: true,
            color: "#1a1a1a",
          },
          {
            type: "polyline",
            points: [
              { x: 380, y: 0 },
              { x: 595, y: 0 },
              { x: 595, y: 100 },
            ],
            closePath: true,
            color: accent,
          },
        ],
      },
      businessLogoOrPlaceholder(business, 32),
      { text: business.name, font: "Montserrat", bold: true, fontSize: 11, margin: [0, 8, 0, 6] as [number, number, number, number] },
      { text: documentHeading(documentType), font: "Montserrat", bold: true, fontSize: 30, color: accent, margin: [0, 0, 0, 18] as [number, number, number, number] },
      {
        columns: [
          [
            { text: "Bill To:", font: "Montserrat", bold: true },
            { text: sale.customerName ?? "Walk-in customer" },
          ],
          [
            { text: "From:", font: "Montserrat", bold: true, alignment: "right" as const },
            { text: business.name, alignment: "right" as const },
            ...businessContactLines(business, invoicing.showBusinessContact).map((c) => ({
              ...c,
              alignment: "right" as const,
            })),
          ],
        ],
        margin: [0, 0, 0, 16] as [number, number, number, number],
      },
      { text: `Date: ${sale.date.slice(0, 10)}   No: ${sale.invoiceNo}`, margin: [0, 0, 0, 16] as [number, number, number, number] },
      {
        table: {
          widths: ["*", 45, 75, 85],
          headerRows: 1,
          body: [
            [
              { text: "Description", font: "Montserrat", bold: true, color: palette.onAccent, fillColor: accent },
              { text: "Qty", font: "Montserrat", bold: true, color: palette.onAccent, fillColor: accent, alignment: "right" as const },
              { text: "Price", font: "Montserrat", bold: true, color: palette.onAccent, fillColor: accent, alignment: "right" as const },
              { text: "Total", font: "Montserrat", bold: true, color: palette.onAccent, fillColor: accent, alignment: "right" as const },
            ],
            ...sale.lines.map((l) => [
              l.name,
              { text: String(l.qty), alignment: "right" as const },
              { text: formatMoney(l.unitPriceCents), alignment: "right" as const },
              { text: formatMoney(lineTotal(l)), alignment: "right" as const },
            ]),
          ],
        },
        layout: {
          hLineWidth: () => 0.5,
          vLineWidth: () => 0,
          hLineColor: () => accent,
        },
      },
      {
        margin: [0, 10, 0, 0] as [number, number, number, number],
        table: {
          widths: ["*", 90],
          body: [
            [
              { text: "Sub Total", bold: true, color: "#ffffff", fillColor: "#1a1a1a", margin: [8, 6, 0, 6] as [number, number, number, number] },
              { text: formatMoney(sale.subtotalCents), bold: true, color: "#ffffff", fillColor: "#1a1a1a", alignment: "right" as const, margin: [0, 6, 8, 6] as [number, number, number, number] },
            ],
            ...taxBreakdownRow(sale, invoicing.showTaxBreakdown),
            [
              { text: "Total", bold: true },
              { text: formatMoney(sale.grandTotalCents), bold: true, alignment: "right" as const },
            ],
          ],
        },
        layout: { hLineWidth: () => 0, vLineWidth: () => 0 },
      },
      ...cashierLine(cashierName, invoicing.showCashierName).map((l) => ({
        ...l,
        margin: [0, 20, 0, 0] as [number, number, number, number],
      })),
      {
        margin: [0, 26, 0, 0] as [number, number, number, number],
        columns: [
          footerNoteBlock(business, invoicing.showFooterNote),
          { text: "Thank You!", font: "Brittany", fontSize: 32, color: "#1a1a1a", alignment: "right" as const },
        ],
      },
    ],
    defaultStyle: { fontSize: 10, font: "Serif" },
  };
};
