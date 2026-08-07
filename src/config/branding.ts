// Single source of truth for the app's identity -- edit these to re-skin.
// Deliberately does NOT include theme colors: those live in index.css's
// :root/.dark blocks, which are the actual source of truth for color (see
// docs/superpowers/specs/2026-08-07-sidebar-nav-and-theming-design.md's
// Context section for why duplicating them here would create two sources
// of truth that could drift).

export type LogoConfig = { type: "placeholder" } | { type: "image"; src: string };

export interface Branding {
  appName: string;
  appShortName: string;
  logo: LogoConfig;
}

export const branding: Branding = {
  appName: "NovaPOS",
  appShortName: "NP",
  logo: { type: "placeholder" },
};
