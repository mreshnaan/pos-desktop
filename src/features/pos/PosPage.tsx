import { useEffect, useState } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";
import { toast } from "sonner";
import { customersRepo } from "@/data/repositories/customers";
import { productsRepo } from "@/data/repositories/products";
import { quotationsRepo } from "@/data/repositories/quotations";
import { settingsRepo } from "@/data/repositories/settings";
import { salesRepo } from "@/data/repositories/sales";
import {
  DEFAULT_BUSINESS,
  DEFAULT_INVOICING,
  type BusinessSettings,
  type CustomerDoc,
  type InvoicingSettings,
  type ProductDoc,
} from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { useAuth } from "@/auth/AuthProvider";
import { Button } from "@/components/ui/button";
import { SearchCombobox } from "@/ui/SearchCombobox";
import { printReceipt } from "@/invoicing/printService";
import { cartTotals, useCartStore } from "./cartStore";
import { ProductSearch } from "./ProductSearch";
import { CartTable } from "./CartTable";
import { TotalsPanel } from "./TotalsPanel";
import { PaymentDialog, type PaymentResult } from "./PaymentDialog";

export default function PosPage() {
  const { uid } = useAuth();
  const nav = useNavigate();
  const cart = useCartStore();
  const [invoicing, setInvoicing] = useState<InvoicingSettings>(DEFAULT_INVOICING);
  const [business, setBusiness] = useState<BusinessSettings>(DEFAULT_BUSINESS);
  const [payOpen, setPayOpen] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => settingsRepo.watchInvoicing(setInvoicing), []);
  useEffect(() => settingsRepo.watchBusiness(setBusiness), []);

  const [searchParams, setSearchParams] = useSearchParams();
  const [fromQuotationId, setFromQuotationId] = useState<string | null>(null);

  useEffect(() => {
    const fromQuotation = searchParams.get("fromQuotation");
    if (!fromQuotation) return;
    void (async () => {
      const quote = await quotationsRepo.get(fromQuotation);
      if (!quote) {
        toast.error("Could not find that quotation");
        return;
      }
      cart.clear();
      for (const line of quote.lines) {
        const product = await productsRepo.get(line.productId);
        if (product) cart.addProduct(product, line.qty);
      }
      if (quote.customerId) {
        const customer = await customersRepo.searchByName(quote.customerName ?? "");
        const match = customer.find((c) => c.id === quote.customerId);
        if (match) cart.setCustomer(match);
      }
      setFromQuotationId(quote.id);
      const next = new URLSearchParams(searchParams);
      next.delete("fromQuotation");
      setSearchParams(next, { replace: true });
    })();
  }, [searchParams]);

  useEffect(() => {
    const h = (e: KeyboardEvent) => {
      if (e.key === "F9" && cart.lines.length > 0) {
        e.preventDefault();
        setPayOpen(true);
      }
      if (e.key === "F2") {
        e.preventDefault();
        document.querySelector<HTMLInputElement>("input[placeholder^='Scan']")?.focus();
      }
    };
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, [cart.lines.length]);

  const taxRatePct = invoicing.taxEnabled ? invoicing.taxRatePct : null;
  const totals = cartTotals(cart, taxRatePct);

  function guardStock(p: WithId<ProductDoc>) {
    const inCart = cart.lines.find((l) => l.productId === p.id)?.qty ?? 0;
    if (inCart + 1 > p.stockQty) toast.warning(`${p.name}: only ${p.stockQty} in stock`);
    cart.addProduct(p);
  }

  async function complete(r: PaymentResult) {
    if (busy) return;
    setBusy(true);
    try {
      const commit = salesRepo.commitSale({
        lines: cart.lines,
        type: cart.customer?.type ?? "retail",
        customer: cart.customer,
        invoiceDiscount: cart.invoiceDiscount,
        taxRatePct,
        paidCents: r.paidCents,
        paymentMethod: r.method,
        cashierUid: uid!,
        prefix: invoicing.prefix,
      });
      // Offline-safe: don't hang on server ack — the local queue is durable.
      const result = await Promise.race([
        commit,
        new Promise<null>((res) => setTimeout(() => res(null), 1500)),
      ]);
      const msg = result ? `Invoice ${result.invoiceNo} saved` : "Sale saved (queued offline)";
      toast.success(
        msg,
        result
          ? {
              action: {
                label: "Receipt",
                onClick: () => {
                  // Lazy fetch: don't block the success toast on a round-trip, and don't
                  // reconstruct the SaleDoc client-side (commitSale's assembly — totals,
                  // invoice numbering — mutates local device-sequence state and would drift
                  // out of sync if duplicated here). The write just succeeded, so this reads
                  // back from the local SQLite pool directly (no network round-trip either way),
                  // which resolves fast regardless of connectivity.
                  void (async () => {
                    const sale = await salesRepo.get(result.id);
                    if (sale) void printReceipt(sale, business, invoicing);
                    else toast.error("Could not find that invoice to print");
                  })();
                },
              },
            }
          : undefined,
      );
      cart.clear();
      setPayOpen(false);
      if (result) nav(`/invoices?justSold=${result.id}`);
      if (result && fromQuotationId) {
        await quotationsRepo.convertToSale(fromQuotationId, result.id);
        setFromQuotationId(null);
      }
    } catch (e) {
      toast.error(`Sale failed: ${String(e)}`);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="grid grid-cols-[1fr_290px] gap-4">
      <div className="space-y-3">
        <ProductSearch onPick={guardStock} />
        <CartTable lines={cart.lines} />
      </div>
      <div className="space-y-4 rounded border bg-card p-3">
        <SearchCombobox<WithId<CustomerDoc>>
          value={cart.customer}
          onSelect={(c) => cart.setCustomer(c)}
          search={(prefix) => customersRepo.searchByName(prefix)}
          getLabel={(c) => `${c.name} (${c.type})`}
          placeholder="Search customer…"
          allowClear
        />
        <TotalsPanel
          totals={totals}
          invoiceDiscount={cart.invoiceDiscount}
          onInvoiceDiscount={cart.setInvoiceDiscount}
          taxRatePct={taxRatePct}
        />
        <Button
          className="w-full"
          size="lg"
          disabled={cart.lines.length === 0 || busy}
          onClick={() => setPayOpen(true)}
        >
          Pay (F9)
        </Button>
      </div>
      <PaymentDialog
        open={payOpen}
        onClose={() => setPayOpen(false)}
        grandTotalCents={totals.grandTotalCents}
        hasCustomer={!!cart.customer}
        onConfirm={complete}
      />
    </div>
  );
}
