import { lazy, useEffect, useState } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createHashRouter, Navigate, RouterProvider, type RouteObject } from "react-router-dom";
import { invoke } from "@tauri-apps/api/core";
import { Toaster } from "sonner";
import { AuthProvider } from "@/auth/AuthProvider";
import { FirstRunSetup } from "@/auth/FirstRunSetup";
import { RequireRole } from "@/auth/RequireRole";
import LoginPage from "@/auth/LoginPage";
import { remoteConfigRepo } from "@/data/repositories/remoteConfig";
import { createSyncOrchestrator } from "@/data/repositories/syncOrchestrator";
import { ThemeProvider } from "@/theme/ThemeProvider";
import { Layout } from "./Layout";

// Lazy so each page's code (and whatever it pulls in, e.g. pdfmake via
// invoices/quotations) only loads when its route is actually visited,
// instead of all pages loading in one bundle at app startup. AppShell wraps
// the routed <Outlet /> in the <Suspense> boundary these need.
const DashboardPage = lazy(() => import("@/features/dashboard/DashboardPage"));
const CategoriesPage = lazy(() => import("@/features/categories/CategoriesPage"));
const ProductsPage = lazy(() => import("@/features/products/ProductsPage"));
const CustomersPage = lazy(() => import("@/features/customers/CustomersPage"));
const PosPage = lazy(() => import("@/features/pos/PosPage"));
const InvoicesPage = lazy(() => import("@/features/invoices/InvoicesPage"));
const QuotationsPage = lazy(() => import("@/features/quotations/QuotationsPage"));
const SuppliersPage = lazy(() => import("@/features/suppliers/SuppliersPage"));
const PurchasesPage = lazy(() => import("@/features/purchases/PurchasesPage"));
const ReportsPage = lazy(() => import("@/features/reports/ReportsPage"));
const SettingsPage = lazy(() => import("@/features/settings/SettingsPage"));

const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 60_000, retry: 1 } },
});

// Exported so tests can build a controlled createMemoryRouter -- createHashRouter
// reads window.location.hash directly, which isn't test-controllable.
export const appRoutes: RouteObject[] = [
  { path: "/login", element: <LoginPage /> },
  {
    element: <Layout />,
    children: [
      { index: true, element: <Navigate to="/dashboard" replace /> },
      { path: "/dashboard", element: <DashboardPage /> },
      {
        path: "/categories",
        element: (
          <RequireRole role="admin">
            <CategoriesPage />
          </RequireRole>
        ),
      },
      { path: "/products", element: <ProductsPage /> },
      { path: "/customers", element: <CustomersPage /> },
      { path: "/pos", element: <PosPage /> },
      { path: "/invoices", element: <InvoicesPage /> },
      { path: "/quotations", element: <QuotationsPage /> },
      {
        path: "/suppliers",
        element: (
          <RequireRole role="admin">
            <SuppliersPage />
          </RequireRole>
        ),
      },
      {
        path: "/purchases",
        element: (
          <RequireRole role="admin">
            <PurchasesPage />
          </RequireRole>
        ),
      },
      {
        path: "/reports",
        element: (
          <RequireRole role="admin">
            <ReportsPage />
          </RequireRole>
        ),
      },
      {
        path: "/settings",
        element: (
          <RequireRole role="admin">
            <SettingsPage />
          </RequireRole>
        ),
      },
    ],
  },
];

const router = createHashRouter(appRoutes);

// Sync starts on launch, not after login, so data is already syncing by sign-in.
function SyncLifecycle() {
  useEffect(() => {
    const orchestrator = createSyncOrchestrator(queryClient);
    orchestrator.start();
    return () => orchestrator.stop();
  }, []);
  return null;
}

// This is a desktop app, not a browser tab -- the WebView's native
// right-click menu (Save As, Print, Reload, Inspect) and reload/print
// shortcuts have no place here. Dev-only: skipped so `npm run dev` keeps
// normal browser devtools access.
function DisableWebviewChrome() {
  useEffect(() => {
    if (import.meta.env.DEV) return;
    const onContextMenu = (e: MouseEvent) => e.preventDefault();
    const onKeyDown = (e: KeyboardEvent) => {
      const key = e.key.toLowerCase();
      if (key === "f5" || ((e.ctrlKey || e.metaKey) && ["r", "p", "s", "u"].includes(key))) {
        e.preventDefault();
      }
    };
    window.addEventListener("contextmenu", onContextMenu);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("contextmenu", onContextMenu);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, []);
  return null;
}

// Needed only when there's no local user AND no remote configured -- a
// device with a configured remote but an empty local cache should fall
// through to login instead, where do_login's remote fallback applies.
export function useFirstRunCheck(): "loading" | "needed" | "not-needed" {
  const [state, setState] = useState<"loading" | "needed" | "not-needed">("loading");
  useEffect(() => {
    async function check() {
      const [hasUsers, status] = await Promise.all([
        invoke<boolean>("has_any_local_users"),
        remoteConfigRepo.getStatus(),
      ]);
      setState(hasUsers || status.configured ? "not-needed" : "needed");
    }
    check().catch(() => setState("not-needed")); // fail open to login
  }, []);
  return state;
}

export function App() {
  const firstRun = useFirstRunCheck();

  if (firstRun === "loading") return null;
  if (firstRun === "needed") {
    return (
      <ThemeProvider>
        <Toaster />
        <DisableWebviewChrome />
        <FirstRunSetup onComplete={() => window.location.reload()} />
      </ThemeProvider>
    );
  }

  return (
    <ThemeProvider>
      <Toaster />
      <DisableWebviewChrome />
      <QueryClientProvider client={queryClient}>
        <AuthProvider>
          <SyncLifecycle />
          <RouterProvider router={router} />
        </AuthProvider>
      </QueryClientProvider>
    </ThemeProvider>
  );
}
