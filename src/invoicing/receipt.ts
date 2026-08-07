import { formatMoney } from "@/domain/money";
import { lineTotal } from "@/domain/sale";
import type { BusinessSettings, InvoicingSettings, SaleDoc } from "@/data/schemas";

export function receiptHtml(sale: SaleDoc, business: BusinessSettings, invoicing: InvoicingSettings): string {
  const rows = sale.lines
    .map(
      (l) => `
    <tr><td colspan="2">${esc(l.name)}</td></tr>
    <tr><td>${l.qty} x ${formatMoney(l.unitPriceCents)}</td>
        <td class="r">${formatMoney(lineTotal(l))}</td></tr>`,
    )
    .join("");
  const contactLine = invoicing.showBusinessContact
    ? `${esc(business.address ?? "")}<br>${esc(business.phone ?? "")}`
    : "";
  const footerLine = invoicing.showFooterNote ? esc(business.footerNote ?? "Thank you!") : "";
  return `<!doctype html><html><head><meta charset="utf-8"><style>
    @page { size: 80mm auto; margin: 2mm; }
    body { width: 72mm; font: 12px/1.35 "Courier New", monospace; margin: 0; }
    .c { text-align: center; } .r { text-align: right; }
    table { width: 100%; border-collapse: collapse; }
    hr { border: none; border-top: 1px dashed #000; }
    .tot { font-weight: bold; font-size: 14px; }
  </style></head><body>
    <div class="c"><b>${esc(business.name)}</b><br>${contactLine}</div>
    <hr>
    <div>${esc(sale.invoiceNo)}<br>${sale.date.slice(0, 19).replace("T", " ")}<br>${esc(sale.customerName ?? "Walk-in")}</div>
    <hr>
    <table>${rows}</table>
    <hr>
    <table>
      <tr><td>Subtotal</td><td class="r">${formatMoney(sale.subtotalCents)}</td></tr>
      ${sale.discountTotalCents ? `<tr><td>Discount</td><td class="r">-${formatMoney(sale.discountTotalCents)}</td></tr>` : ""}
      ${sale.taxCents ? `<tr><td>Tax</td><td class="r">${formatMoney(sale.taxCents)}</td></tr>` : ""}
      <tr class="tot"><td>TOTAL</td><td class="r">${formatMoney(sale.grandTotalCents)}</td></tr>
      <tr><td>Paid</td><td class="r">${formatMoney(sale.paidCents)}</td></tr>
      ${sale.balanceCents ? `<tr><td>Due</td><td class="r">${formatMoney(sale.balanceCents)}</td></tr>` : ""}
    </table>
    <hr>
    <div class="c">${footerLine}</div>
  </body></html>`;
}

function esc(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}
