import { useEffect } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createHashRouter, Navigate, RouterProvider, type RouteObject } from "react-router-dom";
import { AuthProvider } from "@/auth-tauri/AuthProvider";
import { RequireRole } from "@/auth/RequireRole";
import LoginPage from "@/auth/LoginPage";
import { createSyncOrchestrator } from "@/data/repositories-tauri/syncOrchestrator";
import { TauriLayout } from "./TauriLayout";
import DashboardPage from "@/features/dashboard/DashboardPage";
import CategoriesPage from "@/features/categories/CategoriesPage";
import ProductsPage from "@/features/products/ProductsPage";
import CustomersPage from "@/features/customers/CustomersPage";
import PosPage from "@/features/pos/PosPage";
import InvoicesPage from "@/features/invoices/InvoicesPage";
import SuppliersPage from "@/features/suppliers/SuppliersPage";
import PurchasesPage from "@/features/purchases/PurchasesPage";
import ReportsPage from "@/features/reports/ReportsPage";
import SettingsPage from "@/features/settings/SettingsPage";

// Same defaults as the real Firebase web app's QueryClient (src/app/router.tsx).
const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 60_000, retry: 1 } },
});

// Exported (not just used inline below) so tests can build their own
// `createMemoryRouter(tauriRoutes, { initialEntries: [...] })` with a
// controlled starting URL -- createHashRouter reads window.location.hash
// directly, which isn't test-controllable the same way.
export const tauriRoutes: RouteObject[] = [
  { path: "/login", element: <LoginPage /> },
  {
    element: <TauriLayout />,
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

const router = createHashRouter(tauriRoutes);

// The sync loop starts on app launch regardless of auth state (matching the
// prior TauriApp.tsx's exact timing -- its useEffect lived in the
// unconditionally-rendered LoginGate, not behind the login check), so data
// is already syncing by the time a user does sign in, rather than waiting
// an extra cycle after login.
function SyncLifecycle() {
  useEffect(() => {
    const orchestrator = createSyncOrchestrator();
    orchestrator.start();
    return () => orchestrator.stop();
  }, []);
  return null;
}

export function TauriApp() {
  return (
    <QueryClientProvider client={queryClient}>
      <AuthProvider>
        <SyncLifecycle />
        <RouterProvider router={router} />
      </AuthProvider>
    </QueryClientProvider>
  );
}
