import { useEffect, useState } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";
import { toast } from "sonner";
import { customersRepo } from "@/data/repositories/customers";
import { productsRepo } from "@/data/repositories/products";
import { quotationsRepo } from "@/data/repositories/quotations";
import { useBusinessSettings, useInvoicingSettings } from "@/data/repositories/settings";
import { salesRepo } from "@/data/repositories/sales";
import { type CustomerDoc, type ProductDoc } from "@/data/schemas";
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

function stockShortage(name: string, stockQty: number, wantQty: number): string | null {
  if (stockQty <= 0) return `${name} is out of stock`;
  if (wantQty > stockQty) return `${name}: only ${stockQty} in stock`;
  return null;
}

export default function PosPage() {
  const { uid } = useAuth();
  const nav = useNavigate();
  const cart = useCartStore();
  const invoicing = useInvoicingSettings();
  const business = useBusinessSettings();
  const [payOpen, setPayOpen] = useState(false);
  const [busy, setBusy] = useState(false);

  const [searchParams, setSearchParams] = useSearchParams();
  const [fromQuotationId, setFromQuotationId] = useState<string | null>(null);
  const [stockByProduct, setStockByProduct] = useState<Record<string, number>>({});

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
        if (product) {
          const shortage = stockShortage(product.name, product.stockQty, line.qty);
          if (shortage) toast.warning(shortage);
          setStockByProduct((s) => ({ ...s, [product.id]: product.stockQty }));
          cart.addProduct(product, line.qty);
        }
      }
      if (quote.customerId) {
        const customer = await customersRepo.searchByName(quote.customerName ?? "");
        const match = customer.find((c) => c.id === quote.customerId);
        if (match) cart.setCustomer(match);
      }
      // setCustomer re-prices lines to the *current* catalog price -- restore
      // the quoted price/discount after, so the cashier honors what the
      // customer was actually quoted, not today's catalog price.
      for (const line of quote.lines) {
        cart.setUnitPrice(line.productId, line.unitPriceCents);
        if (line.discount) cart.setLineDiscount(line.productId, line.discount);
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
    const shortage = stockShortage(p.name, p.stockQty, inCart + 1);
    setStockByProduct((s) => ({ ...s, [p.id]: p.stockQty }));
    if (shortage) {
      toast.error(shortage);
      return;
    }
    cart.addProduct(p);
  }

  async function complete(r: PaymentResult) {
    if (busy) return;
    setBusy(true);
    let result: { id: string; invoiceNo: string } | null = null;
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
      result = await Promise.race([commit, new Promise<null>((res) => setTimeout(() => res(null), 1500))]);
      const msg = result ? `Invoice ${result.invoiceNo} saved` : "Sale saved (queued offline)";
      toast.success(
        msg,
        result
          ? {
              action: {
                label: "Receipt",
                onClick: () => {
                  // Re-fetch rather than reuse local data -- commitSale's
                  // assembly mutates device-sequence state.
                  void (async () => {
                    const sale = await salesRepo.get(result!.id);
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
    } catch (e) {
      toast.error(`Sale failed: ${String(e)}`);
      setBusy(false);
      return;
    }
    // Sale already committed above -- a failure here isn't "Sale failed".
    if (result && fromQuotationId) {
      try {
        await quotationsRepo.convertToSale(fromQuotationId, result.id);
      } catch (e) {
        toast.error(`Sale saved, but the quotation could not be marked converted: ${String(e)}`);
      }
      setFromQuotationId(null);
    }
    setBusy(false);
  }

  return (
    <div className="grid grid-cols-[1fr_290px] gap-4">
      <div className="space-y-3">
        <ProductSearch onPick={guardStock} />
        <CartTable lines={cart.lines} stockByProduct={stockByProduct} />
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
