# Invoice A4 PDF Download Fix Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the "A4 Invoice (PDF)" download reliably save a correctly-named file to the user's real Windows Downloads folder, replacing the current browser-blob-download approach (confirmed broken: files land with a random UUID name) with a bespoke Tauri command that writes the PDF bytes directly to disk.

**Architecture:** A new backend command (`save_bytes_to_downloads`) resolves the OS Downloads folder via Tauri's core path resolver and writes bytes there, auto-suffixing `(1)`, `(2)`, etc. on a name collision. The frontend gets the PDF's raw bytes from pdfmake's own `getBuffer()` API and invokes that command instead of pdfmake's unreliable browser-download helper.

**Tech Stack:** Rust (Tauri v2, `std::fs`), TypeScript/React, pdfmake, `@tauri-apps/api/core`'s `invoke`.

## Global Constraints

- No native "Save As" dialog — auto-save to Downloads, one click, matching the original intended UX (spec Goal 1, user-confirmed).
- Name collisions get a numeric suffix (`INV-XXX (1).pdf`, `INV-XXX (2).pdf`, ...) — never silently overwrite, never fail (spec Goal 2, user-confirmed).
- No new Tauri plugins (`plugin-fs`, `plugin-dialog`) and no new Cargo dependency for base64 — a bespoke command using `Vec<u8>` over standard `invoke` matches this codebase's existing all-bespoke-commands convention (spec Non-goals).
- The Thermal receipt path, `printInvoicePdf`, and the A4 PDF's actual visual template are untouched — this plan only changes how the already-generated PDF bytes get from memory onto disk (spec Non-goals).
- Backend test file follows the established `do_*`-function / `#[tauri::command]`-thin-wrapper split (so the core logic is testable with `tempfile::tempdir()` without a running Tauri app), matching `backup.rs`'s convention exactly.

---

### Task 1: Backend `save_bytes_to_downloads` command

**Files:**
- Create: `src-tauri/src/commands/files.rs`
- Create: `src-tauri/src/commands/files_test.rs`
- Modify: `src-tauri/src/commands/mod.rs` (add `pub mod files;`)
- Modify: `src-tauri/src/lib.rs` (register the command in `invoke_handler!`)

**Interfaces:**
- Produces: `pub(crate) fn do_save_bytes_to_downloads(dir: &Path, bytes: &[u8], filename: &str) -> std::io::Result<PathBuf>` and `#[tauri::command] pub fn save_bytes_to_downloads(app_handle: AppHandle, bytes: Vec<u8>, filename: String) -> Result<String, String>`. Task 2 consumes the command by its string name `"save_bytes_to_downloads"` via `invoke`, with args `{ bytes: number[], filename: string }`, returning the saved path as a `string`.

- [ ] **Step 1: Write the failing tests**

