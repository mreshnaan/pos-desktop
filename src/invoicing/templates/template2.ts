import type { Content } from "pdfmake/interfaces";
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

// Redesigned against a supplied reference mockup ("Invoice - Formal.dc.html"):
// a centered letterhead (logo + business name + contact, ruled off), a
// letter-spaced "INVOICE" banner between two rules, a Billed-to / meta
// two-column block, a plain-ruled table (top+bottom rule on the header row
// only, no vertical lines), and totals closing on a bold "Total Due" line.
// The reference's Hours/Rate/Due Date/Terms/PO No./bank-transfer fields
// don't exist in novapos's data model (retail POS, paid at time of sale,
// no net-terms/PO concept) -- renamed to Qty/Price/Total to match this
// app's existing terminology, and dropped rather than faked.
//
// The reference uses 'Work Sans'; this app only bundles Roboto/PT Serif
// (invoicing.fontFamily's only two options) -- approximated with Roboto
// rather than adding a third font family, which is a bigger, separate
// decision (font licensing + bundling, like Task 5's PT Serif work) than
// this visual-refresh request asked for.
export const template2: InvoiceTemplate = (sale, business, invoicing, cashierName, documentType) => {
  const accent = templateAccent(invoicing.accentColor, "#1e3a5f");
  const palette = deriveAccentPalette(accent);
  return {
    pageSize: "A4",
    pageMargins: [54, 50, 54, 50],
    content: [
      {
        stack: [
          {
            // Content includes non-spreadable primitives; the logo/placeholder
            // is always an object at runtime, so the cast is safe.
            ...(businessLogoOrPlaceholder(business, 48, "center") as object),
            margin: [0, 0, 0, 10] as [number, number, number, number],
          } as Content,
          {
            text: business.name,
            fontSize: 18,
            bold: true,
            color: "#1c1c1c",
            alignment: "center" as const,
          },
          ...(invoicing.showBusinessContact
            ? [
                {
                  text: businessContactLines(business, true)
                    .map((l) => l.text)
                    .filter(Boolean)
                    .join("  ·  "),
                  fontSize: 9,
                  color: "#808080",
                  alignment: "center" as const,
                  margin: [0, 6, 0, 0] as [number, number, number, number],
                },
              ]
            : []),
        ],
        margin: [0, 0, 0, 22] as [number, number, number, number],
      },
      {
        canvas: [
          {
            type: "line",
            x1: 0,
            y1: 0,
            x2: 487,
            y2: 0,
            lineWidth: 1.5,
            lineColor: accent,
          },
        ],
      },
      {
        text: documentHeading(documentType, true),
        fontSize: 15,
        bold: true,
        color: accent,
        alignment: "center" as const,
        margin: [0, 12, 0, 10] as [number, number, number, number],
      },
      {
        canvas: [
          { type: "line", x1: 0, y1: 0, x2: 487, y2: 0, lineWidth: 0.75, lineColor: "#c6c6c6" },
        ],
        margin: [0, 0, 0, 24] as [number, number, number, number],
      },
      {
        columns: [
          {
            width: "*",
            stack: [
              { text: "BILLED TO", fontSize: 8.5, bold: true, color: "#808080" },
              {
                text: sale.customerName ?? "Walk-in customer",
                fontSize: 11,
                bold: true,
                margin: [0, 5, 0, 0] as [number, number, number, number],
              },
              { text: `Sale type: ${sale.type}`, fontSize: 9.5, color: "#5a5a5a" },
            ],
          },
          {
            width: "auto",
            table: {
              widths: ["auto", "auto"],
              body: [
                [
                  { text: `${documentWord(documentType)} No.`, fontSize: 9.5, color: "#808080" },
                  { text: sale.invoiceNo, fontSize: 9.5, alignment: "right" as const },
                ],
                [
                  { text: `${documentWord(documentType)} Date`, fontSize: 9.5, color: "#808080" },
                  { text: sale.date.slice(0, 10), fontSize: 9.5, alignment: "right" as const },
                ],
              ],
            },
            layout: "noBorders",
          },
        ],
        margin: [0, 0, 0, 30] as [number, number, number, number],
      },
      {
        table: {
          widths: ["*", 45, 75, 85],
          headerRows: 1,
          body: [
            [
              { text: "Description", bold: true, fontSize: 10 },
              { text: "Qty", bold: true, fontSize: 10, alignment: "right" as const },
              { text: "Price", bold: true, fontSize: 10, alignment: "right" as const },
              { text: "Total", bold: true, fontSize: 10, alignment: "right" as const },
            ],
            ...sale.lines.map((l) => [
              { text: l.name, margin: [0, 8, 0, 8] as [number, number, number, number] },
              {
                text: String(l.qty),
                alignment: "right" as const,
                margin: [0, 8, 0, 8] as [number, number, number, number],
              },
              {
                text: formatMoney(l.unitPriceCents),
                alignment: "right" as const,
                margin: [0, 8, 0, 8] as [number, number, number, number],
              },
              {
                text: formatMoney(lineTotal(l)),
                alignment: "right" as const,
                margin: [0, 8, 0, 8] as [number, number, number, number],
              },
            ]),
          ],
        },
        layout: {
          hLineWidth: (i: number, node: { table: { body: unknown[] } }) =>
            i <= 1 || i === node.table.body.length ? 1.5 : 0.5,
          vLineWidth: () => 0,
          hLineColor: (i: number, node: { table: { body: unknown[] } }) =>
            i <= 1 || i === node.table.body.length ? accent : "#e0e0e0",
        },
      },
      {
        alignment: "right" as const,
        margin: [0, 14, 0, 0] as [number, number, number, number],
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
        layout: {
          fillColor: () => palette.tint,
          hLineWidth: () => 0,
          vLineWidth: () => 0,
          paddingLeft: () => 6,
          paddingRight: () => 6,
          paddingTop: () => 3,
          paddingBottom: () => 3,
        },
      },
      {
        alignment: "right" as const,
        margin: [0, 4, 0, 0] as [number, number, number, number],
        table: {
          widths: ["*", 90],
          body: [
            [
              {
                text: "",
                border: [false, true, false, false] as [boolean, boolean, boolean, boolean],
              },
              {
                text: "",
                border: [false, true, false, false] as [boolean, boolean, boolean, boolean],
              },
            ],
          ],
        },
        layout: {
          hLineColor: () => accent,
          hLineWidth: (i: number) => (i === 0 ? 1.5 : 0),
        },
      },
      {
        columns: [
          { text: "", width: "*" },
          {
            text: "Total Due",
            fontSize: 13,
            bold: true,
            width: "auto",
            margin: [0, 0, 12, 0] as [number, number, number, number],
          },
          {
            text: formatMoney(sale.grandTotalCents),
            fontSize: 13,
            bold: true,
            color: accent,
            width: 90,
            alignment: "right" as const,
          },
        ],
        margin: [0, 8, 0, 0] as [number, number, number, number],
      },
      { text: "", margin: [0, 20, 0, 0] as [number, number, number, number] },
      {
        columns: [
          { text: "_______________________\nAuthorized signature", fontSize: 9 },
          { text: "" },
        ],
      },
      ...cashierLine(cashierName, invoicing.showCashierName).map((l) => ({
        ...l,
        fontSize: 8.5,
        color: "#808080",
        margin: [0, 6, 0, 0] as [number, number, number, number],
      })),
      {
        canvas: [
          { type: "line", x1: 0, y1: 0, x2: 487, y2: 0, lineWidth: 0.75, lineColor: "#c6c6c6" },
        ],
        margin: [0, 26, 0, 10] as [number, number, number, number],
      },
      footerNoteBlock(business, invoicing.showFooterNote),
    ],
    defaultStyle: { fontSize: 10, font: pdfFontName(invoicing.fontFamily), color: "#1c1c1c" },
  };
};
