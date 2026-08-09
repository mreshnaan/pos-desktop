import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import {
  accentHeading,
  businessContactLines,
  businessLogoOrPlaceholder,
  cashierLine,
  deriveAccentPalette,
  documentHeading,
  footerNoteBlock,
  pdfFontName,
  taxBreakdownRow,
  templateAccent,
} from "./shared";

export const template1: InvoiceTemplate = (sale, business, invoicing, cashierName, documentType) => {
  const accent = templateAccent(invoicing.accentColor, "#1f2937");
  const palette = deriveAccentPalette(accent);
  return {
    pageSize: "A4",
    pageMargins: [40, 40, 40, 60],
    content: [
      {
        columns: [
          businessLogoOrPlaceholder(business, 70),
          [
            { text: business.name, style: "h1", alignment: "right" as const },
            ...businessContactLines(business, invoicing.showBusinessContact).map((c) => ({
              ...c,
              alignment: "right" as const,
            })),
          ],
        ],
      },
      { text: documentHeading(documentType), style: "h2", margin: [0, 20, 0, 4] },
      {
        canvas: [
          {
            type: "line",
            x1: 0,
            y1: 0,
            x2: 60,
            y2: 0,
            lineWidth: 2,
            lineColor: accent,
          },
        ],
        margin: [0, 0, 0, 12],
      },
      {
        columns: [
          [{ text: `No: ${sale.invoiceNo}` }, { text: `Date: ${sale.date.slice(0, 10)}` }],
          [
            {
              text: `Bill to: ${sale.customerName ?? "Walk-in customer"}`,
              alignment: "right" as const,
            },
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
              { text: "Item", bold: true, fillColor: palette.tint },
              { text: "Qty", bold: true, fillColor: palette.tint },
              { text: "Price", bold: true, alignment: "right" as const, fillColor: palette.tint },
              { text: "Total", bold: true, alignment: "right" as const, fillColor: palette.tint },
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
          hLineWidth: (i: number) => (i === 1 ? 1.5 : 0.5),
          vLineWidth: () => 0,
          hLineColor: (i: number) => (i === 1 ? accent : "#e5e5e5"),
          paddingTop: () => 5,
          paddingBottom: () => 5,
        },
      },
      {
        alignment: "right" as const,
        margin: [0, 12, 0, 0],
        table: {
          widths: ["*", 100],
          body: [
            ["Subtotal", { text: formatMoney(sale.subtotalCents), alignment: "right" as const }],
            [
              "Discounts",
              { text: `-${formatMoney(sale.discountTotalCents)}`, alignment: "right" as const },
            ],
            ...taxBreakdownRow(sale, invoicing.showTaxBreakdown),
            [
              { text: "TOTAL", bold: true, color: accent, fillColor: palette.tint },
              {
                text: formatMoney(sale.grandTotalCents),
                bold: true,
                color: accent,
                alignment: "right" as const,
                fillColor: palette.tint,
              },
            ],
            ...(documentType === "invoice"
              ? [
                  ["Paid", { text: formatMoney(sale.paidCents!), alignment: "right" as const }],
                  ...(sale.balanceCents! > 0
                    ? [
                        [
                          { text: "Balance due", bold: true },
                          {
                            text: formatMoney(sale.balanceCents!),
                            bold: true,
                            alignment: "right" as const,
                          },
                        ],
                      ]
                    : []),
                ]
              : []),
          ],
        },
        layout: {
          hLineWidth: () => 0,
          vLineWidth: () => 0,
          paddingLeft: () => 6,
          paddingRight: () => 6,
          paddingTop: () => 3,
          paddingBottom: () => 3,
        },
      },
      ...cashierLine(cashierName, invoicing.showCashierName),
      footerNoteBlock(business, invoicing.showFooterNote),
    ],
    styles: {
      h1: accentHeading(accent, 16),
      h2: accentHeading(accent, 20),
    },
    defaultStyle: { fontSize: 10, font: pdfFontName(invoicing.fontFamily) },
  };
};
