import type { Content } from "pdfmake/interfaces";
import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import { businessContactLines, businessLogoOrPlaceholder, cashierLine, documentHeading, documentWord, footerNoteBlock, taxBreakdownRow, templateAccent } from "./shared";

// Ultra-minimal circular monogram, matching the "Black and White Simple
// Minimalist Invoice A4" reference (hand-drawn circle simplified to a
// plain vector circle). Native color: near-black.
export const template5: InvoiceTemplate = (sale, business, invoicing, cashierName, documentType) => {
  const accent = templateAccent(invoicing.accentColor, "#1a1a1a");
  // Lowercase + trailing period, matching the reference's cursive "m."
  // monogram (rendered in the Brittany script font below).
  const initial = `${business.name.trim().charAt(0).toLowerCase() || "?"}.`;
  return {
    pageSize: "A4",
    pageMargins: [50, 50, 50, 50],
    content: [
      {
        // Content includes non-spreadable primitives; the logo/placeholder
        // is always an object at runtime, so the cast is safe.
        ...(businessLogoOrPlaceholder(business, 40) as object),
        margin: [0, 0, 0, 10] as [number, number, number, number],
      } as Content,
      {
        columns: [
          { text: documentHeading(documentType, true), fontSize: 30, bold: true, width: "*" },
          {
            width: 90,
            stack: [
              {
                canvas: [
                  { type: "ellipse", x: 40, y: 40, r1: 38, r2: 38, lineColor: accent, lineWidth: 1.5 },
                ],
              },
              {
                text: initial,
                font: "Brittany",
                fontSize: 26,
                alignment: "center" as const,
                relativePosition: { x: 0, y: -68 },
              },
              {
                text: business.name,
                fontSize: 6.5,
                bold: true,
                alignment: "center" as const,
                relativePosition: { x: 0, y: -8 },
              },
            ],
          },
        ],
        margin: [0, 0, 0, 40] as [number, number, number, number],
      },
      {
        columns: [
          [
            { text: "ISSUED TO:", fontSize: 8.5, bold: true },
            { text: sale.customerName ?? "Walk-in customer", margin: [0, 4, 0, 0] as [number, number, number, number] },
            ...businessContactLines(business, invoicing.showBusinessContact),
          ],
          [
            {
              columns: [
                { text: `${documentWord(documentType).toUpperCase()} NO:`, fontSize: 9, alignment: "right" as const, width: "*" },
                { text: sale.invoiceNo, fontSize: 9, bold: true, alignment: "right" as const, width: "auto" },
              ],
            },
            {
              columns: [
                { text: "DATE:", fontSize: 9, alignment: "right" as const, width: "*" },
                { text: sale.date.slice(0, 10), fontSize: 9, alignment: "right" as const, width: "auto" },
              ],
            },
          ],
        ],
        margin: [0, 0, 0, 30] as [number, number, number, number],
      },
      {
        table: {
          widths: ["*", 70, 45, 80],
          headerRows: 1,
          body: [
            [
              { text: "DESCRIPTION", fontSize: 8.5, bold: true },
              { text: "RATE", fontSize: 8.5, bold: true, alignment: "right" as const },
              { text: "QTY", fontSize: 8.5, bold: true, alignment: "right" as const },
              { text: "TOTAL", fontSize: 8.5, bold: true, alignment: "right" as const },
            ],
            ...sale.lines.map((l) => [
              l.name,
              { text: formatMoney(l.unitPriceCents), alignment: "right" as const },
              { text: String(l.qty), alignment: "right" as const },
              { text: formatMoney(lineTotal(l)), alignment: "right" as const },
            ]),
          ],
        },
        layout: {
          hLineWidth: (i: number, node: { table: { body: unknown[] } }) => (i === 1 || i === node.table.body.length ? 1 : 0),
          vLineWidth: () => 0,
          hLineColor: () => accent,
          paddingTop: () => 7,
          paddingBottom: () => 7,
        },
      },
      {
        alignment: "right" as const,
        margin: [0, 12, 0, 0] as [number, number, number, number],
        table: {
          widths: ["*", 80],
          body: [
            [
              { text: "SUBTOTAL", bold: true, fontSize: 9 },
              { text: formatMoney(sale.subtotalCents), bold: true, alignment: "right" as const },
            ],
            ...taxBreakdownRow(sale, invoicing.showTaxBreakdown),
            [
              { text: "TOTAL", bold: true, color: accent },
              { text: formatMoney(sale.grandTotalCents), bold: true, alignment: "right" as const, color: accent },
            ],
          ],
        },
        layout: "noBorders",
      },
      ...cashierLine(cashierName, invoicing.showCashierName).map((l) => ({ ...l, margin: [0, 20, 0, 0] as [number, number, number, number] })),
      footerNoteBlock(business, invoicing.showFooterNote),
    ],
    defaultStyle: { fontSize: 10, font: "OpenSans", color: "#1a1a1a" },
  };
};
