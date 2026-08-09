import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import {
  businessContactLines,
  businessLogoOrPlaceholder,
  cashierLine,
  deriveAccentPalette,
  documentHeading,
  documentWord,
  footerNoteBlock,
  pdfFontName,
  taxBreakdownRow,
  templateAccent,
} from "./shared";

// Redesigned against a supplied reference mockup ("Invoice - Modern.dc.html"):
// a full-bleed accent-colored header band with the business name and
// "INVOICE" reversed out in white (replacing the old barely-visible 4px
// stripe), a Billed-to / Details two-column meta block, a lightly-shaded
// table with spacer rows between items, and a colored "Total due" bar
// closing the totals block. The reference's Hours/Rate/Due Date/Terms/PO
// No./bank-transfer fields don't exist in novapos's data model (retail
// POS, paid at time of sale) -- renamed to Qty/Price/Total, dropped rather
// than faked. pdfmake table cells can't have CSS border-radius, so the
// reference's rounded row corners are approximated as flat shaded rows.
//
// The reference uses 'Manrope'; this app only bundles Roboto/PT Serif
// (invoicing.fontFamily's only two options) -- approximated with Roboto
// rather than adding a third font family, a bigger, separate decision
// (font licensing + bundling) than this visual-refresh request asked for.
export const template3: InvoiceTemplate = (sale, business, invoicing, cashierName, documentType) => {
  const accent = templateAccent(invoicing.accentColor, "#2563eb");
  const palette = deriveAccentPalette(accent);
  return {
    pageSize: "A4",
    pageMargins: [0, 0, 0, 50],
    content: [
      { canvas: [{ type: "rect", x: 0, y: 0, w: 595, h: 100, color: accent }] },
      {
        // absolutePosition ignores this node's own `width` -- pdfmake reads
        // available width from the page context (595.28 - x - pageMargins.right),
        // and pageMargins.right is 0 for this full-bleed layout, so the real
        // available width here is 551.28, not a number written on this node.
        // A right-aligned column previously ran flush to the physical page
        // edge as a result (595.28, 44pt past every other block's margin).
        // The trailing 44pt spacer column below reserves that same margin on
        // the right, matching the 44pt left inset `x: 44` already uses.
        absolutePosition: { x: 44, y: 30 },
        columns: [
          businessLogoOrPlaceholder(business, 44),
          {
            width: "*",
            stack: [
              {
                text: business.name,
                fontSize: 16,
                bold: true,
                color: palette.onAccent,
                margin: [business.logoDataUrl ? 12 : 0, 0, 0, 0] as [
                  number,
                  number,
                  number,
                  number,
                ],
              },
              ...(invoicing.showBusinessContact
                ? [
                    {
                      text: businessContactLines(business, true)
                        .map((l) => l.text)
                        .filter(Boolean)
                        .join("  ·  "),
                      fontSize: 9,
                      color: palette.onAccent,
                      opacity: 0.85,
                      margin: [business.logoDataUrl ? 12 : 0, 5, 0, 0] as [
                        number,
                        number,
                        number,
                        number,
                      ],
                    },
                  ]
                : []),
            ],
          },
          {
            width: "auto",
            stack: [
              {
                text: documentHeading(documentType),
                fontSize: 24,
                bold: true,
                color: palette.onAccent,
                alignment: "right" as const,
              },
              {
                text: `No. ${sale.invoiceNo}`,
                fontSize: 9,
                color: palette.onAccent,
                opacity: 0.85,
                alignment: "right" as const,
                margin: [0, 5, 0, 0] as [number, number, number, number],
              },
            ],
          },
          { text: "", width: 44 },
        ],
      },
      {
        margin: [44, 30, 44, 0] as [number, number, number, number],
        columns: [
          {
            width: "*",
            stack: [
              { text: "BILLED TO", fontSize: 8.5, bold: true, color: accent },
              {
                text: sale.customerName ?? "Walk-in customer",
                fontSize: 10.5,
                bold: true,
                margin: [0, 4, 0, 0] as [number, number, number, number],
              },
              { text: `Sale type: ${sale.type}`, fontSize: 9, color: "#6a6a6a" },
            ],
          },
          {
            width: "auto",
            stack: [
              {
                text: "DETAILS",
                fontSize: 8.5,
                bold: true,
                color: accent,
                alignment: "right" as const,
              },
              {
                text: `${documentWord(documentType)} date: ${sale.date.slice(0, 10)}`,
                fontSize: 9.5,
                alignment: "right" as const,
                margin: [0, 4, 0, 0] as [number, number, number, number],
              },
            ],
          },
        ],
      },
      {
        margin: [44, 18, 44, 0] as [number, number, number, number],
        table: {
          widths: ["*", 45, 75, 85],
          headerRows: 1,
          body: [
            [
              {
                text: "Description",
                bold: true,
                fontSize: 9.5,
                color: accent,
                border: [false, false, false, false] as [boolean, boolean, boolean, boolean],
              },
              {
                text: "Qty",
                bold: true,
                fontSize: 9.5,
                color: accent,
                alignment: "right" as const,
                border: [false, false, false, false] as [boolean, boolean, boolean, boolean],
              },
              {
                text: "Price",
                bold: true,
                fontSize: 9.5,
                color: accent,
                alignment: "right" as const,
                border: [false, false, false, false] as [boolean, boolean, boolean, boolean],
              },
              {
                text: "Total",
                bold: true,
                fontSize: 9.5,
                color: accent,
                alignment: "right" as const,
                border: [false, false, false, false] as [boolean, boolean, boolean, boolean],
              },
            ],
            ...sale.lines.flatMap((l, idx) => [
              [
                {
                  text: l.name,
                  margin: [8, 8, 0, 8] as [number, number, number, number],
                  border: [false, false, false, false] as [boolean, boolean, boolean, boolean],
                },
                {
                  text: String(l.qty),
                  alignment: "right" as const,
                  margin: [0, 8, 0, 8] as [number, number, number, number],
                  border: [false, false, false, false] as [boolean, boolean, boolean, boolean],
                },
                {
                  text: formatMoney(l.unitPriceCents),
                  alignment: "right" as const,
                  margin: [0, 8, 0, 8] as [number, number, number, number],
                  border: [false, false, false, false] as [boolean, boolean, boolean, boolean],
                },
                {
                  text: formatMoney(lineTotal(l)),
                  alignment: "right" as const,
                  margin: [0, 8, 8, 8] as [number, number, number, number],
                  border: [false, false, false, false] as [boolean, boolean, boolean, boolean],
                },
              ],
              ...(idx < sale.lines.length - 1
                ? [
                    [
                      {
                        text: "",
                        border: [false, false, false, false] as [
                          boolean,
                          boolean,
                          boolean,
                          boolean,
                        ],
                      },
                      {
                        text: "",
                        border: [false, false, false, false] as [
                          boolean,
                          boolean,
                          boolean,
                          boolean,
                        ],
                      },
                      {
                        text: "",
                        border: [false, false, false, false] as [
                          boolean,
                          boolean,
                          boolean,
                          boolean,
                        ],
                      },
                      {
                        text: "",
                        border: [false, false, false, false] as [
                          boolean,
                          boolean,
                          boolean,
                          boolean,
                        ],
                      },
                    ],
                  ]
                : []),
            ]),
          ],
        },
        layout: {
          fillColor: (row: number) => (row > 0 && row % 2 === 1 ? palette.tint : null),
          hLineWidth: () => 0,
          vLineWidth: () => 0,
        },
      },
      {
        margin: [44, 16, 44, 0] as [number, number, number, number],
        alignment: "right" as const,
        table: {
          widths: ["*", 90],
          body: [
            ["Subtotal", { text: formatMoney(sale.subtotalCents), alignment: "right" as const }],
            [
              "Discount",
              { text: `-${formatMoney(sale.discountTotalCents)}`, alignment: "right" as const },
            ],
            ...taxBreakdownRow(sale, invoicing.showTaxBreakdown),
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
        layout: "noBorders",
      },
      {
        margin: [44, 6, 44, 0] as [number, number, number, number],
        table: {
          widths: ["*", 90],
          body: [
            [
              {
                text: "Total due",
                bold: true,
                fontSize: 12,
                color: palette.onAccent,
                fillColor: accent,
                margin: [10, 8, 0, 8] as [number, number, number, number],
              },
              {
                text: formatMoney(sale.grandTotalCents),
                bold: true,
                fontSize: 12,
                color: palette.onAccent,
                fillColor: accent,
                alignment: "right" as const,
                margin: [0, 8, 10, 8] as [number, number, number, number],
              },
            ],
          ],
        },
        layout: { hLineWidth: () => 0, vLineWidth: () => 0 },
      },
      ...cashierLine(cashierName, invoicing.showCashierName).map((l) => ({
        ...l,
        fontSize: 8.5,
        color: "#8a8a8a",
        margin: [44, 22, 44, 0] as [number, number, number, number],
      })),
      {
        margin: [44, 24, 44, 0] as [number, number, number, number],
        canvas: [
          { type: "line", x1: 0, y1: 0, x2: 507, y2: 0, lineWidth: 0.75, lineColor: "#e0e0e0" },
        ],
      },
      {
        margin: [44, 0, 44, 0] as [number, number, number, number],
        stack: [footerNoteBlock(business, invoicing.showFooterNote)],
      },
    ],
    defaultStyle: { fontSize: 10, font: pdfFontName(invoicing.fontFamily), color: "#20232a" },
  };
};
