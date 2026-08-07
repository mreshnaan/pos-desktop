import { useEffect } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createHashRouter, Navigate, RouterProvider, type RouteObject } from "react-router-dom";
import { AuthProvider } from "@/auth/AuthProvider";
import { RequireRole } from "@/auth/RequireRole";
import LoginPage from "@/auth/LoginPage";
import { createSyncOrchestrator } from "@/data/repositories/syncOrchestrator";
import { ThemeProvider } from "@/theme/ThemeProvider";
import { Layout } from "./Layout";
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
    const orchestrator = createSyncOrchestrator();
    orchestrator.start();
    return () => orchestrator.stop();
  }, []);
  return null;
}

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
