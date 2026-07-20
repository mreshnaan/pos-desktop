import pdfMake from "pdfmake/build/pdfmake";
import pdfFonts from "pdfmake/build/vfs_fonts";
import type { TDocumentDefinitions, TVirtualFileSystem } from "pdfmake/interfaces";

// Verified empirically against the installed pdfmake@0.3.11 (see build/vfs_fonts.js,
// which ends in `module.exports = vfs`): the default export of `pdfmake/build/vfs_fonts`
// IS the vfs map itself (font filename -> base64), not `.vfs` or `.pdfMake.vfs` as in
// older versions. Fall back through the historical shapes first so this keeps working
// if the package changes again. Also: @types/pdfmake's `PdfMake` class has no settable
// `vfs` property (only `addVirtualFileSystem`), so `pdfMake.vfs = ...` doesn't type-check
// here even though it appears in older docs/tutorials — use the documented API instead.
const vfs = ((pdfFonts as any).pdfMake?.vfs ??
  (pdfFonts as any).vfs ??
  pdfFonts) as TVirtualFileSystem;
pdfMake.addVirtualFileSystem(vfs);

export function downloadPdf(def: TDocumentDefinitions, filename: string): void {
  pdfMake.createPdf(def).download(filename);
}
export function openPdf(def: TDocumentDefinitions): void {
  pdfMake.createPdf(def).print(); // opens browser print of the PDF
}
