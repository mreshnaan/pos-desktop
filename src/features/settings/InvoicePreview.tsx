import { useEffect, useState } from "react";
import pdfMake from "pdfmake/build/pdfmake";
// Side-effect import -- registers the Roboto/Serif fonts pdfMake.createPdf
// below needs. Previously this only worked because App.tsx's static import
// chain (App.tsx -> InvoicesPage.tsx -> printService.ts -> pdf.ts) happened
// to load it first; that's an implicit, easily-broken coupling (e.g. by a
// future route-level code-split), not a guarantee. Import it directly.
import "@/invoicing/pdf";
import type { BusinessSettings, InvoicingSettings } from "@/data/schemas";
import { TEMPLATES } from "@/invoicing/templates";
import { SAMPLE_SALE, SAMPLE_CASHIER_NAME } from "@/invoicing/sampleData";
import { useDebounced } from "@/ui/useDebounced";

export function InvoicePreview({
  invoicing,
  business,
}: {
  invoicing: InvoicingSettings;
  business: BusinessSettings;
}) {
  const [dataUrl, setDataUrl] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  // Debounced so rapid edits (e.g. dragging the color picker) don't
  // regenerate the PDF on every intermediate value.
  const debounced = useDebounced(invoicing, 300);

  useEffect(() => {
    // Each render is a real async pdfmake call with no fixed duration --
    // an older request can resolve after a newer one if the newer render
    // happens to be slower (a heavier template, an embedded logo image,
    // etc.), and without this guard its stale result would silently
    // overwrite the correct, already-displayed newer preview. `cancelled`
    // is this specific effect run's own closure variable, flipped by its
    // cleanup function the moment a newer run starts -- the standard React
    // pattern for discarding out-of-order async results.
    let cancelled = false;
    setFailed(false);
    try {
      const def = TEMPLATES[debounced.template](SAMPLE_SALE, business, debounced, SAMPLE_CASHIER_NAME, "invoice");
      const pdfDoc = pdfMake.createPdf(def);
      // Installed pdfmake (0.3.11, same version pdf.ts targets) returns a
      // Promise here rather than taking a callback -- see pdf.ts's comment
      // on the same version mismatch for addVirtualFileSystem/addFonts.
      pdfDoc
        .getDataUrl()
        .then((url: string) => {
          if (!cancelled) setDataUrl(url);
        })
        .catch(() => {
          if (!cancelled) setFailed(true);
        });
    } catch {
      setFailed(true);
    }
    return () => {
      cancelled = true;
    };
  }, [debounced, business]);

  if (failed) {
    return <p className="text-sm text-muted-foreground">Preview unavailable</p>;
  }
  if (!dataUrl) {
    return <p className="text-sm text-muted-foreground">Generating preview…</p>;
  }
  return <iframe title="Invoice preview" src={dataUrl} className="h-[600px] w-full rounded border" />;
}
