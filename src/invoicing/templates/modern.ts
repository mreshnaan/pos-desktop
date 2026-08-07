import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import { accentHeading, businessContactLines, cashierLine, footerNoteBlock, pdfFontName, taxBreakdownRow } from "./shared";

export const modern: InvoiceTemplate = (sale, business, invoicing, cashierName) => ({
  pageSize: "A4",
  pageMargins: [40, 40, 40, 60],
  content: [
    {
      canvas: [{ type: "rect", x: 0, y: 0, w: 515, h: 4, color: invoicing.accentColor }],
    },
    {
      columns: [
        business.logoDataUrl ? { image: business.logoDataUrl, width: 70 } : { text: "" },
        [
          { text: business.name, style: "h1", alignment: "left" as const },
          ...businessContactLines(business, invoicing.showBusinessContact),
        ],
      ],
      margin: [0, 16, 0, 0],
    },
    { text: "INVOICE", style: "h2", margin: [0, 20, 0, 4] },
    {
      columns: [
        [{ text: `No: ${sale.invoiceNo}` }, { text: `Date: ${sale.date.slice(0, 10)}` }],
        [
          { text: `Bill to: ${sale.customerName ?? "Walk-in customer"}`, alignment: "right" as const },
          { text: `Type: ${sale.type}`, alignment: "right" as const },
        ],
      ],
      margin: [0, 0, 0, 12],
    },
    {
      table: {
        widths: ["*", 50, 80, 80],
        headerRows: 1,
        body: [
          [
            { text: "Item", bold: true },
            { text: "Qty", bold: true },
            { text: "Price", bold: true, alignment: "right" as const },
            { text: "Total", bold: true, alignment: "right" as const },
          ],
          ...sale.lines.map((l) => [
            l.name,
            String(l.qty),
            { text: formatMoney(l.unitPriceCents), alignment: "right" as const },
            { text: formatMoney(lineTotal(l)), alignment: "right" as const },
          ]),
        ],
      },
      layout: {
        fillColor: (row: number) => (row === 0 ? "#f1f5f9" : null),
        hLineWidth: () => 0.5,
        vLineWidth: () => 0,
        hLineColor: () => "#e2e8f0",
      },
    },
    {
      alignment: "right" as const,
      margin: [0, 12, 0, 0],
      table: {
        widths: ["*", 100],
        body: [
          ["Subtotal", { text: formatMoney(sale.subtotalCents), alignment: "right" as const }],
          ["Discounts", { text: `-${formatMoney(sale.discountTotalCents)}`, alignment: "right" as const }],
          ...taxBreakdownRow(sale, invoicing.showTaxBreakdown),
          [
            { text: "TOTAL", bold: true },
            { text: formatMoney(sale.grandTotalCents), bold: true, alignment: "right" as const },
          ],
          ["Paid", { text: formatMoney(sale.paidCents), alignment: "right" as const }],
          ...(sale.balanceCents > 0
            ? [
                [
                  { text: "Balance due", bold: true },
                  { text: formatMoney(sale.balanceCents), bold: true, alignment: "right" as const },
                ],
              ]
            : []),
        ],
      },
      layout: {
        fillColor: () => "#f8fafc",
        hLineWidth: () => 0,
        vLineWidth: () => 0,
        paddingLeft: () => 8,
        paddingRight: () => 8,
        paddingTop: () => 4,
        paddingBottom: () => 4,
      },
    },
    ...cashierLine(cashierName, invoicing.showCashierName),
    footerNoteBlock(business, invoicing.showFooterNote),
  ],
  styles: {
    h1: accentHeading(invoicing.accentColor, 16),
    h2: accentHeading(invoicing.accentColor, 20),
  },
  defaultStyle: { fontSize: 10, font: pdfFontName(invoicing.fontFamily) },
});
