import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import { accentHeading, businessContactLines, cashierLine, footerNoteBlock, pdfFontName, taxBreakdownRow } from "./shared";

export const formal: InvoiceTemplate = (sale, business, invoicing, cashierName) => ({
  pageSize: "A4",
  pageMargins: [40, 40, 40, 80],
  content: [
    {
      table: {
        widths: ["*"],
        body: [
          [
            {
              border: [false, false, false, false],
              columns: [
                business.logoDataUrl ? { image: business.logoDataUrl, width: 60 } : { text: "" },
                [
                  { text: business.name, style: "h1" },
                  ...businessContactLines(business, invoicing.showBusinessContact),
                ],
              ],
            },
          ],
        ],
      },
      layout: {
        hLineWidth: () => 1,
        vLineWidth: () => 1,
        hLineColor: () => invoicing.accentColor,
        vLineColor: () => invoicing.accentColor,
        paddingLeft: () => 12,
        paddingRight: () => 12,
        paddingTop: () => 10,
        paddingBottom: () => 10,
      },
      margin: [0, 0, 0, 16],
    },
    { text: "INVOICE", style: "h2", margin: [0, 0, 0, 4] },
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
            { text: "Item", bold: true, fillColor: invoicing.accentColor, color: "#ffffff" },
            { text: "Qty", bold: true, fillColor: invoicing.accentColor, color: "#ffffff" },
            { text: "Price", bold: true, alignment: "right" as const, fillColor: invoicing.accentColor, color: "#ffffff" },
            { text: "Total", bold: true, alignment: "right" as const, fillColor: invoicing.accentColor, color: "#ffffff" },
          ],
          ...sale.lines.map((l) => [
            l.name,
            String(l.qty),
            { text: formatMoney(l.unitPriceCents), alignment: "right" as const },
            { text: formatMoney(lineTotal(l)), alignment: "right" as const },
          ]),
        ],
      },
      layout: "lightHorizontalLines",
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
      layout: "noBorders",
    },
    ...cashierLine(cashierName, invoicing.showCashierName),
    { text: "", margin: [0, 40, 0, 0] },
    {
      columns: [
        { text: "_______________________\nAuthorized signature", alignment: "left" as const },
        { text: "" },
      ],
    },
    footerNoteBlock(business, invoicing.showFooterNote),
  ],
  styles: {
    h1: accentHeading(invoicing.accentColor, 16),
    h2: accentHeading(invoicing.accentColor, 20),
  },
  defaultStyle: { fontSize: 10, font: pdfFontName(invoicing.fontFamily) },
});
