import { useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";
import { toast } from "sonner";
import { customersRepo } from "@/data/repositories/customers";
import { settingsRepo } from "@/data/repositories/settings";
import { salesRepo } from "@/data/repositories/sales";
import {
  DEFAULT_INVOICING,
  type CustomerDoc,
  type InvoicingSettings,
  type ProductDoc,
} from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { useAuth } from "@/auth/AuthProvider";
import { Button } from "@/components/ui/button";
import { SearchCombobox } from "@/ui/SearchCombobox";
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
  const [payOpen, setPayOpen] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => settingsRepo.watchInvoicing(setInvoicing), []);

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
      // If the 1.5s timeout wins the race below, `commit` keeps running in the background;
      // a later rejection would otherwise be an unhandled promise rejection. This extra
      // subscriber doesn't affect which promise wins the race — Promise.race still settles
      // on whichever of `commit`/timeout resolves or rejects first, and the outer catch
      // still sees a real commitSale failure whenever it wins the race before the timeout.
      commit.catch(() => {});
      // Offline-safe: don't hang on server ack — the local queue is durable.
      const result = await Promise.race([
        commit,
        new Promise<null>((res) => setTimeout(() => res(null), 1500)),
      ]);
      toast.success(result ? `Invoice ${result.invoiceNo} saved` : "Sale saved (queued offline)");
      cart.clear();
      setPayOpen(false);
      if (result) nav(`/invoices?justSold=${result.id}`);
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
      <div className="space-y-4 rounded border bg-white p-3">
        <SearchCombobox<WithId<CustomerDoc>>
          value={cart.customer}
          onSelect={(c) => cart.setCustomer(c)}
          search={(prefix) => customersRepo.searchByName(prefix)}
          getLabel={(c) => `${c.name} (${c.type})`}
          placeholder="Walk-in customer"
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
