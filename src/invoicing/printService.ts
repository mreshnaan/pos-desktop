import type { BusinessSettings, InvoicingSettings, SaleDoc } from "@/data/schemas";
import { downloadPdf, openPdf } from "./pdf";
import { TEMPLATES } from "./templates";
import { receiptHtml } from "./receipt";

export function downloadInvoicePdf(
  sale: SaleDoc,
  business: BusinessSettings,
  invoicing: InvoicingSettings,
  cashierName: string | undefined,
): void {
  downloadPdf(TEMPLATES[invoicing.template](sale, business, invoicing, cashierName), `${sale.invoiceNo}.pdf`);
}
export function printInvoicePdf(
  sale: SaleDoc,
  business: BusinessSettings,
  invoicing: InvoicingSettings,
  cashierName: string | undefined,
): void {
  openPdf(TEMPLATES[invoicing.template](sale, business, invoicing, cashierName));
}

export async function printReceipt(sale: SaleDoc, business: BusinessSettings, invoicing: InvoicingSettings): Promise<void> {
  const html = receiptHtml(sale, business, invoicing);
  if (window.novapos?.printReceipt) {
    await window.novapos.printReceipt(html); // Electron: silent to configured printer
    return;
  }
  const frame = document.createElement("iframe");
  frame.style.position = "fixed";
  frame.style.right = "100%";
  document.body.appendChild(frame);
  frame.contentDocument!.write(html);
  frame.contentDocument!.close();
  frame.contentWindow!.print();
  setTimeout(() => frame.remove(), 5000);
}
