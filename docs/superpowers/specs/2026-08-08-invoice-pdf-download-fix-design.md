# Invoice A4 PDF Download Fix — Design

## Context

`InvoicesPage.tsx`'s "A4 Invoice (PDF)" button calls `downloadInvoicePdf` (`src/invoicing/printService.ts`), which calls `downloadPdf` (`src/invoicing/pdf.ts`), which calls `pdfMake.createPdf(def).download(filename)`. pdfmake's `.download()` is backed by its bundled FileSaver.js (confirmed by reading `node_modules/pdfmake/build/pdfmake.js`): it builds a `Blob`, creates an `<a>` element, sets `a.download = filename`, sets `a.href` to a `URL.createObjectURL(blob)` result, and clicks it.

Reported symptom (screenshot-confirmed by the user): the file that actually lands in the Windows Downloads folder is named with a random UUID-like string, not `INV-260808-E004.pdf` as intended. The user confirmed directly that the *saved file itself* has the wrong name — not just a transient display in the WebView2 "Downloads" flyout UI.

This exact download path was exercised by `e2e/specs/09-invoice-customization.spec.ts` (part of the invoice-template-customization work merged earlier the same day) and passed reliably, asserting `download.suggestedFilename()).toMatch(/^INV-.*\.pdf$/)`. This is not a contradiction: Playwright's `page.waitForEvent("download")` + `download.saveAs(path)` intercepts the download at the CDP/browser-process level and writes the blob to a path Playwright itself controls — it never exercises WebView2's actual native "auto-save to the real Downloads folder" code path a non-automated user hits. `suggestedFilename()` reflects what the anchor's `download` attribute *asked for*, not what WebView2's native download manager actually *did* with it. The two are different code paths, so this class of bug is a structural blind spot in the existing e2e coverage, not a regression the suite should have caught.

This project has zero official Tauri plugins installed (`grep -i "plugin-" package.json src-tauri/Cargo.toml` returns nothing) — every existing feature (backup/restore, settings, etc.) is a bespoke `#[tauri::command]` doing direct `std::fs` I/O. The fix below follows that same established pattern rather than introducing `@tauri-apps/plugin-fs`/`plugin-dialog` as new infrastructure this codebase has never needed before.

## Goals

