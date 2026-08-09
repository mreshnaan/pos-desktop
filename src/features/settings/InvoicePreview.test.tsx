import { describe, it, expect, vi } from "vitest";
import { render, waitFor } from "@testing-library/react";
import { InvoicePreview } from "./InvoicePreview";
import { DEFAULT_INVOICING } from "@/data/schemas";

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((r) => {
    resolve = r;
  });
  return { promise, resolve };
}

vi.mock("pdfmake/build/pdfmake", () => ({
  default: {
    createPdf: () => ({
      getDataUrl: () => Promise.resolve("data:application/pdf;base64,FAKE"),
    }),
    addVirtualFileSystem: vi.fn(),
    addFonts: vi.fn(),
  },
}));
vi.mock("pdfmake/build/vfs_fonts", () => ({ default: {} }));

describe("InvoicePreview", () => {
  it("renders an iframe with the generated PDF data URL", async () => {
    const { container } = render(
      <InvoicePreview invoicing={DEFAULT_INVOICING} business={{ name: "Nova Mart" }} />,
    );
    await waitFor(() => {
      const iframe = container.querySelector("iframe");
      expect(iframe?.getAttribute("src")).toBe("data:application/pdf;base64,FAKE");
    });
  });

  it("shows an unavailable message if PDF generation throws", async () => {
    const pdfMake = (await import("pdfmake/build/pdfmake")).default as any;
    pdfMake.createPdf = () => {
      throw new Error("boom");
    };
    const { findByText } = render(
      <InvoicePreview invoicing={DEFAULT_INVOICING} business={{ name: "Nova Mart" }} />,
    );
    expect(await findByText(/preview unavailable/i)).toBeInTheDocument();
  });

  it("ignores a stale render that resolves after a newer one (out-of-order async guard)", async () => {
    // Reproduces the real bug this branch found via e2e: switching settings
    // twice in quick succession starts two overlapping real pdfmake
    // renders. If the OLDER one takes longer and resolves after the NEWER
    // one, setDataUrl must not let it overwrite the already-correct newer
    // preview. Each call's getDataUrl() is independently controllable here
    // so the test can resolve them in the wrong order on purpose.
    const stale = deferred<string>();
    const fresh = deferred<string>();
    const pdfMake = (await import("pdfmake/build/pdfmake")).default as any;
    let callCount = 0;
    pdfMake.createPdf = () => {
      callCount += 1;
      return { getDataUrl: () => (callCount === 1 ? stale.promise : fresh.promise) };
    };

    // A stable reference across both renders -- the effect's dependency
    // array is [debounced, business], and a fresh object literal on every
    // JSX call would trigger an extra effect run purely from the business
    // reference changing, independent of the invoicing debounce this test
    // is deliberately controlling.
    const business = { name: "Nova Mart" };

    const { container, rerender } = render(<InvoicePreview invoicing={DEFAULT_INVOICING} business={business} />);
    // Let the first debounced effect (300ms) fire and call createPdf once.
    await waitFor(() => expect(callCount).toBe(1));

    rerender(<InvoicePreview invoicing={{ ...DEFAULT_INVOICING, template: "template3" }} business={business} />);
    // Let the second debounced effect fire and call createPdf a second time.
    await waitFor(() => expect(callCount).toBe(2));

    // Resolve out of order: the newer (second) request first, the stale
    // (first) request second -- exactly the ordering that broke the old code.
    fresh.resolve("data:application/pdf;base64,FRESH");
    await waitFor(() => {
      const iframe = container.querySelector("iframe");
      expect(iframe?.getAttribute("src")).toBe("data:application/pdf;base64,FRESH");
    });

    stale.resolve("data:application/pdf;base64,STALE");
    // Give the (now-cancelled) stale .then() a turn to run if it were going
    // to -- the assertion below is the actual regression check.
    await new Promise((r) => setTimeout(r, 50));
    const iframe = container.querySelector("iframe");
    expect(iframe?.getAttribute("src")).toBe("data:application/pdf;base64,FRESH");
  });
});
