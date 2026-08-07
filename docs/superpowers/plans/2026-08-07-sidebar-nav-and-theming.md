# Sidebar Navigation, Branding Config, and Light/Dark/System Theming Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace novapos's flat horizontal nav bar with a collapsible sidebar, add a branding config (app name/short name/logo), and add a working light/dark/system theme toggle — all in novapos's own established patterns, not ported from the pool-management reference project.

**Architecture:** A from-scratch sidebar UI primitive (`src/components/ui/sidebar.tsx`) written in novapos's existing shadcn convention (`forwardRef` + `@radix-ui/react-slot` + `cva` + `cn()`, matching `button.tsx`), NOT pool-management's `@base-ui/react`-based file — that file depends on a primitives library novapos doesn't use and would introduce an inconsistent API into a codebase that's otherwise 100% Radix-based. A `ThemeProvider` toggles a `dark` class on `<html>`, persisted to `localStorage`, driven entirely by CSS custom properties already present in `index.css` (no JS-injected color tokens, unlike pool-management's `applyTheme()`). Every layer is a separate, focused file: the generic sidebar primitive, one `NavItem` component per row, the `AppSidebar` composition (novapos's own routes), and the `AppShell` page shell — nothing is a single monolithic file.

**Tech Stack:** React 19, TypeScript, Tailwind CSS v3.4 (arbitrary-value bracket syntax, not v4's bracket-less `var()` shorthand), `@radix-ui/react-tooltip` (new dependency), `@radix-ui/react-slot` (already present), `class-variance-authority`/`clsx`/`tailwind-merge` (already present), `lucide-react` (already present), Vitest + Testing Library, Playwright.

## Global Constraints

- Every nav item must render as a real, accessibly-named `<button>` matching its current label exactly (`"Dashboard"`, `"Categories"`, `"Products"`, `"Customers"`, `"POS"`, `"Invoices"`, `"Suppliers"`, `"Purchases"`, `"Reports"`, `"Settings"`) — all 9 existing e2e specs' `navigateTo(page, label)` helper does `page.getByRole("button", { name: label, exact: true }).click()`, and `App.test.tsx` queries several of these via plain `screen.getByText(label)`. Zero spec/test changes should be *needed* by this plan; each task that touches nav rendering re-runs `App.test.tsx` to confirm.
- No new color palette. Light mode keeps `index.css`'s current `:root` values; dark mode reuses the `.dark` block already present (but currently unused) in `index.css`.
- Theme preference persists to `localStorage["novapos-theme"]`, not the local SQLite `sync_state` table — settled during design (see design doc's Context section: avoids async-IPC flash-of-wrong-theme risk and a semantic mismatch with what `sync_state` is for).
- No mobile/responsive sidebar variant (no `Sheet` drawer, no `useIsMobile` hook) — novapos is a native desktop Tauri window that never renders at a mobile viewport.
- No change to the Rust-side `"novapos-backup-"` filename prefix in `backup.rs`, and no change to `BackupTab.tsx`'s prose sentences that happen to mention "NovaPOS" — only actual identity *displays* (page titles/headers) become `branding.appName`-driven.
- Tailwind is v3.4.19: use `w-[var(--foo)]` bracket syntax for CSS-variable-driven widths, never the bracket-less `w-(--foo)` v4 syntax.
- Design doc: `docs/superpowers/specs/2026-08-07-sidebar-nav-and-theming-design.md`.

---

### Task 1: Tooltip primitive, sidebar primitive, and CSS tokens

**Files:**
- Create: `src/components/ui/tooltip.tsx`
- Create: `src/components/ui/sidebar.tsx`
- Modify: `src/index.css` (append 8 tokens × 2 modes)
- Modify: `tailwind.config.js` (append 5 color entries)
- Modify: `package.json` (add `@radix-ui/react-tooltip`)
- Test: `src/components/ui/sidebar.test.tsx`

**Interfaces:**
- Consumes: `cn()` from `src/lib/utils.ts`, `Button` from `src/components/ui/button.tsx`.
- Produces: `SidebarProvider`, `Sidebar`, `SidebarHeader`, `SidebarContent`, `SidebarMenu`, `SidebarMenuItem`, `SidebarMenuButton` (props: `isActive?: boolean`, `tooltip: string`, plus standard button props), `SidebarTrigger`, `SidebarInset`, `useSidebar(): { open: boolean; toggleSidebar: () => void }` — all from `src/components/ui/sidebar.tsx`. `Tooltip`, `TooltipTrigger`, `TooltipContent`, `TooltipProvider` from `src/components/ui/tooltip.tsx`.

- [ ] **Step 1: Add the `@radix-ui/react-tooltip` dependency**

Run: `npm install @radix-ui/react-tooltip`
Expected: `package.json`/`package-lock.json` gain the new dependency, matching the version range of novapos's other `@radix-ui/*` packages (installs the latest compatible with React 19).

- [ ] **Step 2: Create the Tooltip primitive**

Create `src/components/ui/tooltip.tsx`:

```tsx
import * as React from "react";
import * as TooltipPrimitive from "@radix-ui/react-tooltip";

import { cn } from "@/lib/utils";

const TooltipProvider = TooltipPrimitive.Provider;
const Tooltip = TooltipPrimitive.Root;
const TooltipTrigger = TooltipPrimitive.Trigger;

const TooltipContent = React.forwardRef<
  React.ElementRef<typeof TooltipPrimitive.Content>,
  React.ComponentPropsWithoutRef<typeof TooltipPrimitive.Content>
>(({ className, sideOffset = 4, ...props }, ref) => (
  <TooltipPrimitive.Content
    ref={ref}
    sideOffset={sideOffset}
    className={cn(
      "z-50 overflow-hidden rounded-md border bg-popover px-3 py-1.5 text-sm text-popover-foreground shadow-md",
      className,
    )}
    {...props}
  />
));
TooltipContent.displayName = TooltipPrimitive.Content.displayName;

export { Tooltip, TooltipTrigger, TooltipContent, TooltipProvider };
```

- [ ] **Step 3: Add the `--sidebar*` CSS tokens**

In `src/index.css`, inside the existing `:root { ... }` block (after the `--ring` line, before the closing `}`), add:

```css
    --sidebar: 240 4.8% 97%;
    --sidebar-foreground: 240 10% 3.9%;
    --sidebar-primary: 240 5.9% 10%;
    --sidebar-primary-foreground: 0 0% 98%;
    --sidebar-accent: 240 4.8% 95.9%;
    --sidebar-accent-foreground: 240 5.9% 10%;
    --sidebar-border: 240 5.9% 90%;
    --sidebar-ring: 240 5.9% 10%;
```

Inside the existing `.dark { ... }` block (after the `--ring` line, before the closing `}`), add:

```css
    --sidebar: 240 5.9% 10%;
    --sidebar-foreground: 0 0% 98%;
    --sidebar-primary: 0 0% 98%;
    --sidebar-primary-foreground: 240 5.9% 10%;
    --sidebar-accent: 240 3.7% 15.9%;
    --sidebar-accent-foreground: 0 0% 98%;
    --sidebar-border: 240 3.7% 15.9%;
    --sidebar-ring: 240 4.9% 83.9%;
```

- [ ] **Step 4: Add the Tailwind color entries**

In `tailwind.config.js`, inside `theme.extend.colors` (after the `card` entry, before the closing `}` of `colors`), add:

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

- [ ] **Step 5: Write the failing test for the sidebar primitive**

Create `src/components/ui/sidebar.test.tsx`:

```tsx
import { describe, it, expect, beforeEach } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  SidebarProvider,
  Sidebar,
  SidebarMenu,
  SidebarMenuItem,
  SidebarMenuButton,
  SidebarTrigger,
} from "./sidebar";
import { TooltipProvider } from "./tooltip";

function renderSidebar() {
  return render(
    <TooltipProvider>
      <SidebarProvider>
        <Sidebar>
          <SidebarMenu>
            <SidebarMenuItem>
              <SidebarMenuButton tooltip="Dashboard">Dashboard</SidebarMenuButton>
            </SidebarMenuItem>
          </SidebarMenu>
        </Sidebar>
        <SidebarTrigger />
      </SidebarProvider>
    </TooltipProvider>,
  );
}

describe("Sidebar primitive", () => {
  beforeEach(() => {
    localStorage.clear();
    Element.prototype.hasPointerCapture ??= () => false;
    Element.prototype.scrollIntoView ??= () => {};
  });

  it("renders a nav item as a real, accessibly-named button", () => {
    renderSidebar();
    expect(screen.getByRole("button", { name: "Dashboard" })).toBeInTheDocument();
  });

  it("toggles open state and persists it to localStorage", async () => {
    renderSidebar();
    const user = userEvent.setup();

    expect(localStorage.getItem("novapos-sidebar-open")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Toggle Sidebar" }));
    expect(localStorage.getItem("novapos-sidebar-open")).toBe("false");

    await user.click(screen.getByRole("button", { name: "Toggle Sidebar" }));
    expect(localStorage.getItem("novapos-sidebar-open")).toBe("true");
  });

  it("restores the persisted open state on next mount", () => {
    localStorage.setItem("novapos-sidebar-open", "false");
    renderSidebar();
    // Collapsed sidebar still renders the nav item's accessible name (via
    // its tooltip trigger), so this asserts the *width* class instead.
    const sidebar = screen.getByRole("button", { name: "Dashboard" }).closest("div[class*='w-[']");
    expect(sidebar?.className).toContain("w-[var(--sidebar-width-icon)]");
  });
});
```

- [ ] **Step 6: Run the test to verify it fails**

Run: `npx vitest run src/components/ui/sidebar.test.tsx`
Expected: FAIL — `Failed to resolve import "./sidebar"` (the file doesn't exist yet).

- [ ] **Step 7: Create the sidebar primitive**

Create `src/components/ui/sidebar.tsx`:

```tsx
import * as React from "react";
import { PanelLeft } from "lucide-react";

import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";

const SIDEBAR_STORAGE_KEY = "novapos-sidebar-open";
const SIDEBAR_KEYBOARD_SHORTCUT = "b";
const SIDEBAR_WIDTH_VARS = {
  "--sidebar-width": "220px",
  "--sidebar-width-icon": "56px",
} as React.CSSProperties;

interface SidebarContextValue {
  open: boolean;
  toggleSidebar: () => void;
}

const SidebarContext = React.createContext<SidebarContextValue | null>(null);

export function useSidebar(): SidebarContextValue {
  const context = React.useContext(SidebarContext);
  if (!context) throw new Error("useSidebar must be used within a SidebarProvider");
  return context;
}

export function SidebarProvider({ children }: { children: React.ReactNode }) {
  const [open, setOpen] = React.useState(() => {
    const stored = localStorage.getItem(SIDEBAR_STORAGE_KEY);
    return stored === null ? true : stored === "true";
  });

  const toggleSidebar = React.useCallback(() => {
    setOpen((prev) => {
      const next = !prev;
      localStorage.setItem(SIDEBAR_STORAGE_KEY, String(next));
      return next;
    });
  }, []);

  React.useEffect(() => {
    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === SIDEBAR_KEYBOARD_SHORTCUT && (event.metaKey || event.ctrlKey)) {
        event.preventDefault();
        toggleSidebar();
      }
    }
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [toggleSidebar]);

  const contextValue = React.useMemo(() => ({ open, toggleSidebar }), [open, toggleSidebar]);

  return (
    <SidebarContext.Provider value={contextValue}>
      <div style={SIDEBAR_WIDTH_VARS} className="flex min-h-svh w-full">
        {children}
      </div>
    </SidebarContext.Provider>
  );
}

export function Sidebar({ className, children }: { className?: string; children: React.ReactNode }) {
  const { open } = useSidebar();
  return (
    <div
      className={cn(
        "flex h-svh flex-col overflow-hidden border-r bg-sidebar text-sidebar-foreground transition-[width] duration-200 ease-linear",
        open ? "w-[var(--sidebar-width)]" : "w-[var(--sidebar-width-icon)]",
        className,
      )}
    >
      {children}
    </div>
  );
}

export function SidebarHeader({ className, children }: { className?: string; children: React.ReactNode }) {
  return <div className={cn("flex items-center gap-2 p-2", className)}>{children}</div>;
}

export function SidebarContent({ className, children }: { className?: string; children: React.ReactNode }) {
  return <div className={cn("flex min-h-0 flex-1 flex-col gap-1 overflow-auto p-2", className)}>{children}</div>;
}

export function SidebarMenu({ children }: { children: React.ReactNode }) {
  return <ul className="flex w-full flex-col gap-1">{children}</ul>;
}

export function SidebarMenuItem({ children }: { children: React.ReactNode }) {
  return <li>{children}</li>;
}

interface SidebarMenuButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  isActive?: boolean;
  tooltip: string;
}

export const SidebarMenuButton = React.forwardRef<HTMLButtonElement, SidebarMenuButtonProps>(
  ({ className, isActive, tooltip, children, ...props }, ref) => {
    const { open } = useSidebar();
    const button = (
      <button
        ref={ref}
        className={cn(
          "flex w-full items-center gap-2 overflow-hidden rounded-md p-2 text-left text-sm outline-none transition-colors",
          "hover:bg-sidebar-accent hover:text-sidebar-accent-foreground",
          isActive && "bg-sidebar-accent font-medium text-sidebar-accent-foreground",
          !open && "justify-center",
          className,
        )}
        {...props}
      >
        {children}
      </button>
    );

    if (open) return button;

    return (
      <Tooltip>
        <TooltipTrigger asChild>{button}</TooltipTrigger>
        <TooltipContent side="right">{tooltip}</TooltipContent>
      </Tooltip>
    );
  },
);
SidebarMenuButton.displayName = "SidebarMenuButton";

export function SidebarTrigger({ className }: { className?: string }) {
  const { toggleSidebar } = useSidebar();
  return (
    <Button variant="ghost" size="icon" className={className} onClick={toggleSidebar}>
      <PanelLeft className="h-4 w-4" />
      <span className="sr-only">Toggle Sidebar</span>
    </Button>
  );
}

export function SidebarInset({ className, children }: { className?: string; children: React.ReactNode }) {
  return <main className={cn("flex min-h-0 w-full flex-1 flex-col overflow-auto", className)}>{children}</main>;
}
```

- [ ] **Step 8: Run the test to verify it passes**

Run: `npx vitest run src/components/ui/sidebar.test.tsx`
Expected: PASS (3 tests)

- [ ] **Step 9: Commit**

```bash
git add package.json package-lock.json src/components/ui/tooltip.tsx src/components/ui/sidebar.tsx src/components/ui/sidebar.test.tsx src/index.css tailwind.config.js
git commit -m "feat(desktop): add sidebar and tooltip UI primitives"
```

---

### Task 2: Branding config and Logo component

**Files:**
- Create: `src/config/branding.ts`
- Create: `src/components/branding/Logo.tsx`
- Test: `src/components/branding/Logo.test.tsx`

**Interfaces:**
- Consumes: `cn()` from `src/lib/utils.ts`.
- Produces: `branding: Branding` (fields: `appName: string`, `appShortName: string`, `logo: LogoConfig`) from `src/config/branding.ts`. `Logo` component from `src/components/branding/Logo.tsx`, no props.

- [ ] **Step 1: Create the branding config**

Create `src/config/branding.ts`:

```ts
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
```

- [ ] **Step 2: Write the failing test for Logo**

Create `src/components/branding/Logo.test.tsx`:

```tsx
import { describe, it, expect } from "vitest";
import { render, screen } from "@testing-library/react";
import { Logo } from "./Logo";

describe("Logo", () => {
  it("renders the placeholder badge with the configured short name and the full app name", () => {
    render(<Logo />);
    expect(screen.getByText("NP")).toBeInTheDocument();
    expect(screen.getByText("NovaPOS")).toBeInTheDocument();
  });
});
```

- [ ] **Step 3: Run the test to verify it fails**

Run: `npx vitest run src/components/branding/Logo.test.tsx`
Expected: FAIL — `Failed to resolve import "./Logo"`

- [ ] **Step 4: Create the Logo component**

Create `src/components/branding/Logo.tsx`:

```tsx
import { branding } from "@/config/branding";
import { cn } from "@/lib/utils";

export function Logo({ className }: { className?: string }) {
  return (
    <div className={cn("flex items-center gap-2 overflow-hidden", className)}>
      {branding.logo.type === "image" ? (
        <img src={branding.logo.src} alt={branding.appName} className="h-6 w-6 shrink-0 rounded" />
      ) : (
        <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md bg-primary text-xs font-bold text-primary-foreground">
          {branding.appShortName}
        </span>
      )}
      <span className="truncate text-sm font-semibold">{branding.appName}</span>
    </div>
  );
}
```

- [ ] **Step 5: Run the test to verify it passes**

Run: `npx vitest run src/components/branding/Logo.test.tsx`
Expected: PASS

- [ ] **Step 6: Commit**

```bash
git add src/config/branding.ts src/components/branding/Logo.tsx src/components/branding/Logo.test.tsx
git commit -m "feat(desktop): add branding config and Logo component"
```

---

### Task 3: Theme system (provider + toggle)

**Files:**
- Create: `src/theme/ThemeProvider.tsx`
- Create: `src/theme/ThemeToggle.tsx`
- Test: `src/theme/ThemeProvider.test.tsx`
- Test: `src/theme/ThemeToggle.test.tsx`

**Interfaces:**
- Consumes: novapos's existing `src/components/ui/select.tsx` (`Select`, `SelectTrigger`, `SelectValue`, `SelectContent`, `SelectItem`).
- Produces: `ThemeProvider` (wraps children), `useTheme(): { theme: "light"|"dark"|"system"; setTheme: (t: Theme) => void; resolvedTheme: "light"|"dark" }` from `src/theme/ThemeProvider.tsx`. `ThemeToggle` (props: `variant: "header" | "settings"`) from `src/theme/ThemeToggle.tsx`.

- [ ] **Step 1: Write the failing tests for ThemeProvider**

Create `src/theme/ThemeProvider.test.tsx`:

```tsx
import { describe, it, expect, beforeEach, vi, afterEach } from "vitest";
import { render, screen, act } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ThemeProvider, useTheme } from "./ThemeProvider";

function Probe() {
  const { theme, setTheme, resolvedTheme } = useTheme();
  return (
    <div>
      <span data-testid="theme">{theme}</span>
      <span data-testid="resolved">{resolvedTheme}</span>
      <button onClick={() => setTheme("light")}>light</button>
      <button onClick={() => setTheme("dark")}>dark</button>
      <button onClick={() => setTheme("system")}>system</button>
    </div>
  );
}

function makeMatchMedia(matchesDark: boolean) {
  const listeners: Array<(e: MediaQueryListEvent) => void> = [];
  const mql = {
    matches: matchesDark,
    addEventListener: (_: string, cb: (e: MediaQueryListEvent) => void) => listeners.push(cb),
    removeEventListener: (_: string, cb: (e: MediaQueryListEvent) => void) => {
      const i = listeners.indexOf(cb);
      if (i >= 0) listeners.splice(i, 1);
    },
  };
  return {
    mql,
    fireChange: (matches: boolean) => {
      mql.matches = matches;
      listeners.forEach((cb) => cb({ matches } as MediaQueryListEvent));
    },
  };
}

describe("ThemeProvider", () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.classList.remove("dark");
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("defaults to system and resolves via matchMedia", () => {
    const { mql } = makeMatchMedia(true);
    vi.stubGlobal("matchMedia", () => mql);

    render(
      <ThemeProvider>
        <Probe />
      </ThemeProvider>,
    );

    expect(screen.getByTestId("theme")).toHaveTextContent("system");
    expect(screen.getByTestId("resolved")).toHaveTextContent("dark");
    expect(document.documentElement.classList.contains("dark")).toBe(true);
  });

  it("setTheme persists to localStorage and toggles the dark class", async () => {
    const { mql } = makeMatchMedia(false);
    vi.stubGlobal("matchMedia", () => mql);
    const user = userEvent.setup();

    render(
      <ThemeProvider>
        <Probe />
      </ThemeProvider>,
    );

    await user.click(screen.getByText("dark"));
    expect(localStorage.getItem("novapos-theme")).toBe("dark");
    expect(document.documentElement.classList.contains("dark")).toBe(true);

    await user.click(screen.getByText("light"));
    expect(localStorage.getItem("novapos-theme")).toBe("light");
    expect(document.documentElement.classList.contains("dark")).toBe(false);
  });

  it("restores a persisted preference on mount", () => {
    localStorage.setItem("novapos-theme", "dark");
    const { mql } = makeMatchMedia(false);
    vi.stubGlobal("matchMedia", () => mql);

    render(
      <ThemeProvider>
        <Probe />
      </ThemeProvider>,
    );

    expect(screen.getByTestId("theme")).toHaveTextContent("dark");
    expect(document.documentElement.classList.contains("dark")).toBe(true);
  });

  it("reacts live to an OS theme change while in system mode", () => {
    const { mql, fireChange } = makeMatchMedia(false);
    vi.stubGlobal("matchMedia", () => mql);

    render(
      <ThemeProvider>
        <Probe />
      </ThemeProvider>,
    );
    expect(document.documentElement.classList.contains("dark")).toBe(false);

    act(() => fireChange(true));
    expect(document.documentElement.classList.contains("dark")).toBe(true);
  });
});
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `npx vitest run src/theme/ThemeProvider.test.tsx`
Expected: FAIL — `Failed to resolve import "./ThemeProvider"`

- [ ] **Step 3: Create ThemeProvider**

Create `src/theme/ThemeProvider.tsx`:

```tsx
import { createContext, useContext, useEffect, useState, type ReactNode } from "react";

export type Theme = "light" | "dark" | "system";

interface ThemeContextValue {
  theme: Theme;
  setTheme: (theme: Theme) => void;
  resolvedTheme: "light" | "dark";
}

const THEME_STORAGE_KEY = "novapos-theme";
const DARK_MEDIA_QUERY = "(prefers-color-scheme: dark)";

const ThemeContext = createContext<ThemeContextValue | null>(null);

function readStoredTheme(): Theme {
  const stored = localStorage.getItem(THEME_STORAGE_KEY);
  return stored === "light" || stored === "dark" || stored === "system" ? stored : "system";
}

function resolveTheme(theme: Theme): "light" | "dark" {
  if (theme !== "system") return theme;
  return window.matchMedia(DARK_MEDIA_QUERY).matches ? "dark" : "light";
}

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [theme, setThemeState] = useState<Theme>(readStoredTheme);
  const [resolvedTheme, setResolvedTheme] = useState<"light" | "dark">(() => resolveTheme(theme));

  useEffect(() => {
    document.documentElement.classList.toggle("dark", resolvedTheme === "dark");
  }, [resolvedTheme]);

  useEffect(() => {
    setResolvedTheme(resolveTheme(theme));
    if (theme !== "system") return;

    const mql = window.matchMedia(DARK_MEDIA_QUERY);
    function handleChange(event: MediaQueryListEvent) {
      setResolvedTheme(event.matches ? "dark" : "light");
    }
    mql.addEventListener("change", handleChange);
    return () => mql.removeEventListener("change", handleChange);
  }, [theme]);

  function setTheme(next: Theme) {
    localStorage.setItem(THEME_STORAGE_KEY, next);
    setThemeState(next);
  }

  return <ThemeContext.Provider value={{ theme, setTheme, resolvedTheme }}>{children}</ThemeContext.Provider>;
}

export function useTheme(): ThemeContextValue {
  const context = useContext(ThemeContext);
  if (!context) throw new Error("useTheme outside ThemeProvider");
  return context;
}
```

- [ ] **Step 4: Run the test to verify it passes**

Run: `npx vitest run src/theme/ThemeProvider.test.tsx`
Expected: PASS (4 tests)

- [ ] **Step 5: Write the failing test for ThemeToggle**

Create `src/theme/ThemeToggle.test.tsx`:

```tsx
import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ThemeProvider } from "./ThemeProvider";
import { ThemeToggle } from "./ThemeToggle";

describe("ThemeToggle", () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.classList.remove("dark");
    Element.prototype.hasPointerCapture ??= () => false;
    Element.prototype.scrollIntoView ??= () => {};
    vi.stubGlobal("matchMedia", () => ({
      matches: false,
      addEventListener: () => {},
      removeEventListener: () => {},
    }));
  });

  it("header variant cycles light -> dark -> system -> light on click", async () => {
    localStorage.setItem("novapos-theme", "light");
    const user = userEvent.setup();
    render(
      <ThemeProvider>
        <ThemeToggle variant="header" />
      </ThemeProvider>,
    );

    const button = screen.getByRole("button", { name: /toggle theme/i });
    await user.click(button);
    expect(localStorage.getItem("novapos-theme")).toBe("dark");

    await user.click(button);
    expect(localStorage.getItem("novapos-theme")).toBe("system");

    await user.click(button);
    expect(localStorage.getItem("novapos-theme")).toBe("light");
  });

  it("settings variant is a labeled select with all three options", async () => {
    localStorage.setItem("novapos-theme", "light");
    const user = userEvent.setup();
    render(
      <ThemeProvider>
        <ThemeToggle variant="settings" />
      </ThemeProvider>,
    );

    await user.click(screen.getByRole("combobox"));
    expect(screen.getByRole("option", { name: "Light" })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: "Dark" })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: "System" })).toBeInTheDocument();

    await user.click(screen.getByRole("option", { name: "Dark" }));
    expect(localStorage.getItem("novapos-theme")).toBe("dark");
  });
});
```

- [ ] **Step 6: Run the test to verify it fails**

Run: `npx vitest run src/theme/ThemeToggle.test.tsx`
Expected: FAIL — `Failed to resolve import "./ThemeToggle"`

- [ ] **Step 7: Create ThemeToggle**

Create `src/theme/ThemeToggle.tsx`:

```tsx
import { Sun, Moon, Monitor } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { useTheme, type Theme } from "./ThemeProvider";

