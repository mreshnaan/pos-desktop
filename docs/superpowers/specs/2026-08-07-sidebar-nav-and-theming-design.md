# Sidebar navigation, branding config, and light/dark/system theming — design

## Context

Requested: convert novapos's current flat horizontal nav bar (`src/app/Layout.tsx`)
to a collapsible sidebar, matching the pattern used in the sibling
`pool-management` project (`C:\Users\mresh\Desktop\pool-managemnt\apps\desktop`),
and add the equivalent of that project's `src/config/branding.ts` — a
single place to change the app name, logo, and theme.

**This is explicitly NOT a port.** The user was clear: adapt the pattern
to novapos, don't copy pool-management's content. Two places this
mattered during design:

- Pool-management manages every theme color via JavaScript
  (`applyTheme()` calls `root.style.setProperty()` for ~28 tokens at
  startup) because it has no static CSS color blocks to fall back on.
  novapos already has complete, idiomatic `:root`/`.dark` blocks in
  `index.css`. Duplicating those 28 tokens into a parallel JS config
  would create two sources of truth that could drift apart for no
  benefit — so novapos's theme system just toggles the `dark` class and
  lets the CSS cascade it already has do the actual color work.
  `branding.ts` here only owns non-color facts (app name, short name,
  logo), not a `ThemeTokens` object.
- Investigating pool-management's theme toggle found it doesn't actually
  have one: `applyTheme(mode)` supports a `mode` parameter, but
  `main.tsx` hardcodes `applyTheme('dark')` at startup with no
  persistence, no system-preference detection, and no UI control — a
  stub, not a working feature. The light/dark/system toggle here is
  designed fresh for novapos, not ported from an existing implementation.

## Goals

1. Replace `Layout.tsx`'s flat `<nav>` with a collapsible sidebar
   (expanded/icon-only), using novapos's own routes and the existing
   `adminOnly` filtering — not pool-management's pool-service nav items.
2. A single `src/config/branding.ts` controls the app name, short name,
   and logo (image or initials-badge placeholder) everywhere they're
   displayed in the UI.
3. A working light/dark/system theme toggle, available both in a new
   header bar (always visible) and in Settings (discoverable), persisted
   per-device, reacting live if the OS theme changes while the app is
   open.
4. Zero regressions to the existing e2e suite: every nav item stays a
   real, accessibly-named `role="button"` element so all 9 existing
   specs' `navigateTo()` calls keep working unmodified.

## Non-goals

- No new color palette design. Light mode keeps novapos's current
  `:root` values; dark mode reuses the `.dark` block already present
  (but unused) in `index.css` — both already complete, standard shadcn
  defaults.
- No change to the Rust-side `"novapos-backup-"` filename prefix in
  `backup.rs`. That was a deliberate hardcode when backup/restore
  shipped (no branding module existed yet); revisiting it is out of
  scope for a UI-focused branding config.
- No cross-device sync of the theme preference. It's a per-device
  cosmetic setting, stored in `localStorage`, the same way
  `wipeE2eAppData()` already resets everything else in the e2e AppData
  directory.
- No mobile/responsive sidebar variant. novapos is a native desktop
  Tauri window that never renders at a mobile viewport, so the shadcn
  sidebar primitive's `Sheet`-based mobile drawer and `useIsMobile` hook
  are removed, not adapted.

## Design

### `src/config/branding.ts` (new)

```ts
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
```

`src/components/branding/Logo.tsx` renders `branding.logo`: an `<img>` if
configured as an image, otherwise a badge showing `appShortName` as-is
(not derived from `appName` — pool-management's `.slice(0,2)` of
`appShortName` works because its short name, "FrameX", is one word whose
first two letters read as sensible initials; "NovaPOS" is two words
smashed together, and `.slice(0,2)` on it gives "NO", not the initials a
reader would expect. Setting `appShortName` to the already-correct
two-letter code directly avoids that mismatch without needing
word-splitting logic for a one-off cosmetic badge). Image-or-badge
fallback shape isn't pool-specific — it's a sensible general default with
no in-app logo asset yet (only the Tauri installer icon set exists,
`src-tauri/icons/icon.png`, a different asset for a different purpose).

