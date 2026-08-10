import { useMemo, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useQueryClient } from "@tanstack/react-query";
import { quotationsRepo } from "@/data/repositories/quotations";
import { useBusinessSettings, useInvoicingSettings } from "@/data/repositories/settings";
import { type QuotationDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { DataTable } from "@/ui/DataTable";
import { useInfiniteList } from "@/data/useInfiniteList";
import { downloadQuotationPdf } from "@/invoicing/printService";
import { buildQuotationColumns } from "./quotationColumns";
import { QuotationFormDialog } from "./QuotationFormDialog";

export default function QuotationsPage() {
  const qc = useQueryClient();
  const nav = useNavigate();
  const [viewing, setViewing] = useState<WithId<QuotationDoc> | null>(null);
  const [formOpen, setFormOpen] = useState(false);
  const business = useBusinessSettings();
  const invoicing = useInvoicingSettings();

  const paged = useInfiniteList(["quotations"], (after) => quotationsRepo.listPage({}, after));
  const invalidate = () => void qc.invalidateQueries({ queryKey: ["quotations"] });

  const columns = useMemo(
    () =>
      buildQuotationColumns({
        onView: (r) => setViewing(r),
        onConvert: (r) => nav(`/pos?fromQuotation=${r.id}`),
      }),
    [nav],
  );

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-4">
        <h1 className="text-xl font-bold">Quotations</h1>
        <div className="flex gap-2">
          <Button onClick={() => setFormOpen(true)}>New quotation</Button>
          <Button variant="outline" onClick={invalidate}>
            Refresh
          </Button>
        </div>
      </div>
      <DataTable
        columns={columns}
        data={paged.rows}
        onEndReached={() => {
          if (paged.hasNextPage && !paged.isFetchingNextPage) void paged.fetchNextPage();
        }}
        loadingMore={paged.isFetchingNextPage}
      />
      <QuotationFormDialog open={formOpen} onClose={() => setFormOpen(false)} onSaved={invalidate} />
      {viewing && (
        <Button
          variant="outline"
          onClick={() => void downloadQuotationPdf(viewing, business, invoicing)}
        >
          Download PDF
        </Button>
      )}
    </div>
  );
}