const CYCLE: Theme[] = ["light", "dark", "system"];
const ICONS: Record<Theme, typeof Sun> = { light: Sun, dark: Moon, system: Monitor };

export function ThemeToggle({ variant }: { variant: "header" | "settings" }) {
  const { theme, setTheme } = useTheme();

  if (variant === "settings") {
    return (
      <Select value={theme} onValueChange={(value) => setTheme(value as Theme)}>
        <SelectTrigger className="w-40">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="light">Light</SelectItem>
          <SelectItem value="dark">Dark</SelectItem>
          <SelectItem value="system">System</SelectItem>
        </SelectContent>
      </Select>
    );
  }

  const Icon = ICONS[theme];
  function cycleTheme() {
    const next = CYCLE[(CYCLE.indexOf(theme) + 1) % CYCLE.length];
    setTheme(next);
  }

  return (
    <Button variant="ghost" size="icon" onClick={cycleTheme} aria-label={`Toggle theme (currently ${theme})`}>
      <Icon className="h-4 w-4" />
    </Button>
  );
}
```

- [ ] **Step 8: Run the test to verify it passes**

Run: `npx vitest run src/theme/ThemeToggle.test.tsx`
Expected: PASS (2 tests)

- [ ] **Step 9: Commit**

```bash
git add src/theme/
git commit -m "feat(desktop): add light/dark/system theme provider and toggle"
```

---

### Task 4: NavItem and AppSidebar

**Files:**
- Create: `src/components/layout/NavItem.tsx`
- Create: `src/components/layout/AppSidebar.tsx`
- Test: `src/components/layout/AppSidebar.test.tsx`

**Interfaces:**
- Consumes: `Sidebar`/`SidebarHeader`/`SidebarContent`/`SidebarMenu`/`SidebarMenuItem`/`SidebarMenuButton` from Task 1's `src/components/ui/sidebar.tsx`. `Logo` from Task 2's `src/components/branding/Logo.tsx`. `useAuth` from `src/auth/AuthProvider.tsx` (existing). `useLocation`, `useNavigate` from `react-router-dom` (existing dependency, already used elsewhere in the app).
- Produces: `NavItem` (props: `path: string`, `label: string`, `icon: LucideIcon`) from `src/components/layout/NavItem.tsx`. `AppSidebar` (no props) from `src/components/layout/AppSidebar.tsx`.

- [ ] **Step 1: Write the failing test for AppSidebar**

Create `src/components/layout/AppSidebar.test.tsx`:

```tsx
import { describe, it, expect, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { AppSidebar } from "./AppSidebar";
import { SidebarProvider } from "@/components/ui/sidebar";
import { TooltipProvider } from "@/components/ui/tooltip";

vi.mock("@/auth/AuthProvider", () => ({
  useAuth: vi.fn(),
}));

import { useAuth } from "@/auth/AuthProvider";

function renderSidebar() {
  return render(
    <MemoryRouter initialEntries={["/dashboard"]}>
      <TooltipProvider>
        <SidebarProvider>
          <AppSidebar />
        </SidebarProvider>
      </TooltipProvider>
    </MemoryRouter>,
  );
}

describe("AppSidebar", () => {
  it("shows every nav item for an admin", () => {
    vi.mocked(useAuth).mockReturnValue({ isAdmin: true } as ReturnType<typeof useAuth>);
    renderSidebar();

    for (const label of [
      "Dashboard", "Categories", "Products", "Customers", "POS",
      "Invoices", "Suppliers", "Purchases", "Reports", "Settings",
    ]) {
      expect(screen.getByRole("button", { name: label })).toBeInTheDocument();
    }
  });

  it("hides admin-only items for a cashier", () => {
    vi.mocked(useAuth).mockReturnValue({ isAdmin: false } as ReturnType<typeof useAuth>);
    renderSidebar();

    expect(screen.getByRole("button", { name: "Dashboard" })).toBeInTheDocument();
    for (const label of ["Categories", "Suppliers", "Purchases", "Reports", "Settings"]) {
      expect(screen.queryByRole("button", { name: label })).not.toBeInTheDocument();
    }
  });
});
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `npx vitest run src/components/layout/AppSidebar.test.tsx`
Expected: FAIL — `Failed to resolve import "./AppSidebar"`

- [ ] **Step 3: Create NavItem**

Create `src/components/layout/NavItem.tsx`:

```tsx
import { useLocation, useNavigate } from "react-router-dom";
import type { LucideIcon } from "lucide-react";
import { SidebarMenuButton, SidebarMenuItem } from "@/components/ui/sidebar";

export function NavItem({ path, label, icon: Icon }: { path: string; label: string; icon: LucideIcon }) {
  const location = useLocation();
  const navigate = useNavigate();
  const isActive = location.pathname === path;

  return (
    <SidebarMenuItem>
      <SidebarMenuButton isActive={isActive} tooltip={label} onClick={() => navigate(path)}>
        <Icon className="h-4 w-4 shrink-0" />
        <span>{label}</span>
      </SidebarMenuButton>
    </SidebarMenuItem>
  );
}
```

- [ ] **Step 4: Create AppSidebar**

Create `src/components/layout/AppSidebar.tsx`:

```tsx
import {
  LayoutDashboard,
  Tags,
  Package,
  Users,
  ShoppingCart,
  Receipt,
  Truck,
  PackagePlus,
  BarChart3,
  Settings,
  type LucideIcon,
} from "lucide-react";
import { useAuth } from "@/auth/AuthProvider";
import { Sidebar, SidebarHeader, SidebarContent, SidebarMenu } from "@/components/ui/sidebar";
import { Logo } from "@/components/branding/Logo";
import { NavItem } from "./NavItem";

interface RouteDef {
  path: string;
  label: string;
  icon: LucideIcon;
  adminOnly: boolean;
}

// Same paths and adminOnly flags as the nav bar this replaces
// (previously Layout.tsx's ROUTES array) -- a rendering change, not a
// routing/permissions change.
const ROUTES: RouteDef[] = [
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
];

export function AppSidebar() {
  const { isAdmin } = useAuth();
  const visibleRoutes = ROUTES.filter((route) => !route.adminOnly || isAdmin);

  return (
    <Sidebar>
      <SidebarHeader>
        <Logo />
      </SidebarHeader>
      <SidebarContent>
        <SidebarMenu>
          {visibleRoutes.map((route) => (
            <NavItem key={route.path} path={route.path} label={route.label} icon={route.icon} />
          ))}
        </SidebarMenu>
      </SidebarContent>
    </Sidebar>
  );
}
```

- [ ] **Step 5: Run the test to verify it passes**

Run: `npx vitest run src/components/layout/AppSidebar.test.tsx`
Expected: PASS (2 tests)

- [ ] **Step 6: Commit**

```bash
git add src/components/layout/NavItem.tsx src/components/layout/AppSidebar.tsx src/components/layout/AppSidebar.test.tsx
git commit -m "feat(desktop): add NavItem and AppSidebar components"
```

---

### Task 5: AppShell, Layout integration, and LoginPage branding

**Files:**
- Create: `src/components/layout/AppShell.tsx` (wraps in `TooltipProvider`)
- Modify: `src/app/Layout.tsx`
- Modify: `src/app/App.tsx` (wrap in `ThemeProvider`)
- Modify: `src/auth/LoginPage.tsx:34`
- Modify: `src/app/App.test.tsx` (`renderAt()` needs `ThemeProvider` too — see Step 6, this is required, not conditional)

**Interfaces:**
- Consumes: `AppSidebar` (Task 4), `SidebarProvider`/`SidebarInset`/`SidebarTrigger`/`TooltipProvider` (Task 1), `ThemeToggle` (Task 3), `branding` (Task 2), `useAuth` (existing).
- Produces: `AppShell` (no props — renders `<Outlet />` internally via `react-router-dom`) from `src/components/layout/AppShell.tsx`.

- [ ] **Step 1: Read the current Layout.tsx**

Run: `cat src/app/Layout.tsx` (or open it) to confirm the exact current structure before replacing it — this task replaces the `Nav()` function and its rendering, not the `RequireAuth` wrapper or route tree.

- [ ] **Step 2: Create AppShell**

Create `src/components/layout/AppShell.tsx`:

```tsx
import { LogOut } from "lucide-react";
import { Outlet } from "react-router-dom";
import { useAuth } from "@/auth/AuthProvider";
import { branding } from "@/config/branding";
import { Button } from "@/components/ui/button";
import { SidebarProvider, SidebarInset, SidebarTrigger } from "@/components/ui/sidebar";
import { TooltipProvider } from "@/components/ui/tooltip";
import { AppSidebar } from "./AppSidebar";
import { ThemeToggle } from "@/theme/ThemeToggle";

export function AppShell() {
  const { signOutUser } = useAuth();

  return (
    <TooltipProvider>
      <SidebarProvider>
        <AppSidebar />
        <SidebarInset>
          <header className="flex h-12 shrink-0 items-center gap-2 border-b px-2">
            <SidebarTrigger />
            <span className="text-sm font-medium text-muted-foreground">{branding.appName}</span>
            <ThemeToggle variant="header" />
            <Button variant="ghost" size="sm" className="ml-auto" onClick={() => void signOutUser()}>
              <LogOut className="h-4 w-4" />
              Log out
            </Button>
          </header>
          <div className="min-h-0 flex-1 overflow-auto p-4">
            <Outlet />
          </div>
        </SidebarInset>
      </SidebarProvider>
    </TooltipProvider>
  );
}
```

- [ ] **Step 3: Rewrite Layout.tsx**

Replace `src/app/Layout.tsx`'s entire contents with:

```tsx
import { RequireAuth } from "@/auth/RequireRole";
import { AppShell } from "@/components/layout/AppShell";

export function Layout() {
  return (
    <RequireAuth>
      <AppShell />
    </RequireAuth>
  );
}
```

(`AppShell` renders `<Outlet />` itself, so `Layout` no longer needs to import or render it directly. The `ROUTES` array and `Nav()` function are fully replaced by `AppSidebar` — Task 4 — and are deleted here.)

- [ ] **Step 4: Wrap the app in ThemeProvider**

In `src/app/App.tsx`, add the import:

```tsx
import { ThemeProvider } from "@/theme/ThemeProvider";
```

Replace the `App()` function's return statement:

```tsx
export function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <AuthProvider>
        <SyncLifecycle />
        <RouterProvider router={router} />
      </AuthProvider>
    </QueryClientProvider>
  );
}
```

with:

```tsx
export function App() {
  return (
    <ThemeProvider>
      <QueryClientProvider client={queryClient}>
        <AuthProvider>
          <SyncLifecycle />
          <RouterProvider router={router} />
        </AuthProvider>
      </QueryClientProvider>
    </ThemeProvider>
  );
}
```

**This alone is not sufficient** — `App.test.tsx`'s `renderAt()` helper builds its own render tree directly from the exported `appRoutes` (`QueryClientProvider` > `AuthProvider` > `RouterProvider`), bypassing `App()` entirely (its own comment explains why: `createHashRouter` reads `window.location.hash` directly, which isn't test-controllable, so tests use `createMemoryRouter` instead). Since `AppShell` (rendered via `Layout`, reached by every authenticated-route test) calls `useTheme()` through `ThemeToggle`, every one of those tests will throw `"useTheme outside ThemeProvider"` once it renders `Layout` — not a hypothetical risk, this will happen. Fix `App.test.tsx` in Step 6 below, not by discovering it and improvising.

