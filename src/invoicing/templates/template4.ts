import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { InvoiceTemplate } from "./types";
import { businessContactLines, businessLogoOrPlaceholder, cashierLine, deriveAccentPalette, documentHeading, footerNoteBlock, mixWithWhite, taxBreakdownRow, templateAccent } from "./shared";

// Bold wordmark, light-gray table header, two-tone wave footer. Native
// color: charcoal, matching the reference's fixed dark gray.
export const template4: InvoiceTemplate = (sale, business, invoicing, cashierName, documentType) => {
  const accent = templateAccent(invoicing.accentColor, "#2b2b2b");
  const palette = deriveAccentPalette(accent);
  // Second, stronger tint than palette.tint (which is nearly white) -- gives
  // the wave footer's back layer a visible mid-gray distinct from the front
  // accent-colored layer, per the reference's light-gray-behind-dark wave.
  const waveLight = mixWithWhite(accent, 0.75);
  return {
    pageSize: "A4",
    pageMargins: [40, 40, 40, 110],
    content: [
      {
        columns: [
          businessLogoOrPlaceholder(business, 50),
          { text: `NO. ${sale.invoiceNo}`, alignment: "right" as const, fontSize: 9, bold: true },
        ],
      },
      { text: documentHeading(documentType), fontSize: 52, bold: true, margin: [0, 12, 0, 20] },
      { text: `Date: ${sale.date.slice(0, 10)}`, bold: true, margin: [0, 0, 0, 18] },
      {
        columns: [
          [
            { text: "Billed to:", bold: true },
            { text: sale.customerName ?? "Walk-in customer" },
            ...businessContactLines(business, false),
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
        margin: [0, 0, 0, 20] as [number, number, number, number],
      },
      {
        table: {
          widths: ["*", 50, 70, 80],
          headerRows: 1,
          body: [
            [
              { text: "Item", bold: true, fillColor: palette.tint },
              { text: "Quantity", bold: true, fillColor: palette.tint },
              { text: "Price", bold: true, alignment: "right" as const, fillColor: palette.tint },
              { text: "Amount", bold: true, alignment: "right" as const, fillColor: palette.tint },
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
          hLineWidth: (i: number, node: { table: { body: unknown[] } }) => (i === 1 || i === node.table.body.length ? 1 : 0),
          vLineWidth: () => 0,
          hLineColor: () => "#cccccc",
          paddingTop: () => 6,
          paddingBottom: () => 6,
        },
      },
      {
        alignment: "right" as const,
        margin: [0, 8, 0, 0] as [number, number, number, number],
        table: {
          widths: ["*", 90],
          body: [
            ["Subtotal", { text: formatMoney(sale.subtotalCents), alignment: "right" as const }],
            ["Discounts", { text: `-${formatMoney(sale.discountTotalCents)}`, alignment: "right" as const }],
            ...taxBreakdownRow(sale, invoicing.showTaxBreakdown),
            [
              { text: "Total", bold: true },
              { text: formatMoney(sale.grandTotalCents), bold: true, alignment: "right" as const },
            ],
          ],
        },
        layout: {
          hLineWidth: (i: number, node: { table: { body: unknown[] } }) => (i === node.table.body.length - 1 ? 1 : 0),
          vLineWidth: () => 0,
          paddingLeft: () => 6,
          paddingRight: () => 6,
          paddingTop: () => 3,
          paddingBottom: () => 3,
        },
      },
      {
        margin: [0, 24, 0, 0] as [number, number, number, number],
        stack: [
          { text: "Payment method: Cash", bold: true },
          ...cashierLine(cashierName, invoicing.showCashierName),
          footerNoteBlock(business, invoicing.showFooterNote),
        ],
      },
      {
        absolutePosition: { x: 0, y: 762 },
        canvas: [
          // Back layer (light tint): drawn first so the front layer's
          // trough exposes it as a distinct band, per the reference's
          // two-tone wave.
          {
            type: "polyline",
            points: [
              { x: 0, y: 5 },
              { x: 150, y: 25 },
              { x: 320, y: 10 },
              { x: 480, y: 40 },
              { x: 595, y: 55 },
              { x: 595, y: 80 },
              { x: 0, y: 80 },
            ],
            closePath: true,
            color: waveLight,
          },
          // Front layer (accent color).
          {
            type: "polyline",
            points: [
              { x: 0, y: 20 },
              { x: 150, y: 0 },
              { x: 320, y: 35 },
              { x: 480, y: 5 },
              { x: 595, y: 25 },
              { x: 595, y: 80 },
              { x: 0, y: 80 },
            ],
            closePath: true,
            color: accent,
          },
        ],
      },
    ],
    defaultStyle: { fontSize: 10, font: "Garet" },
  };
};
