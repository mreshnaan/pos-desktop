import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import { businessContactLines, businessLogoOrPlaceholder, cashierLine, documentHeading, documentWord, footerNoteBlock, taxBreakdownRow, templateAccent } from "./shared";

// Matches "Simple Minimalist Business Invoice": letter-spaced heading with
// a rule to its left, Issued To / meta two-column, Pay To bank-info block.
// Native color: near-black. Kept distinct from template2 (Formal) per
// explicit user choice.
export const template8: InvoiceTemplate = (sale, business, invoicing, cashierName, documentType) => {
  const accent = templateAccent(invoicing.accentColor, "#1a1a1a");
  return {
    pageSize: "A4",
    pageMargins: [50, 50, 50, 50],
    content: [
      businessLogoOrPlaceholder(business, 32),
      {
        columns: [
          {
            width: "*",
            canvas: [{ type: "line", x1: 0, y1: 12, x2: 300, y2: 12, lineWidth: 1, lineColor: accent }],
          },
          { text: documentHeading(documentType, true), fontSize: 24, width: "auto" },
        ],
        margin: [0, 10, 0, 40] as [number, number, number, number],
      },
      {
        columns: [
          [
            { text: "ISSUED TO:", fontSize: 8.5, bold: true },
            { text: sale.customerName ?? "Walk-in customer", margin: [0, 4, 0, 0] as [number, number, number, number] },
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
        margin: [0, 0, 0, 14] as [number, number, number, number],
      },
      {
        text: "PAY TO:",
        fontSize: 8.5,
        bold: true,
      },
      {
        text: businessContactLines(business, invoicing.showBusinessContact)
          .map((l) => l.text)
          .filter(Boolean)
          .join("  ·  ") || business.name,
        fontSize: 9,
        margin: [0, 4, 0, 30] as [number, number, number, number],
      },
      {
        table: {
          widths: ["*", 70, 45, 80],
          headerRows: 1,
          body: [
            [
              { text: "DESCRIPTION", fontSize: 8.5, bold: true },
              { text: "UNIT PRICE", fontSize: 8.5, bold: true, alignment: "right" as const },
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
          hLineWidth: (i: number) => (i === 1 ? 1 : 0),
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