- [ ] **Step 5: Update LoginPage to use the branding config**

In `src/auth/LoginPage.tsx`, add the import:

```tsx
import { branding } from "@/config/branding";
```

Replace line 34:

```tsx
<h1 className="text-xl font-bold">NovaPOS</h1>
```

with:

```tsx
<h1 className="text-xl font-bold">{branding.appName}</h1>
```

- [ ] **Step 6: Fix App.test.tsx's renderAt() helper**

In `src/app/App.test.tsx`, add the import:

```tsx
import { ThemeProvider } from "@/theme/ThemeProvider";
```

Replace `renderAt()`'s `render(...)` call:

```tsx
  render(
    <QueryClientProvider client={qc}>
      <AuthProvider>
        <RouterProvider router={router} />
      </AuthProvider>
    </QueryClientProvider>,
  );
```

with:

```tsx
  render(
    <ThemeProvider>
      <QueryClientProvider client={qc}>
        <AuthProvider>
          <RouterProvider router={router} />
        </AuthProvider>
      </QueryClientProvider>
    </ThemeProvider>,
  );
```

Also add, inside the existing `beforeEach(() => { invokeMock.mockReset(); ... })` block (or as its own `beforeEach`), a `localStorage.clear()` call — `ThemeProvider` reads `localStorage["novapos-theme"]` on every mount, and jsdom's `localStorage` persists across tests within the same file otherwise, which could leak a `"dark"` value set by one test into the next test's initial render.

