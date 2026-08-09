import { invoke } from "@tauri-apps/api/core";
import { toast } from "sonner";
import type { BusinessSettings, InvoicingSettings, QuotationDoc, SaleDoc } from "@/data/schemas";
import pdfMake from "pdfmake/build/pdfmake";
// openPdf also registers pdfMake's fonts as a side effect (see pdf.ts).
import { openPdf } from "./pdf";
import { TEMPLATES } from "./templates";
import { quotationToPrintable } from "./templates/shared";
import { receiptHtml } from "./receipt";

export async function downloadInvoicePdf(
  sale: SaleDoc,
  business: BusinessSettings,
  invoicing: InvoicingSettings,
  cashierName: string | undefined,
): Promise<void> {
  const filename = `${sale.invoiceNo}.pdf`;
  try {
    const def = TEMPLATES[invoicing.template](sale, business, invoicing, cashierName, "invoice");
    const buffer = await pdfMake.createPdf(def).getBuffer();
    const savedPath = await invoke<string>("save_bytes_to_downloads", {
      bytes: Array.from(buffer),
      filename,
    });
    toast.success(`Saved ${savedPath}`);
  } catch (e) {
    toast.error(`Failed to save invoice PDF: ${e instanceof Error ? e.message : String(e)}`);
  }
}
export function printInvoicePdf(
  sale: SaleDoc,
  business: BusinessSettings,
  invoicing: InvoicingSettings,
  cashierName: string | undefined,
): void {
  openPdf(TEMPLATES[invoicing.template](sale, business, invoicing, cashierName, "invoice"));
}

export async function downloadQuotationPdf(
  quote: QuotationDoc,
  business: BusinessSettings,
  invoicing: InvoicingSettings,
): Promise<void> {
  const filename = `${quote.quoteNo}.pdf`;
  try {
    const def = TEMPLATES[invoicing.template](quotationToPrintable(quote), business, invoicing, undefined, "quotation");
    const buffer = await pdfMake.createPdf(def).getBuffer();
    const savedPath = await invoke<string>("save_bytes_to_downloads", {
      bytes: Array.from(buffer),
      filename,
    });
    toast.success(`Saved ${savedPath}`);
  } catch (e) {
    toast.error(`Failed to save quotation PDF: ${e instanceof Error ? e.message : String(e)}`);
  }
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
