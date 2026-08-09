import pdfMake from "pdfmake/build/pdfmake";
import pdfFonts from "pdfmake/build/vfs_fonts";
import type { TDocumentDefinitions, TVirtualFileSystem } from "pdfmake/interfaces";
import { PT_SERIF_REGULAR_BASE64 } from "./fonts/ptSerifBase64";
import { PT_SERIF_BOLD_BASE64 } from "./fonts/ptSerifBoldBase64";
import { MONTSERRAT_REGULAR_BASE64 } from "./fonts/montserratRegularBase64";
import { MONTSERRAT_BOLD_BASE64 } from "./fonts/montserratBoldBase64";
import { OPEN_SANS_REGULAR_BASE64 } from "./fonts/openSansRegularBase64";
import { OPEN_SANS_BOLD_BASE64 } from "./fonts/openSansBoldBase64";
import { GARET_REGULAR_BASE64 } from "./fonts/garetRegularBase64";
import { GARET_BOLD_BASE64 } from "./fonts/garetBoldBase64";
import { BRITTANY_BASE64 } from "./fonts/brittanyBase64";
import { THE_BIGMAKER_BASE64 } from "./fonts/theBigmakerBase64";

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

export function openPdf(def: TDocumentDefinitions): void {
  pdfMake.createPdf(def).print(); // opens browser print of the PDF
}