1. The A4 invoice PDF download reliably lands in the user's real Windows Downloads folder, named `<invoiceNo>.pdf`, with no native "Save As" dialog (one click, matches the original intended UX).
2. If a file with that exact name already exists (e.g. re-downloading the same invoice, or two invoices that happen to share a number across environments), the new file gets a distinguishing suffix — `INV-XXX (1).pdf`, `INV-XXX (2).pdf`, etc. — rather than silently overwriting or failing.
3. The user gets clear success/failure feedback in-app (a toast), replacing the browser's own now-unreliable download indicator.
4. New e2e coverage that reads the file from the *real* Downloads folder afterward (not `download.saveAs()`'s Playwright-redirected path), so this specific blind spot can't silently recur.

## Non-goals

- No native "Save As" dialog / no letting the user choose the destination folder each time — confirmed with the user, auto-save to Downloads is the desired behavior.
- No print-preview dialog for the A4 PDF (matching the Thermal receipt's `window.print()` flow) — the user explicitly said not to add this; this spec is scoped to fixing the existing download, nothing else.
- No changes to the Thermal receipt path (`receipt.ts`/`printReceipt`) — it uses an iframe + `window.print()`, not a blob download, and isn't affected by this bug class.
- No changes to `printInvoicePdf` (the existing, currently-unused `openPdf`-based print flow) — out of scope, not touched.
- No new Tauri plugins (`plugin-fs`, `plugin-dialog`) — a bespoke command matches this codebase's existing convention and avoids introducing new capability-permission infrastructure for a single use case.
- No new Cargo dependency for base64 — PDF sizes here are modest (tens of KB), so passing raw bytes as a `Vec<u8>` over Tauri's standard JSON-serialized `invoke` is simple and sufficient; base64 encoding would only add a dependency for no real benefit at this size.

## Design

### 1. Backend: `save_bytes_to_downloads` command

New file `src-tauri/src/commands/files.rs` (no existing module owns generic "write a file the user asked for" — this is a new, small, reusable concern, not invoice-specific):

```rust
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

// Takes a plain `&Path` rather than an `AppHandle` so it's testable with
// `tempfile::tempdir()`, matching backup.rs's established do_*-function /
// #[tauri::command]-wrapper split.
//
// If `filename` already exists in `dir`, appends " (1)", " (2)", etc.
// before the extension until an unused name is found -- matches Windows'
// own familiar duplicate-file convention, so a re-downloaded invoice never
// silently overwrites or fails.
pub(crate) fn do_save_bytes_to_downloads(dir: &Path, bytes: &[u8], filename: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;

    let path = Path::new(filename);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("pdf");

    let mut candidate = dir.join(filename);
    let mut n = 1;
    while candidate.exists() {
        candidate = dir.join(format!("{stem} ({n}).{ext}"));
        n += 1;
    }

    std::fs::write(&candidate, bytes)?;
    Ok(candidate)
}

// Resolves the OS Downloads folder via Tauri's core path resolver
// (app_handle.path().download_dir()) -- this is core Tauri API, not a
// plugin, the same family as the app_data_dir()/current_exe() calls
// already used elsewhere in this codebase (db.rs, backup.rs).
#[tauri::command]
pub fn save_bytes_to_downloads(app_handle: AppHandle, bytes: Vec<u8>, filename: String) -> Result<String, String> {
    let dir = app_handle.path().download_dir().map_err(|e| e.to_string())?;
    let path = do_save_bytes_to_downloads(&dir, &bytes, &filename).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}
```

Registered in `src-tauri/src/lib.rs`'s `invoke_handler!` list (alongside the other `commands::*` entries) and `mod commands;`'s module tree already re-exports sibling command modules the same way `commands::backup::*` does today.

No `require_admin`/session gating: every other user (not just admins) can already download their own invoices via the existing (broken) path — this preserves that.

### 2. Frontend: `printService.ts`

```typescript
import { invoke } from "@tauri-apps/api/core";
import { toast } from "sonner";
import type { BusinessSettings, InvoicingSettings, SaleDoc } from "@/data/schemas";
import { openPdf } from "./pdf";
import pdfMake from "pdfmake/build/pdfmake";
import { TEMPLATES } from "./templates";
import { receiptHtml } from "./receipt";

export async function downloadInvoicePdf(
  sale: SaleDoc,
  business: BusinessSettings,
  invoicing: InvoicingSettings,
  cashierName: string | undefined,
): Promise<void> {
  const filename = `${sale.invoiceNo}.pdf`;
  try {
    const def = TEMPLATES[invoicing.template](sale, business, invoicing, cashierName);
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
```

`getBuffer()` is pdfmake's own documented API (`Promise<Buffer>`, confirmed by reading the installed `pdfmake@0.3.11`'s bundled source — the same file already empirically verified for `getDataUrl()`'s Promise-based signature during the invoice-template-customization work). `Array.from(buffer)` converts it to a plain `number[]`, which Tauri's `invoke` JSON-serializes into the `Vec<u8>` parameter automatically -- no manual base64 encoding needed.

`downloadInvoicePdf`'s signature changes from `void` to `Promise<void>` (it's now genuinely async, not fire-and-forget) — its one call site (`InvoicesPage.tsx`'s button `onClick`) needs `void downloadInvoicePdf(...)` or an `async` handler, matching how this codebase already handles other async button handlers (e.g. the existing mutation-based buttons elsewhere in the same file).

### 3. Testing

- **Backend**: new `src-tauri/src/commands/files_test.rs` (matching the established `#[path = "..._test.rs"] mod tests` convention used by `backup.rs`) — tests: writes to a fresh temp "Downloads" dir correctly; a second write with the same filename gets ` (1)` appended; a third gets ` (2)`; writing succeeds even when the directory doesn't exist yet (`create_dir_all`). Directory is parameterized via a plain `&Path` (not `AppHandle`) in the underlying `do_save_bytes_to_downloads` helper, matching `backup.rs`'s established `do_*`-function/`#[tauri::command]`-wrapper split so it's testable with `tempdir()` without a running Tauri app.
- **Frontend**: `printService.test.ts` (new, or extend an existing test file if one already covers this module) mocks `@tauri-apps/api/core`'s `invoke` and pdfmake, asserting `downloadInvoicePdf` calls `invoke("save_bytes_to_downloads", { bytes: [...], filename: "INV-XXX.pdf" })` and shows the success toast; a second test asserts the error toast path when `invoke` rejects.
- **e2e**: extend `e2e/specs/09-invoice-customization.spec.ts`'s existing download assertion (or add a new one) to, after the download completes, read the file from the *actual* resolved Downloads folder (Tauri's `download_dir()` on Windows resolves to `%USERPROFILE%\Downloads` — the e2e spec can compute this the same way, or read back the `savedPath` the command returns via the app's own success toast text) and assert its `%PDF` magic-byte header, rather than relying solely on `download.saveAs()`'s Playwright-redirected copy — closing the exact blind spot that let this bug ship unnoticed.
