import type { TDocumentDefinitions, TVirtualFileSystem } from "pdfmake/interfaces";
// Type-only import, erased at build time -- pdfmake's .d.ts only declares
// named exports, but the actual runtime module gets a synthetic `default`
// from the bundler's CJS interop (same mismatch worked around for vfs_fonts
// below). This gives the interop shape a name without pulling pdfmake in.
import type PdfMakeDefault from "pdfmake/build/pdfmake";

type PdfMake = typeof PdfMakeDefault;

// pdfmake plus its bundled + custom fonts is several MB -- loading it eagerly
// pulled that weight into every route's bundle even for sessions that never
// print. Loaded on first use instead; memoized so registration only runs
// once no matter how many call sites (pdf.ts, printService.ts,
// InvoicePreview.tsx) ask for it, and concurrent first calls share one load.
let pdfMakePromise: Promise<PdfMake> | null = null;

export function getPdfMake(): Promise<PdfMake> {
  if (!pdfMakePromise) pdfMakePromise = loadPdfMake();
  return pdfMakePromise;
}

async function loadPdfMake(): Promise<PdfMake> {
  const [
    pdfMakeModule,
    pdfFontsModule,
    { PT_SERIF_REGULAR_BASE64 },
    { PT_SERIF_BOLD_BASE64 },
    { MONTSERRAT_REGULAR_BASE64 },
    { MONTSERRAT_BOLD_BASE64 },
    { OPEN_SANS_REGULAR_BASE64 },
    { OPEN_SANS_BOLD_BASE64 },
    { GARET_REGULAR_BASE64 },
    { GARET_BOLD_BASE64 },
    { BRITTANY_BASE64 },
    { THE_BIGMAKER_BASE64 },
  ] = await Promise.all([
    import("pdfmake/build/pdfmake"),
    import("pdfmake/build/vfs_fonts"),
    import("./fonts/ptSerifBase64"),
    import("./fonts/ptSerifBoldBase64"),
    import("./fonts/montserratRegularBase64"),
    import("./fonts/montserratBoldBase64"),
    import("./fonts/openSansRegularBase64"),
    import("./fonts/openSansBoldBase64"),
    import("./fonts/garetRegularBase64"),
    import("./fonts/garetBoldBase64"),
    import("./fonts/brittanyBase64"),
    import("./fonts/theBigmakerBase64"),
  ]);

  const pdfMake = (pdfMakeModule as unknown as { default: PdfMake }).default;

  // Verified empirically against the installed pdfmake@0.3.11 (see build/vfs_fonts.js,
  // which ends in `module.exports = vfs`): the default export of `pdfmake/build/vfs_fonts`
  // IS the vfs map itself (font filename -> base64), not `.vfs` or `.pdfMake.vfs` as in
  // older versions. Fall back through the historical shapes first so this keeps working
  // if the package changes again. Also: @types/pdfmake's `PdfMake` class has no settable
  // `vfs` property (only `addVirtualFileSystem`), so `pdfMake.vfs = ...` doesn't type-check
  // here even though it appears in older docs/tutorials -- use the documented API instead.
  const pdfFonts = pdfFontsModule.default;
  const vfs = ((pdfFonts as any).pdfMake?.vfs ??
    (pdfFonts as any).vfs ??
    pdfFonts) as TVirtualFileSystem;
  pdfMake.addVirtualFileSystem({
    ...vfs,
    "PTSerif-Regular.ttf": PT_SERIF_REGULAR_BASE64,
    "PTSerif-Bold.ttf": PT_SERIF_BOLD_BASE64,
    "Montserrat-Regular.ttf": MONTSERRAT_REGULAR_BASE64,
    "Montserrat-Bold.ttf": MONTSERRAT_BOLD_BASE64,
    "OpenSans-Regular.ttf": OPEN_SANS_REGULAR_BASE64,
    "OpenSans-Bold.ttf": OPEN_SANS_BOLD_BASE64,
    "Garet-Regular.ttf": GARET_REGULAR_BASE64,
    "Garet-Bold.ttf": GARET_BOLD_BASE64,
    "Brittany.ttf": BRITTANY_BASE64,
    "TheBigmaker.ttf": THE_BIGMAKER_BASE64,
  });
  pdfMake.addFonts({
    Roboto: {
      normal: "Roboto-Regular.ttf",
      bold: "Roboto-Medium.ttf",
      italics: "Roboto-Italic.ttf",
      bolditalics: "Roboto-MediumItalic.ttf",
    },
    Serif: {
      normal: "PTSerif-Regular.ttf",
      bold: "PTSerif-Bold.ttf",
      // No italic/bold-italic PT Serif .ttf files are bundled (none of this
      // app's templates render italic text) -- mapped to the closest weight
      // instead of the regular file so bold+italic text still renders bold,
      // just upright, rather than silently losing the bold too.
      italics: "PTSerif-Regular.ttf",
      bolditalics: "PTSerif-Bold.ttf",
    },
    // No italic .ttf files bundled for any of the five fonts below (none of
    // this app's templates render italic text) -- mapped to the closest
    // weight instead, same convention as Serif above.
    Montserrat: {
      normal: "Montserrat-Regular.ttf",
      bold: "Montserrat-Bold.ttf",
      italics: "Montserrat-Regular.ttf",
      bolditalics: "Montserrat-Bold.ttf",
    },
    OpenSans: {
      normal: "OpenSans-Regular.ttf",
      bold: "OpenSans-Bold.ttf",
      italics: "OpenSans-Regular.ttf",
      bolditalics: "OpenSans-Bold.ttf",
    },
    Garet: {
      normal: "Garet-Regular.ttf",
      bold: "Garet-Bold.ttf",
      italics: "Garet-Regular.ttf",
      bolditalics: "Garet-Bold.ttf",
    },
    // Brittany/TheBigmaker are single-weight script fonts (no separate bold
    // file exists) -- all four style slots map to the one file, same
    // fallback convention as Serif's missing italics above.
    Brittany: {
      normal: "Brittany.ttf",
      bold: "Brittany.ttf",
      italics: "Brittany.ttf",
      bolditalics: "Brittany.ttf",
    },
    TheBigmaker: {
      normal: "TheBigmaker.ttf",
      bold: "TheBigmaker.ttf",
      italics: "TheBigmaker.ttf",
      bolditalics: "TheBigmaker.ttf",
    },
  });
  return pdfMake;
}

export async function openPdf(def: TDocumentDefinitions): Promise<void> {
  const pdfMake = await getPdfMake();
  pdfMake.createPdf(def).print(); // opens browser print of the PDF
}