Create `src-tauri/src/commands/files_test.rs`:
```rust
#![cfg(test)]

use super::*;
use tempfile::tempdir;

#[test]
fn save_writes_the_file_with_the_given_name() {
    let dir = tempdir().unwrap();

    let path = do_save_bytes_to_downloads(dir.path(), b"hello", "invoice.pdf").unwrap();

    assert_eq!(path, dir.path().join("invoice.pdf"));
    assert_eq!(std::fs::read(&path).unwrap(), b"hello");
}

#[test]
fn save_appends_a_numeric_suffix_when_the_filename_already_exists() {
    let dir = tempdir().unwrap();
    do_save_bytes_to_downloads(dir.path(), b"first", "invoice.pdf").unwrap();

    let path = do_save_bytes_to_downloads(dir.path(), b"second", "invoice.pdf").unwrap();

    assert_eq!(path, dir.path().join("invoice (1).pdf"));
    assert_eq!(std::fs::read(&path).unwrap(), b"second");
    // The original file must be untouched, not overwritten.
    assert_eq!(std::fs::read(dir.path().join("invoice.pdf")).unwrap(), b"first");
}

#[test]
fn save_appends_the_next_suffix_when_multiple_numbered_files_already_exist() {
    let dir = tempdir().unwrap();
    do_save_bytes_to_downloads(dir.path(), b"a", "invoice.pdf").unwrap();
    do_save_bytes_to_downloads(dir.path(), b"b", "invoice.pdf").unwrap();

    let path = do_save_bytes_to_downloads(dir.path(), b"c", "invoice.pdf").unwrap();

    assert_eq!(path, dir.path().join("invoice (2).pdf"));
}

#[test]
fn save_creates_the_directory_if_it_doesnt_exist() {
    let parent = tempdir().unwrap();
    let dir = parent.path().join("does-not-exist-yet");

    let path = do_save_bytes_to_downloads(&dir, b"data", "invoice.pdf").unwrap();

    assert!(path.exists());
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cd src-tauri && cargo test --lib files_test`
Expected: FAIL to compile — `error[E0432]: unresolved import` or `cannot find function \`do_save_bytes_to_downloads\`` (the module and function don't exist yet).

- [ ] **Step 3: Implement `files.rs`**

Create `src-tauri/src/commands/files.rs`:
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
//
// No require_admin/session gating: every user can already download their
// own invoices via the existing (broken) path -- this preserves that.
#[tauri::command]
pub fn save_bytes_to_downloads(app_handle: AppHandle, bytes: Vec<u8>, filename: String) -> Result<String, String> {
    let dir = app_handle.path().download_dir().map_err(|e| e.to_string())?;
    let path = do_save_bytes_to_downloads(&dir, &bytes, &filename).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

#[cfg(test)]
#[path = "files_test.rs"]
mod tests;
```

- [ ] **Step 4: Register the module**

In `src-tauri/src/commands/mod.rs`, add `pub mod files;` in alphabetical order:
```rust
pub mod backup;
pub mod categories;
pub mod customers;
pub mod devices;
pub mod files;
pub mod products;
pub mod purchases;
pub mod remote_config;
pub mod reports;
pub mod sales;
pub mod settings;
pub mod suppliers;
pub mod sync;
pub mod users;
```

- [ ] **Step 5: Register the command with Tauri**

In `src-tauri/src/lib.rs`, add `commands::files::save_bytes_to_downloads,` to the `tauri::generate_handler![...]` list (alongside the other `commands::*` entries, e.g. right after `commands::devices::claim_device_code,`):
```rust
            commands::devices::claim_device_code,
            commands::files::save_bytes_to_downloads,
            commands::reports::get_summary_range,
```

- [ ] **Step 6: Run tests to verify they pass**

Run: `cd src-tauri && cargo test --lib files_test`
Expected: PASS — 4 tests (`save_writes_the_file_with_the_given_name`, `save_appends_a_numeric_suffix_when_the_filename_already_exists`, `save_appends_the_next_suffix_when_multiple_numbered_files_already_exist`, `save_creates_the_directory_if_it_doesnt_exist`).

- [ ] **Step 7: Run the full backend suite**

Run: `cd src-tauri && cargo test --lib -- --test-threads=1`
Expected: all tests pass (170 or 171 pre-existing, depending on whether this worktree already has other in-flight backend changes, plus these 4 new ones). `cargo build --lib` is clean with 0 warnings.

- [ ] **Step 8: Commit**

```bash
git add src-tauri/src/commands/files.rs src-tauri/src/commands/files_test.rs src-tauri/src/commands/mod.rs src-tauri/src/lib.rs
git commit -m "feat(desktop): add a save_bytes_to_downloads command for reliable native file saves"
```

---

### Task 2: Frontend — use the native save command for A4 PDF download

**Files:**
- Modify: `src/invoicing/printService.ts`
- Create: `src/invoicing/printService.test.ts`
- Modify: `src/features/invoices/InvoicesPage.tsx:137`
- Modify: `e2e/specs/09-invoice-customization.spec.ts` (strengthen the download assertion)

**Interfaces:**
- Consumes: Task 1's `"save_bytes_to_downloads"` Tauri command, invoked as `invoke<string>("save_bytes_to_downloads", { bytes: number[], filename: string })`, resolving to the saved file's full path as a string.

- [ ] **Step 1: Write the failing test**

Create `src/invoicing/printService.test.ts`:
```typescript
import { describe, expect, it, vi, beforeEach } from "vitest";
import { toast } from "sonner";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

const getBufferMock = vi.fn();
vi.mock("pdfmake/build/pdfmake", () => ({
  default: {
    createPdf: () => ({ getBuffer: getBufferMock }),
    addVirtualFileSystem: vi.fn(),
    addFonts: vi.fn(),
  },
}));
vi.mock("pdfmake/build/vfs_fonts", () => ({ default: {} }));

import { downloadInvoicePdf } from "./printService";
import { DEFAULT_INVOICING } from "@/data/schemas";

const SALE = {
  invoiceNo: "INV-260808-A001",
  type: "retail" as const,
  lines: [],
  subtotalCents: 0,
  lineDiscountCents: 0,
  invoiceDiscountCents: 0,
  discountTotalCents: 0,
  taxCents: 0,
  grandTotalCents: 0,
  currency: "LKR" as const,
  paidCents: 0,
  balanceCents: 0,
  paymentMethod: "cash" as const,
  status: "paid" as const,
  cashierUid: "u1",
  date: "2026-08-08T00:00:00.000Z",
};

describe("downloadInvoicePdf", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    getBufferMock.mockReset();
    vi.mocked(toast.success).mockReset();
    vi.mocked(toast.error).mockReset();
  });

  it("gets the PDF bytes from pdfmake and saves them via the native command", async () => {
    getBufferMock.mockResolvedValue(new Uint8Array([1, 2, 3]));
    invokeMock.mockResolvedValue("C:\\Users\\test\\Downloads\\INV-260808-A001.pdf");

    await downloadInvoicePdf(SALE, { name: "My Shop" }, DEFAULT_INVOICING, "Cashier One");

    expect(invokeMock).toHaveBeenCalledWith("save_bytes_to_downloads", {
      bytes: [1, 2, 3],
      filename: "INV-260808-A001.pdf",
    });
    expect(toast.success).toHaveBeenCalledWith("Saved C:\\Users\\test\\Downloads\\INV-260808-A001.pdf");
  });

  it("shows an error toast when the save fails", async () => {
    getBufferMock.mockResolvedValue(new Uint8Array([1]));
    invokeMock.mockRejectedValue(new Error("disk full"));

    await downloadInvoicePdf(SALE, { name: "My Shop" }, DEFAULT_INVOICING, "Cashier One");

    expect(toast.error).toHaveBeenCalledWith("Failed to save invoice PDF: disk full");
  });
});
```

- [ ] **Step 2: Run test to verify it fails**

Run: `npx vitest run src/invoicing/printService.test.ts`
Expected: FAIL — `invokeMock` is never called (current `downloadInvoicePdf` calls `downloadPdf`/pdfmake's browser `.download()`, not `invoke`).

- [ ] **Step 3: Implement the change**

In `src/invoicing/printService.ts`, replace the whole file:
```typescript
import { invoke } from "@tauri-apps/api/core";
import { toast } from "sonner";
import type { BusinessSettings, InvoicingSettings, SaleDoc } from "@/data/schemas";
import pdfMake from "pdfmake/build/pdfmake";
// Side-effect import -- registers the Roboto/Serif fonts pdfMake.createPdf
// needs (see pdf.ts). Still required here even though downloadInvoicePdf
// no longer calls pdf.ts's own downloadPdf() helper directly -- openPdf
// below (used by printInvoicePdf) still needs it, and importing it once
// here keeps the font registration guaranteed regardless of which
// function in this file runs first.
import { openPdf } from "./pdf";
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
```
(`downloadPdf` is no longer imported from `./pdf` here since `downloadInvoicePdf` no longer calls it — `openPdf` is still imported and used by the untouched `printInvoicePdf`.)

- [ ] **Step 4: Run test to verify it passes**

Run: `npx vitest run src/invoicing/printService.test.ts`
Expected: PASS — 2 tests.

- [ ] **Step 5: Update the call site**

In `src/features/invoices/InvoicesPage.tsx`, `downloadInvoicePdf` is now async, so its inline call must be explicitly voided to match the sibling `onPrintReceipt` handler's existing pattern and avoid an unhandled-promise lint warning. Change line 137 from:
```tsx
        onPrintA4={(s) => downloadInvoicePdf(s, business, invoicing, resolveCashierName(s.cashierUid))}
