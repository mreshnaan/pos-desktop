import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import { businessContactLines, businessLogoOrPlaceholder, cashierLine, deriveAccentPalette, documentHeading, footerNoteBlock, mixWithWhite, taxBreakdownRow, templateAccent } from "./shared";

// Matches "Red Modern Company Invoice": a two-tone (accent + dark)
// geometric triangle corner, a full-width dark footer bar, Montserrat
// headings, PT Serif body/table text, Brittany-script "Thank You!" --
// confirmed as the one template using three distinct font families.
// Colors and triangle geometry below are taken directly from the
// design's .dc.html/SVG export: native accent #b21645, native dark
// #333333 (both hardcoded in the export's CSS/SVG, not approximated),
// row-separator tint #e0587f. Triangle vertices are the export's SVG
// polygon points (a 210x297 viewBox = 1mm/unit over the full A4 page)
// converted mm->pt (x2.834645669). The footer bar isn't in the .dc.html
// export itself but is kept by request.
export const template7: InvoiceTemplate = (sale, business, invoicing, cashierName, documentType) => {
  const accent = templateAccent(invoicing.accentColor, "#b21645");
  const palette = deriveAccentPalette(accent);
  const dark = "#333333";
  const rowTint = accent === "#b21645" ? "#e0587f" : mixWithWhite(accent, 0.65);
  return {
    pageSize: "A4",
    pageMargins: [44, 120, 44, 50],
    content: [
      {
        absolutePosition: { x: 0, y: 0 },
        canvas: [
          // Page background: the export's <section> has background:#f2f2f2
          // (a faint warm gray, not white) under everything else.
          { type: "rect", x: 0, y: 0, w: 595.28, h: 841.89, color: "#f2f2f2" },
          {
            type: "polyline",
            points: [
              { x: 269, y: 0 },
              { x: 595, y: 0 },
              { x: 389, y: 85 },
            ],
            closePath: true,
            color: accent,
          },
          {
            type: "polyline",
            points: [
              { x: 595, y: 0 },
              { x: 428, y: 68 },
              { x: 595, y: 198 },
            ],
            closePath: true,
            color: dark,
          },
        ],
      },
      {
        columns: [
          [
            businessLogoOrPlaceholder(business, 32),
            { text: business.name, font: "Montserrat", bold: true, fontSize: 11, color: "#3a3a3a", margin: [0, 8, 0, 0] as [number, number, number, number] },
          ],
          [
            { text: `NO: ${sale.invoiceNo}`, font: "Montserrat", bold: true, color: "#3a3a3a", alignment: "right" as const },
            { text: `Date: ${sale.date.slice(0, 10)}`, alignment: "right" as const, margin: [0, 2, 0, 0] as [number, number, number, number] },
          ],
        ],
        margin: [0, 0, 0, 6] as [number, number, number, number],
      },
      { text: documentHeading(documentType), font: "Montserrat", bold: true, fontSize: 30, color: accent, margin: [0, 0, 0, 18] as [number, number, number, number] },
      {
        columns: [
          [
            { text: "Bill To:", font: "Montserrat", bold: true },
            { text: sale.customerName ?? "Walk-in customer" },
          ],
          [
            { text: "From:", font: "Montserrat", bold: true, alignment: "right" as const },
            { text: business.name, alignment: "right" as const },
            ...businessContactLines(business, invoicing.showBusinessContact).map((c) => ({
              ...c,
              alignment: "right" as const,
            })),
          ],
        ],
        margin: [0, 0, 0, 16] as [number, number, number, number],
      },
      {
        table: {
          widths: ["*", 45, 80, 80],
          headerRows: 1,
          body: [
            [
              { text: "Description", font: "Montserrat", bold: true, color: palette.onAccent, fillColor: accent },
              { text: "Qty", font: "Montserrat", bold: true, color: palette.onAccent, fillColor: accent, alignment: "right" as const },
              { text: "Price", font: "Montserrat", bold: true, color: palette.onAccent, fillColor: accent, alignment: "right" as const },
              { text: "Total", font: "Montserrat", bold: true, color: palette.onAccent, fillColor: accent, alignment: "right" as const },
            ],
            ...sale.lines.map((l) => [
              { text: l.name, color: "#5f5f5f" },
              { text: String(l.qty), color: "#5f5f5f", alignment: "right" as const },
              { text: formatMoney(l.unitPriceCents), color: "#5f5f5f", alignment: "right" as const },
              { text: formatMoney(lineTotal(l)), color: "#5f5f5f", alignment: "right" as const },
            ]),
          ],
        },
        layout: {
          hLineWidth: (i: number) => (i === 0 ? 0 : 0.75),
          vLineWidth: () => 0,
          hLineColor: () => rowTint,
        },
      },
      // Narrow floating dark bar for just the subtotal, per the reference
      // (not a full-width row) -- a right-aligned spacer column plus a
      // fixed-width table, the same technique businessLogoOrPlaceholder
      // uses to align a fixed-width block within a wider container.
      {
        margin: [0, 10, 0, 0] as [number, number, number, number],
        columns: [
          { width: "*", text: "" },
          {
            width: 210,
            table: {
              widths: [110, 100],
              body: [
                [
                  { text: "Sub Total", bold: true, color: "#ffffff", fillColor: dark, margin: [8, 6, 0, 6] as [number, number, number, number] },
                  { text: formatMoney(sale.subtotalCents), bold: true, color: "#ffffff", fillColor: dark, alignment: "right" as const, margin: [0, 6, 8, 6] as [number, number, number, number] },
                ],
              ],
            },
            layout: { hLineWidth: () => 0, vLineWidth: () => 0 },
          },
        ],
      },
      {
        alignment: "right" as const,
        margin: [0, 4, 0, 0] as [number, number, number, number],
        table: {
          widths: [110, 100],
          body: [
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
        margin: [0, 20, 0, 0] as [number, number, number, number],
      })),
      {
        margin: [0, 26, 0, 0] as [number, number, number, number],
        columns: [
          footerNoteBlock(business, invoicing.showFooterNote),
          { text: "Thank You!", font: "Brittany", fontSize: 32, color: dark, alignment: "right" as const },
        ],
      },
      // Full-width dark bar hugging the bottom edge (reference: a rect at
      // y=1943 h=57 of its 2000-tall viewBox, scaled onto A4's 841.89pt).
      {
        absolutePosition: { x: 0, y: 818 },
        canvas: [{ type: "rect", x: 0, y: 0, w: 595.28, h: 24, color: dark }],
      },
    ],
    defaultStyle: { fontSize: 10, font: "Serif" },
  };
};
