import { describe, it, expect, vi, beforeEach, beforeAll } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createMemoryRouter, RouterProvider } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { tauriRoutes } from "./TauriApp";
import { AuthProvider } from "@/auth-tauri/AuthProvider";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));
vi.mock("@/data/repositories/categories", async () => await import("@/data/repositories-tauri/categories"));
vi.mock("@/data/repositories/products", async () => await import("@/data/repositories-tauri/products"));
vi.mock("@/data/repositories/customers", async () => await import("@/data/repositories-tauri/customers"));
vi.mock("@/data/repositories/payments", async () => await import("@/data/repositories-tauri/payments"));
vi.mock("@/data/repositories/ledger", async () => await import("@/data/repositories-tauri/ledger"));
vi.mock("@/data/repositories/sales", async () => await import("@/data/repositories-tauri/sales"));
vi.mock("@/data/repositories/settings", async () => await import("@/data/repositories-tauri/settings"));
vi.mock("@/data/repositories/users", async () => await import("@/data/repositories-tauri/users"));
vi.mock("@/data/repositories/summaries", async () => await import("@/data/repositories-tauri/summaries"));
vi.mock("@/data/repositories/suppliers", async () => await import("@/data/repositories-tauri/suppliers"));
vi.mock("@/data/repositories/purchases", async () => await import("@/data/repositories-tauri/purchases"));
// ProductsPage.tsx and ReceivePaymentDialog.tsx (both real, unmodified feature
// code rendered via CategoriesPage/ProductsPage/CustomersPage below) import
// `useAuth` from "@/auth/AuthProvider" -- the Firebase-backed module -- for
// isAdmin/uid. In the real Tauri build this gets redirected to
// src/auth-tauri/AuthProvider.tsx by vite.config.ts's `NOVAPOS_TARGET=tauri`
// alias, but that alias is only active for the `dev:tauri`/`build:tauri`
// scripts -- never for `vitest run` (the plain `test` script never sets that
// env var) -- so without this mock, mounting /products or /customers here
// would call the real src/auth/AuthProvider.tsx's useAuth(), which throws
// "useAuth outside AuthProvider" (this test tree only wraps in
// auth-tauri/AuthProvider's <AuthProvider>, a different Context object) and,
// separately, that module also unconditionally calls firebase/app's
// initializeApp() at import time, which this test has no business loading.
// Mocking by resolved module id (Vitest, unlike Vite's own alias, matches
// this way) also covers LoginPage.tsx/RequireRole.tsx's `./AuthProvider`
// relative import, since it resolves to the same file.
vi.mock("@/auth/AuthProvider", async () => await import("@/auth-tauri/AuthProvider"));

const SEEDED_USER = {
  id: "11111111-1111-1111-1111-111111111111",
  name: "Admin",
  role: "admin" as const,
  active: true,
};

const SEEDED_CASHIER = {
  id: "22222222-2222-2222-2222-222222222222",
  name: "Cashier",
  role: "cashier" as const,
  active: true,
};

function renderAt(initialPath: string) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createMemoryRouter(tauriRoutes, { initialEntries: [initialPath] });
  // `tauriRoutes` is just the route tree -- TauriApp.tsx itself is what wraps
  // <RouterProvider> in <AuthProvider> (see TauriApp.tsx's `TauriApp()`).
  // Since this test builds its own RouterProvider directly around
  // `tauriRoutes` (to get a test-controllable `initialEntries`, per the
  // comment on `tauriRoutes`'s export), it has to reproduce that same
  // wrapping here, or every route under it sees `useAuth()` with no
  // Provider above it at all and throws "useAuth outside AuthProvider".
  render(
    <QueryClientProvider client={qc}>
      <AuthProvider>
        <RouterProvider router={router} />
      </AuthProvider>
    </QueryClientProvider>,
  );
  return router;
}