```
to:
```tsx
        onPrintA4={(s) => void downloadInvoicePdf(s, business, invoicing, resolveCashierName(s.cashierUid))}
```

- [ ] **Step 6: Run the full frontend suite and type-check**

Run: `npx vitest run`
Expected: all tests pass (174 or more pre-existing, plus the 2 new ones from this task).

Run: `npx tsc -p tsconfig.app.json --noEmit`
Expected: no errors.

- [ ] **Step 7: Strengthen the e2e download assertion**

In `e2e/specs/09-invoice-customization.spec.ts`, find the block that downloads the A4 PDF (currently uses `page.waitForEvent("download")` + `download.saveAs(savePath)` + reads bytes from `savePath`). This proved the PDF *content* is correct but — as this whole fix's design doc explains — never proved WebView2's own native download mechanism assigns the right *filename*, since Playwright's download interception bypasses that entirely. Add an additional assertion, after the existing download-and-read-bytes block, that the file also exists with the correct name in the real Downloads folder (not just Playwright's redirected `savePath`):
```ts
  // The existing download.saveAs(savePath) above proves the PDF content is
  // correct, but Playwright's download interception writes to a path IT
  // chooses -- it never exercises WebView2's own native "auto-save to the
  // real Downloads folder" mechanism a non-automated user actually hits.
  // That native path is exactly what silently saved files with a random
  // UUID name instead of the real invoice number before this fix -- assert
  // against the real folder so this specific blind spot can't recur
  // unnoticed.
  const realDownloadsDir = path.join(os.homedir(), "Downloads");
  const realPath = path.join(realDownloadsDir, download.suggestedFilename());
  await expect(async () => {
    expect(existsSync(realPath)).toBe(true);
  }).toPass({ timeout: 10_000, intervals: [500] });
  const realBytes = readFileSync(realPath);
  expect(realBytes.subarray(0, 4).toString("ascii")).toBe("%PDF");
```
This needs two additional imports at the top of the file: `import os from "os";` and `import path from "path";` (alongside the existing `import { readFileSync } from "fs";`, which becomes `import { readFileSync, existsSync } from "fs";`).

Also add cleanup so this test doesn't leave a stray file in the real Downloads folder on every run — after the existing PDF-content assertions, before the cleanup block that resets Invoicing settings:
```ts
  rmSync(realPath, { force: true });
```
(needs `rmSync` added to the same `fs` import: `import { readFileSync, existsSync, rmSync } from "fs";`).

- [ ] **Step 8: Run the e2e suite to confirm end to end**

Run: `npm run test:e2e -- --reporter=list`
Expected: all 11 specs pass, including the strengthened assertion in spec 09 — this is the first real proof (in the actual built app, not a unit test) that a file with the correct name now lands in the real Downloads folder.

- [ ] **Step 9: Commit**

```bash
git add src/invoicing/printService.ts src/invoicing/printService.test.ts src/features/invoices/InvoicesPage.tsx e2e/specs/09-invoice-customization.spec.ts
git commit -m "fix(desktop): save the A4 invoice PDF via a native command instead of an unreliable browser download"
```
