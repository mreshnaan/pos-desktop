import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import type { Content } from "pdfmake/interfaces";
import { businessContactLines, businessLogoOrPlaceholder, cashierLine, deriveAccentPalette, documentHeading, footerNoteBlock, taxBreakdownRow, templateAccent } from "./shared";

// Curved banner header matching "Blue Modern Creative Professional
// Company Invoice". Native color: deep blue.
export const template6: InvoiceTemplate = (sale, business, invoicing, cashierName, documentType) => {
  const accent = templateAccent(invoicing.accentColor, "#1e3a8a");
  const palette = deriveAccentPalette(accent);
  return {
    pageSize: "A4",
    pageMargins: [0, 0, 0, 50],
    content: [
      {
        canvas: [
          {
            type: "polyline",
            points: [
              { x: 0, y: 0 },
              { x: 595, y: 0 },
              { x: 595, y: 110 },
              { x: 300, y: 130 },
              { x: 0, y: 95 },
            ],
            closePath: true,
            color: accent,
          },
        ],
      },
      {
        absolutePosition: { x: 44, y: 34 },
        columns: [
          { ...(businessLogoOrPlaceholder(business, 32) as object), width: 32 } as Content,
          { text: documentHeading(documentType), fontSize: 30, bold: true, color: palette.onAccent, width: "*", margin: [12, 0, 0, 0] as [number, number, number, number] },
          { text: `NO: ${sale.invoiceNo}`, fontSize: 10, bold: true, color: palette.onAccent, alignment: "right" as const, width: "auto" },
          { text: "", width: 44 },
        ],
      },
      {
        columns: [
          [
            { text: "Bill To:", bold: true },
            { text: sale.customerName ?? "Walk-in customer" },
          ],
          [
            { text: "From:", bold: true, alignment: "right" as const },
            { text: business.name, alignment: "right" as const },
            ...businessContactLines(business, invoicing.showBusinessContact).map((c) => ({
              ...c,
              alignment: "right" as const,
            })),
          ],
        ],
        margin: [44, 30, 44, 0] as [number, number, number, number],
      },
      {
        margin: [44, 18, 44, 0] as [number, number, number, number],
        text: `Date: ${sale.date.slice(0, 10)}`,
      },
      {
        margin: [44, 18, 44, 0] as [number, number, number, number],
        table: {
          widths: ["*", 45, 75, 85],
          headerRows: 1,
          body: [
            [
              { text: "Description", bold: true, color: palette.onAccent, fillColor: accent },
              { text: "Qty", bold: true, color: palette.onAccent, fillColor: accent, alignment: "right" as const },
              { text: "Price", bold: true, color: palette.onAccent, fillColor: accent, alignment: "right" as const },
              { text: "Total", bold: true, color: palette.onAccent, fillColor: accent, alignment: "right" as const },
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
          hLineColor: () => "#dddddd",
        },
      },
      {
        margin: [44, 10, 44, 0] as [number, number, number, number],
        table: {
          widths: ["*", 90],
          body: [
            [
              { text: "Sub Total", bold: true, color: palette.onAccent, fillColor: accent, margin: [8, 6, 0, 6] as [number, number, number, number] },
              { text: formatMoney(sale.subtotalCents), bold: true, color: palette.onAccent, fillColor: accent, alignment: "right" as const, margin: [0, 6, 8, 6] as [number, number, number, number] },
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
        margin: [44, 20, 44, 0] as [number, number, number, number],
      })),
      {
        margin: [44, 24, 44, 0] as [number, number, number, number],
        columns: [
          footerNoteBlock(business, invoicing.showFooterNote),
          { text: "Thank You!", fontSize: 22, bold: true, color: accent, alignment: "right" as const },
        ],
      },
    ],
    defaultStyle: { fontSize: 10, font: "Garet" },
  };
};