- [ ] **Step 7: Run the full frontend test suite**

Run: `npx vitest run`
Expected: all tests pass, including every `App.test.tsx` test that reaches an authenticated route (Steps 4 and 6 above are exactly what makes this pass, not incidental). If anything else fails, read the failure carefully — a likely secondary cause is a `TooltipProvider`/`SidebarProvider` context missing from some other test's render tree (add it there, following the pattern in Task 4's `AppSidebar.test.tsx`), not a real behavioral regression. Do not weaken any assertion to make it pass — if a test's expectation is genuinely no longer true, that's a sign this task's implementation diverged from the Global Constraints, not that the test needs loosening.

- [ ] **Step 8: Commit**

```bash
git add src/components/layout/AppShell.tsx src/app/Layout.tsx src/app/App.tsx src/auth/LoginPage.tsx src/app/App.test.tsx
git commit -m "feat(desktop): replace flat nav bar with AppShell sidebar layout"
```

---

### Task 6: Settings Appearance tab

**Files:**
- Modify: `src/features/settings/SettingsPage.tsx`
- Create: `src/features/settings/SettingsPage.test.tsx` (no test file for this component exists yet — confirmed via `find src/features/settings -iname "SettingsPage.test.tsx"`)

**Interfaces:**
- Consumes: `ThemeToggle` (Task 3, `variant="settings"`).