**Every hardcoded "NovaPOS" string that's actually an identity display**
(not incidental prose) is updated to read `branding.appName`:
`LoginPage.tsx:34`'s `<h1>` and the new header bar. `BackupTab.tsx`'s two
"NovaPOS will restart…" sentences are prose, not an identity display —
left as-is; rewriting every mention of the product name in body copy is
out of scope.

### `src/theme/` (new)

`ThemeProvider.tsx` — a context provider, not a new dependency (a
localStorage-backed provider doesn't fit `next-themes`' synchronous
`localStorage`-only assumption cleanly enough to justify pulling it in
for ~50 lines of equivalent code):

```ts
type Theme = "light" | "dark" | "system";

interface ThemeContextValue {
  theme: Theme;
  setTheme: (theme: Theme) => void;
  resolvedTheme: "light" | "dark";
}
```

- On mount: reads `localStorage.getItem("novapos-theme")`, defaults to
  `"system"` if unset or invalid.
- `resolvedTheme` = `theme` directly if `"light"`/`"dark"`, otherwise
  resolved from `matchMedia("(prefers-color-scheme: dark)").matches`.
- A `matchMedia` `change` listener is only attached while
  `theme === "system"`, so switching to `"system"` reacts live if the OS
  theme changes while the app is open; switching away detaches it.
- On every `resolvedTheme` change: `document.documentElement.classList
  .toggle("dark", resolvedTheme === "dark")`. Nothing else — the actual
  color values come entirely from `index.css`'s existing blocks.
- `setTheme(t)` updates state and `localStorage.setItem("novapos-theme", t)`.

`useTheme()` hook reads the context (throws if used outside the
provider, matching `useAuth()`'s existing convention in `AuthProvider.tsx`).

`ThemeToggle.tsx` (new, `src/components/branding/` or `src/theme/`) — two
render modes sharing the same `useTheme()` hook:
- **Header variant**: a single icon-only button (Sun/Moon/Monitor
  matching `resolvedTheme`/`theme`) that cycles light → dark → system →
  light on click. No new UI primitive needed.
- **Settings variant**: a labeled `<Select>` (novapos's existing
  `select.tsx` primitive) with three options (Light/Dark/System),
  reusing what's already installed rather than adding a new
  dropdown-menu component for one feature.

### `src/components/ui/sidebar.tsx` (new — trimmed shadcn primitive)

Adapted from shadcn's standard sidebar primitive (the same one
pool-management uses unmodified), with the mobile `Sheet`-based drawer
variant and its `useIsMobile` hook removed — novapos is a native desktop
Tauri window, that code path can never trigger. Keeps: `SidebarProvider`
context, `Sidebar`/`SidebarContent`/`SidebarHeader`/`SidebarMenu`/
`SidebarMenuButton`/`SidebarMenuItem`/`SidebarTrigger`/`SidebarInset`,
`collapsible="icon"` mode, collapsed-mode tooltips, and the desktop
keyboard shortcut (Cmd/Ctrl+B).

### `src/components/layout/AppSidebar.tsx` (new, replaces the nav portion of `Layout.tsx`)

```ts
const NAV_ITEMS = [
  { path: "/dashboard", label: "Dashboard", icon: LayoutDashboard, adminOnly: false },
  { path: "/categories", label: "Categories", icon: Tags, adminOnly: true },
  { path: "/products", label: "Products", icon: Package, adminOnly: false },
  { path: "/customers", label: "Customers", icon: Users, adminOnly: false },
  { path: "/pos", label: "POS", icon: ShoppingCart, adminOnly: false },
  { path: "/invoices", label: "Invoices", icon: Receipt, adminOnly: false },
  { path: "/suppliers", label: "Suppliers", icon: Truck, adminOnly: true },
  { path: "/purchases", label: "Purchases", icon: PackagePlus, adminOnly: true },
  { path: "/reports", label: "Reports", icon: BarChart3, adminOnly: true },
  { path: "/settings", label: "Settings", icon: Settings, adminOnly: true },
] as const;
```

Same paths and `adminOnly` filtering as `Layout.tsx`'s current `ROUTES`
array — this is a rendering change, not a routing/permissions change.
Each `SidebarMenuButton` renders as a real `<button>` with its label as
accessible text (`exact` name match), matching what every existing e2e
spec's `navigateTo(page, label)` already expects
(`page.getByRole("button", { name: label, exact: true }).click()`) — no
changes needed to `e2e/helpers.ts` or any spec's calls to it.

