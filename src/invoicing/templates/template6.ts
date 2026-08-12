import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import type { Content } from "pdfmake/interfaces";
import { businessContactLines, businessLogoOrPlaceholder, cashierLine, deriveAccentPalette, documentHeading, footerNoteBlock, mixWithWhite, taxBreakdownRow, templateAccent } from "./shared";

// Curved banner header matching "Blue Modern Creative Professional
// Company Invoice" (native color: deep blue) and its red sibling in the
// same design project, "Red Modern Invoice Template" -- confirmed by
// wave.svg, the shared source both recolor via CSS variables. The
// reference's banner is two-tone (a lighter accent ribbon crossing the
// primary wave diagonally), its item table is fully bordered/gridded,
// and it adds a blank "Note:" line plus two signature underlines above
// the footer -- all three reproduced below.
export const template6: InvoiceTemplate = (sale, business, invoicing, cashierName, documentType) => {
  const accent = templateAccent(invoicing.accentColor, "#1e3a8a");
  const palette = deriveAccentPalette(accent);
  const rowLineColor = "#c9c9c9";
  const signatureLineColor = "#8b8b8b";
  return {
    pageSize: "A4",
    pageMargins: [0, 0, 0, 50],
    content: [
      {
        canvas: [
          // Back layer: the primary wave, dipping deepest at the left
          // edge per the reference (y up to ~202 at x=0, ~119 at x=595).
          {
            type: "polyline",
            points: [
              { x: 0, y: 0 },
              { x: 299, y: 0 },
              { x: 362, y: 0 },
              { x: 595, y: 0 },
              { x: 595, y: 119 },
              { x: 368, y: 149 },
              { x: 261, y: 144 },
              { x: 174, y: 139 },
              { x: 0, y: 202 },
            ],
            closePath: true,
            color: accent,
          },
          // Front layer: a lighter diagonal ribbon crossing the wave,
          // matching the reference's distinct (brighter) accent color.
          {
            type: "polyline",
            points: [
              { x: 299, y: 0 },
              { x: 362, y: 0 },
              { x: 330, y: 8 },
              { x: 178, y: 32 },
              { x: 60, y: 46 },
              { x: 15, y: 63 },
              { x: 0, y: 72 },
              { x: 0, y: 55 },
              { x: 59, y: 31 },
              { x: 156, y: 19 },
              { x: 279, y: 4 },
            ],
            closePath: true,
            color: mixWithWhite(accent, 0.3),
          },
        ],
      },
      {
        absolutePosition: { x: 44, y: 34 },
        columns: [
          { ...(businessLogoOrPlaceholder(business, 32) as object), width: 32 } as Content,
          { text: documentHeading(documentType), fontSize: 30, bold: true, color: palette.onAccent, width: "*", margin: [12, 0, 0, 0] as [number, number, number, number] },
          { text: `NO: ${sale.invoiceNo}`, fontSize: 12, bold: true, color: palette.onAccent, alignment: "right" as const, width: "auto" },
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
          widths: ["*", 45, 80, 80],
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
          hLineWidth: (i: number, node: { table: { body: unknown[] } }) => (i === 0 || i === node.table.body.length ? 1 : 0.5),
          vLineWidth: () => 0.5,
          hLineColor: () => rowLineColor,
          vLineColor: () => rowLineColor,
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
      {
        margin: [44, 18, 44, 0] as [number, number, number, number],
        columns: [
          { text: "Note:", bold: true, width: "auto" },
          {
            width: 150,
            margin: [8, 10, 0, 0] as [number, number, number, number],
            canvas: [{ type: "line", x1: 0, y1: 0, x2: 150, y2: 0, lineWidth: 1, lineColor: signatureLineColor }],
          },
        ],
      },
      {
        margin: [44, 14, 0, 0] as [number, number, number, number],
        canvas: [{ type: "line", x1: 0, y1: 0, x2: 160, y2: 0, lineWidth: 1, lineColor: signatureLineColor }],
      },
      {
        margin: [44, 14, 0, 0] as [number, number, number, number],
        canvas: [{ type: "line", x1: 0, y1: 0, x2: 160, y2: 0, lineWidth: 1, lineColor: signatureLineColor }],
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
