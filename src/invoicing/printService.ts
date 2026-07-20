import type { BusinessSettings, SaleDoc } from "@/data/schemas";
import { downloadPdf, openPdf } from "./pdf";
import { TEMPLATES, type TemplateId } from "./templates";
import { receiptHtml } from "./receipt";

export function downloadInvoicePdf(
  sale: SaleDoc,
  business: BusinessSettings,
  template: TemplateId,
): void {
  downloadPdf(TEMPLATES[template](sale, business), `${sale.invoiceNo}.pdf`);
}
export function printInvoicePdf(
  sale: SaleDoc,
  business: BusinessSettings,
  template: TemplateId,
): void {
  openPdf(TEMPLATES[template](sale, business));
}

export async function printReceipt(sale: SaleDoc, business: BusinessSettings): Promise<void> {
  const html = receiptHtml(sale, business);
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