### `AppShell` (new, replaces `Layout.tsx`'s current structure)

```tsx
<SidebarProvider style={{ "--sidebar-width": "220px", "--sidebar-width-icon": "56px" }}>
  <AppSidebar />
  <SidebarInset>
    <header className="flex h-12 shrink-0 items-center gap-2 border-b px-2">
      <SidebarTrigger />
      <span className="text-sm font-medium text-muted-foreground">{branding.appName}</span>
      <ThemeToggle variant="header" />
      <Button variant="ghost" size="sm" className="ml-auto" onClick={logout}>
        <LogOut /> Log out
      </Button>
    </header>
    <div className="min-h-0 flex-1 overflow-auto p-4">
      <Outlet />
    </div>
  </SidebarInset>
</SidebarProvider>
```

`RequireAuth` wraps this the same way it currently wraps `Layout`'s
`Nav()`/`Outlet` — no change to the auth-gating structure, only to what
renders inside it.

### `index.css` additions

8 new tokens × 2 modes, appended to the existing `:root`/`.dark` blocks
(not replacing anything), derived from novapos's own existing palette —
not pool-management's oklch values, which are both a different color
space and a different brand:

```css
/* :root */
--sidebar: 240 4.8% 97%;
--sidebar-foreground: 240 10% 3.9%;
--sidebar-primary: 240 5.9% 10%;
--sidebar-primary-foreground: 0 0% 98%;
--sidebar-accent: 240 4.8% 95.9%;
--sidebar-accent-foreground: 240 5.9% 10%;
--sidebar-border: 240 5.9% 90%;
--sidebar-ring: 240 5.9% 10%;

/* .dark */
--sidebar: 240 5.9% 10%;
--sidebar-foreground: 0 0% 98%;
--sidebar-primary: 0 0% 98%;
--sidebar-primary-foreground: 240 5.9% 10%;
--sidebar-accent: 240 3.7% 15.9%;
--sidebar-accent-foreground: 0 0% 98%;
--sidebar-border: 240 3.7% 15.9%;
--sidebar-ring: 240 4.9% 83.9%;
```

(`--sidebar` in light mode is a hair darker than `--background` for
subtle visual separation from the content area; every other value
reuses an existing token's own value, matching this app's current
grayscale-leaning palette rather than introducing new colors.)

### `tailwind.config.js` additions

`darkMode: ["class"]` is already configured (line 3) — confirms the
`ThemeProvider`'s plain class-toggle approach is exactly what this config
already expects, no config change needed for dark-mode activation itself.
The 8 new CSS custom properties need corresponding `colors` entries so
`bg-sidebar`, `text-sidebar-foreground`, etc. resolve, added inside the
existing `theme.extend.colors` object (`tailwind.config.js:7-41`),
following the same `DEFAULT`/`foreground` pairing already used for
`primary`/`secondary`/`accent`/etc.:

```js
sidebar: {
  DEFAULT: "hsl(var(--sidebar))",
  foreground: "hsl(var(--sidebar-foreground))",
},
"sidebar-primary": {
  DEFAULT: "hsl(var(--sidebar-primary))",
  foreground: "hsl(var(--sidebar-primary-foreground))",
},
"sidebar-accent": {
  DEFAULT: "hsl(var(--sidebar-accent))",
  foreground: "hsl(var(--sidebar-accent-foreground))",
},
"sidebar-border": "hsl(var(--sidebar-border))",
"sidebar-ring": "hsl(var(--sidebar-ring))",
```

## Testing

- **Vitest**: `ThemeProvider.test.tsx` — cycles through all three states,
  persists to and restores from `localStorage`, resolves `"system"` via
  a mocked `matchMedia`, reacts to a simulated `change` event while in
  `"system"` mode, and applies/removes the `dark` class correctly.
  `AppSidebar.test.tsx` (or updates to whatever currently tests
  `Layout.tsx`'s nav, e.g. `App.test.tsx`) — nav items render with
  correct roles/labels, `adminOnly` filtering still hides admin-only
  items for a cashier.
- **E2e**: full 9-spec suite re-run twice after this lands (this
  session's established verification bar) — the compatibility
  constraint above means zero spec changes should be *needed*, but this
  confirms it rather than assuming it. One new check added to
  `01-auth.spec.ts` (not a new spec file): click the header theme
  toggle, confirm the `dark` class actually applies to `<html>`.
