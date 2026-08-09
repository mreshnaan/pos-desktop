import type { Content } from "pdfmake/interfaces";
import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import { businessContactLines, businessLogoOrPlaceholder, cashierLine, deriveAccentPalette, footerNoteBlock, taxBreakdownRow, templateAccent } from "./shared";

// Matches "White Simple Invoice": a chevron logo mark, bold "INVOICE"
// heading, dotted table row separators, a subtle corner triangle. Body
// font is Roboto (the reference's own body font wasn't confirmed from a
// Canva source file); The Bigmaker (script) is used for one decorative
// closing line only. Native color: near-black.
export const template9: InvoiceTemplate = (sale, business, invoicing, cashierName) => {
  const accent = templateAccent(invoicing.accentColor, "#1a1a1a");
  const palette = deriveAccentPalette(accent);
  return {
    pageSize: "A4",
    pageMargins: [50, 50, 50, 50],
    content: [
      {
        absolutePosition: { x: 0, y: 0 },
        canvas: [
          {
            type: "polyline",
            points: [
              { x: 0, y: 0 },
              { x: 140, y: 0 },
              { x: 0, y: 100 },
            ],
            closePath: true,
            color: palette.tint,
          },
        ],
      },
      {
        columns: [
          { text: "INVOICE", fontSize: 34, bold: true, width: "*" },
          {
            width: "auto",
            stack: [
              { ...(businessLogoOrPlaceholder(business, 28) as object), alignment: "right" as const } as Content,
              {
                canvas: [
                  { type: "polyline", points: [{ x: 0, y: 0 }, { x: 14, y: 10 }, { x: 0, y: 20 }, { x: 6, y: 10 }], closePath: true, color: accent },
                  { type: "polyline", points: [{ x: 12, y: 0 }, { x: 26, y: 10 }, { x: 12, y: 20 }, { x: 18, y: 10 }], closePath: true, color: accent },
                ],
                margin: [0, 6, 0, 0] as [number, number, number, number],
              },
              { text: business.name, bold: true, fontSize: 12, alignment: "right" as const, margin: [0, 6, 0, 0] as [number, number, number, number] },
              ...businessContactLines(business, invoicing.showBusinessContact).map((c) => ({
                ...c,
                fontSize: 8.5,
                alignment: "right" as const,
              })),
            ],
          },
        ],
        margin: [0, 0, 0, 30] as [number, number, number, number],
      },
      {
        columns: [
          [
            { text: "Invoice No:", bold: true, fontSize: 9 },
            { text: sale.invoiceNo, fontSize: 9, margin: [0, 0, 0, 8] as [number, number, number, number] },
            { text: "Bill to:", bold: true, fontSize: 9 },
            { text: sale.customerName ?? "Walk-in customer", fontSize: 9 },
          ],
          [
            { text: "Date:", bold: true, fontSize: 9, alignment: "right" as const },
            { text: sale.date.slice(0, 10), fontSize: 9, alignment: "right" as const },
          ],
        ],
        margin: [0, 0, 0, 24] as [number, number, number, number],
      },
      {
        table: {
          widths: ["*", 70, 80],
          headerRows: 1,
          body: [
            [
              { text: "Description", bold: true },
              { text: "Price", bold: true, alignment: "right" as const },
              { text: "Amount", bold: true, alignment: "right" as const },
            ],
            ...sale.lines.map((l) => [
              l.name,
              { text: formatMoney(l.unitPriceCents), alignment: "right" as const },
              { text: formatMoney(lineTotal(l)), alignment: "right" as const },
            ]),
          ],
        },
        layout: {
          hLineWidth: () => 0.75,
          vLineWidth: () => 0,
          hLineColor: () => "#bbbbbb",
          dashLine: () => ({ length: 2, space: 2 }) as unknown as undefined,
        },
      },
      {
        alignment: "right" as const,
        margin: [0, 10, 0, 0] as [number, number, number, number],
        table: {
          widths: ["*", 90],
          body: [
            ["Subtotal", { text: formatMoney(sale.subtotalCents), alignment: "right" as const }],
            ...taxBreakdownRow(sale, invoicing.showTaxBreakdown),
            [
              { text: "Total", bold: true, fontSize: 13 },
              { text: formatMoney(sale.grandTotalCents), bold: true, fontSize: 13, alignment: "right" as const },
            ],
          ],
        },
        layout: "noBorders",
      },
      ...cashierLine(cashierName, invoicing.showCashierName).map((l) => ({ ...l, margin: [0, 20, 0, 0] as [number, number, number, number] })),
      { text: "", margin: [0, 20, 0, 0] as [number, number, number, number] },
      footerNoteBlock(business, invoicing.showFooterNote),
      {
        text: "Thank you",
        font: "TheBigmaker",
        fontSize: 28,
        color: accent,
        margin: [0, 16, 0, 0] as [number, number, number, number],
      },
    ],
    defaultStyle: { fontSize: 10, font: "Roboto" },
  };
};