- [ ] **Step 1: Write the failing test**

Create `src/features/settings/SettingsPage.test.tsx`:

```tsx
import { describe, it, expect } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider, QueryClient } from "@tanstack/react-query";
import { ThemeProvider } from "@/theme/ThemeProvider";
import SettingsPage from "./SettingsPage";

function renderSettings() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <ThemeProvider>
      <QueryClientProvider client={qc}>
        <SettingsPage />
      </QueryClientProvider>
    </ThemeProvider>,
  );
}

describe("SettingsPage Appearance tab", () => {
  it("shows a theme selector under the Appearance tab", async () => {
    renderSettings();
    const user = userEvent.setup();

    await user.click(screen.getByRole("tab", { name: "Appearance" }));
    expect(screen.getByRole("combobox")).toBeInTheDocument();
  });
});
```

(`ThemeToggle` — rendered once the Appearance tab opens — calls `useTheme()`, so `renderSettings()` must wrap in `ThemeProvider` the same way Task 5 Step 6 fixes `App.test.tsx`'s `renderAt()` for the same reason.)

- [ ] **Step 2: Run the test to verify it fails**

Run: `npx vitest run src/features/settings/SettingsPage.test.tsx`
Expected: FAIL — no tab named "Appearance" exists yet.

- [ ] **Step 3: Add the Appearance tab**

In `src/features/settings/SettingsPage.tsx`, add the import:

```tsx
import { ThemeToggle } from "@/theme/ThemeToggle";
```

Add a new `TabsTrigger` after the existing `"backup"` one:

```tsx
<TabsTrigger value="appearance">Appearance</TabsTrigger>
```

Add a new `TabsContent` after the existing `"backup"` one:

```tsx
<TabsContent value="appearance">
  <div className="space-y-2">
    <p className="text-sm font-medium">Theme</p>
    <ThemeToggle variant="settings" />
  </div>
</TabsContent>
```

- [ ] **Step 4: Run the test to verify it passes**

Run: `npx vitest run src/features/settings/SettingsPage.test.tsx`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add src/features/settings/SettingsPage.tsx src/features/settings/SettingsPage.test.tsx
git commit -m "feat(desktop): add Appearance tab to Settings for theme selection"
```

---

### Task 7: E2e verification

**Files:**
- Modify: `e2e/specs/01-auth.spec.ts`

**Interfaces:**
- Consumes: everything from Tasks 1-6, running against the real compiled app.

- [ ] **Step 1: Add a theme toggle check to 01-auth.spec.ts**

In `e2e/specs/01-auth.spec.ts`, the "logs in with username + PIN..." test already reaches the dashboard before logging out. Insert this block immediately before its existing `await page.getByRole("button", { name: "Log out" }).click();` line — the theme toggle (Task 3/5) is available on every authenticated page, so this verifies it actually applies the `dark` class, not just that it renders.

Each e2e run wipes the whole AppData directory including `localStorage`
(`wipeE2eAppData()` in `global-setup.ts`), so the app always starts at
`theme: "system"` — but "system" *resolves* to whatever this machine's
actual OS color-scheme preference is, which the test can't assume is
light. Don't assert anything about the pre-click state. `cycleTheme()`'s
transition FROM `"system"` is deterministically `"light"` regardless of
what `"system"` currently resolves to (`CYCLE = ["light","dark","system"]`,
next after index 2 is index 0), so the first two clicks land on known
states even though the starting resolved state is unknown:

```ts
  const html = page.locator("html");
  await page.getByRole("button", { name: /toggle theme/i }).click(); // system -> light
  await expect(html).not.toHaveClass(/dark/);
  await page.getByRole("button", { name: /toggle theme/i }).click(); // light -> dark
  await expect(html).toHaveClass(/dark/);
  await page.getByRole("button", { name: /toggle theme/i }).click(); // dark -> system (back to default)
```

- [ ] **Step 2: Run 01-auth.spec.ts in isolation**

Run: `npx playwright test --config e2e/playwright.config.ts e2e/specs/01-auth.spec.ts --reporter=list`
Expected: both tests pass, including the new theme-toggle assertions.

- [ ] **Step 3: Run the full 9-spec suite twice**

Run: `npm run test:e2e -- --reporter=list` (twice, back to back)
Expected: 10 passed both times — confirms the Global Constraints' compatibility requirement held: every other spec's `navigateTo()` calls needed zero changes.

- [ ] **Step 4: Run the full verification bar**

Run, in order:
- `npx vitest run` — expect all tests pass.
- `cd src-tauri && cargo test --lib -- --test-threads=1` — expect 160/160 (reseed with `cargo run --bin seed` first if a prior `cargo test` run wiped the shared `users` table — see this project's own established gotcha).
- `npm run build` — expect a clean build with no new TypeScript errors.

- [ ] **Step 5: Commit**

```bash
git add e2e/specs/01-auth.spec.ts
git commit -m "test(e2e): verify the header theme toggle applies the dark class"
```