describe("TauriApp routing", () => {
  // jsdom has no pointer-capture/scrollIntoView APIs; Radix Dialog (opened by
  // the new end-to-end Settings/Users test below) touches them via
  // userEvent's pointer event sequence and its focus trap. See the same
  // polyfill in ProductFormDialog.test.tsx.
  beforeAll(() => {
    Element.prototype.hasPointerCapture ??= () => false;
    Element.prototype.releasePointerCapture ??= () => {};
    Element.prototype.scrollIntoView ??= () => {};
  });

  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "list_categories") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "list_customers") return Promise.resolve([[], null]);
      return Promise.resolve(undefined);
    });
  });

  it("redirects an unauthenticated visit to /categories to /login", async () => {
    renderAt("/categories");
    await waitFor(() => expect(screen.getByText("NovaPOS")).toBeInTheDocument());
    // LoginPage.tsx's only heading-like text is the "NovaPOS" title inside
    // its form -- its presence confirms LoginPage rendered, i.e. RequireAuth
    // redirected here rather than rendering CategoriesPage.
    expect(screen.getByLabelText("Email")).toBeInTheDocument();
  });

  it("navigates to /dashboard after a successful login", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_USER.id, name: SEEDED_USER.name, role: SEEDED_USER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "list_categories") return Promise.resolve([]);
      if (cmd === "get_daily_summaries") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "get_total_dues") return Promise.resolve(0);
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "admin@novapos.test");
    await user.type(screen.getByLabelText("Password"), "admin123");
    await user.click(screen.getByRole("button", { name: "Sign in" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/dashboard"));
  });

  it("switches between tabs via real route changes", async () => {
    // Rendering directly at an authenticated route isn't possible without a
    // real sign-in first -- RequireAuth gates on AuthProvider's own React
    // state, not the URL -- so this test signs in first, exactly like the
    // previous test, then exercises tab navigation from there.
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_USER.id, name: SEEDED_USER.name, role: SEEDED_USER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "list_categories") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "list_customers") return Promise.resolve([[], null]);
      if (cmd === "get_daily_summaries") return Promise.resolve([]);
      if (cmd === "get_total_dues") return Promise.resolve(0);
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "admin@novapos.test");
    await user.type(screen.getByLabelText("Password"), "admin123");
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/dashboard"));

    await user.click(screen.getByText("Categories"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/categories"));

    await user.click(screen.getByText("Products"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/products"));

    await user.click(screen.getByText("Customers"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/customers"));
  });

  it("navigates to POS and Invoices via real route changes", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_USER.id, name: SEEDED_USER.name, role: SEEDED_USER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "list_categories") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "list_customers") return Promise.resolve([[], null]);
      if (cmd === "list_sales") return Promise.resolve([[], null]);
      if (cmd === "get_daily_summaries") return Promise.resolve([]);
      if (cmd === "get_total_dues") return Promise.resolve(0);
      if (cmd === "list_users") return Promise.resolve([]);
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "admin@novapos.test");
    await user.type(screen.getByLabelText("Password"), "admin123");
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/dashboard"));

    await user.click(screen.getByText("POS"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/pos"));
    expect(screen.getByPlaceholderText("Scan barcode or type product name… (F2)")).toBeInTheDocument();

    await user.click(screen.getByText("Invoices"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/invoices"));
    // The nav button and InvoicesPage's <h1> both render the literal text
    // "Invoices", so a plain getByText/findByText("Invoices") matches two
    // elements and throws -- scope to the heading role to disambiguate.
    expect(await screen.findByRole("heading", { name: "Invoices" })).toBeInTheDocument();
  });

  it("navigates to Dashboard and the index route redirects there", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_USER.id, name: SEEDED_USER.name, role: SEEDED_USER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "get_daily_summaries") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "get_total_dues") return Promise.resolve(0);
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "admin@novapos.test");
    await user.type(screen.getByLabelText("Password"), "admin123");
    await user.click(screen.getByRole("button", { name: "Sign in" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/dashboard"));
    expect(await screen.findByRole("heading", { name: "Dashboard" })).toBeInTheDocument();
  });

  it("navigates to Suppliers and Purchases via real route changes", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_USER.id, name: SEEDED_USER.name, role: SEEDED_USER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "get_daily_summaries") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "get_total_dues") return Promise.resolve(0);
      if (cmd === "list_suppliers") return Promise.resolve([[], null]);
      if (cmd === "list_purchases") return Promise.resolve([[], null]);
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "admin@novapos.test");
    await user.type(screen.getByLabelText("Password"), "admin123");
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/dashboard"));

    await user.click(screen.getByText("Suppliers"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/suppliers"));
    expect(await screen.findByRole("heading", { name: "Suppliers" })).toBeInTheDocument();

    await user.click(screen.getByText("Purchases"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/purchases"));
    expect(await screen.findByRole("heading", { name: "Purchases" })).toBeInTheDocument();
  });

  it("hides admin-only nav buttons and redirects direct navigation for a non-admin user", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_CASHIER.id, name: SEEDED_CASHIER.name, role: SEEDED_CASHIER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "get_daily_summaries") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "get_total_dues") return Promise.resolve(0);
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "cashier@novapos.test");
    await user.type(screen.getByLabelText("Password"), "cashier123");
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/dashboard"));

    // The nav filter hides admin-only buttons entirely for a non-admin user.
    expect(screen.queryByText("Reports")).not.toBeInTheDocument();
    expect(screen.queryByText("Categories")).not.toBeInTheDocument();
    expect(screen.queryByText("Suppliers")).not.toBeInTheDocument();
    expect(screen.queryByText("Purchases")).not.toBeInTheDocument();
    expect(screen.queryByText("Settings")).not.toBeInTheDocument();

    // Direct navigation (e.g. a stale bookmark) must still be blocked by
    // RequireRole at the route level, not just hidden from the nav.
    router.navigate("/reports");
    await waitFor(() => expect(router.state.location.pathname).toBe("/dashboard"));
  });

  it("navigates to Reports via a real route change", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_USER.id, name: SEEDED_USER.name, role: SEEDED_USER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "get_daily_summaries") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "get_total_dues") return Promise.resolve(0);
      if (cmd === "list_customers_with_dues") return Promise.resolve([]);
      if (cmd === "get_total_stock_value") return Promise.resolve(0);
      if (cmd === "list_users") return Promise.resolve([]);
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "admin@novapos.test");
    await user.type(screen.getByLabelText("Password"), "admin123");
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/dashboard"));

    await user.click(screen.getByText("Reports"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/reports"));
    expect(await screen.findByRole("heading", { name: "Reports" })).toBeInTheDocument();
  });

  it("navigates to Settings via a real route change", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_USER.id, name: SEEDED_USER.name, role: SEEDED_USER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "get_daily_summaries") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "get_total_dues") return Promise.resolve(0);
      if (cmd === "get_business_settings") return Promise.resolve(null);
      if (cmd === "get_invoicing_settings") return Promise.resolve(null);
      if (cmd === "list_users") return Promise.resolve([]);
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "admin@novapos.test");
    await user.type(screen.getByLabelText("Password"), "admin123");
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/dashboard"));

    await user.click(screen.getByText("Settings"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings"));
    expect(await screen.findByRole("heading", { name: "Settings" })).toBeInTheDocument();
  });

  it("creates a new user via the Settings page and the new user appears in the list", async () => {
    let listUsersCallCount = 0;
    invokeMock.mockImplementation((cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_remembered_user") return Promise.resolve(null);
      if (cmd === "login") {
        return Promise.resolve({ id: SEEDED_USER.id, name: SEEDED_USER.name, role: SEEDED_USER.role, active: true });
      }
      if (cmd === "remember_user") return Promise.resolve(undefined);
      if (cmd === "get_daily_summaries") return Promise.resolve([]);
      if (cmd === "list_products") return Promise.resolve([[], null]);
      if (cmd === "get_total_dues") return Promise.resolve(0);
      if (cmd === "get_business_settings") return Promise.resolve(null);
      if (cmd === "get_invoicing_settings") return Promise.resolve(null);
      if (cmd === "list_users") {
        listUsersCallCount += 1;
        if (listUsersCallCount === 1) return Promise.resolve([]);
        return Promise.resolve([{ id: "new-cashier-id", name: "New Cashier", role: "cashier", active: true }]);
      }
      if (cmd === "create_user") {
        expect(args).toEqual({
          email: "cashier2@novapos.test",
          password: "cashier123",
          name: "New Cashier",
          role: "cashier",
          active: true,
        });
        return Promise.resolve({ id: "new-cashier-id", name: "New Cashier", role: "cashier", active: true });
      }
      return Promise.resolve(undefined);
    });

    const router = renderAt("/login");
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Email"), "admin@novapos.test");
    await user.type(screen.getByLabelText("Password"), "admin123");
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/dashboard"));

    await user.click(screen.getByText("Settings"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings"));

    await user.click(screen.getByRole("tab", { name: "Users" }));
    await user.click(screen.getByRole("button", { name: "New user" }));

    await user.type(screen.getByLabelText("Name"), "New Cashier");
    await user.type(screen.getByLabelText("Email"), "cashier2@novapos.test");
    await user.type(screen.getByLabelText("Password"), "cashier123");
    await user.click(screen.getByRole("button", { name: "Create user" }));

    await waitFor(() => expect(screen.getByText("New Cashier")).toBeInTheDocument());
  });
});
