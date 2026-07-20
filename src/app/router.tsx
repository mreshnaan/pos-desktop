import { lazy, Suspense } from "react";
import { createBrowserRouter, RouterProvider } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { AuthProvider } from "@/auth/AuthProvider";
import { RequireAuth, RequireRole } from "@/auth/RequireRole";
import Layout from "./Layout";

const LoginPage = lazy(() => import("@/auth/LoginPage"));
const DashboardPage = lazy(() => import("@/features/dashboard/DashboardPage"));
const PosPage = lazy(() => import("@/features/pos/PosPage"));
const ProductsPage = lazy(() => import("@/features/products/ProductsPage"));
const CategoriesPage = lazy(() => import("@/features/categories/CategoriesPage"));
const CustomersPage = lazy(() => import("@/features/customers/CustomersPage"));
const SuppliersPage = lazy(() => import("@/features/suppliers/SuppliersPage"));
const PurchasesPage = lazy(() => import("@/features/purchases/PurchasesPage"));
const InvoicesPage = lazy(() => import("@/features/invoices/InvoicesPage"));
const ReportsPage = lazy(() => import("@/features/reports/ReportsPage"));
const SettingsPage = lazy(() => import("@/features/settings/SettingsPage"));

const wrap = (el: React.ReactNode) => (
  <Suspense fallback={<div className="p-8">Loading…</div>}>{el}</Suspense>
);
const admin = (el: React.ReactNode) => wrap(<RequireRole role="admin">{el}</RequireRole>);

const router = createBrowserRouter([
  { path: "/login", element: wrap(<LoginPage />) },
  {
    element: (
      <RequireAuth>
        <Layout />
      </RequireAuth>
    ),
    children: [
      { path: "/", element: wrap(<DashboardPage />) },
      { path: "/pos", element: wrap(<PosPage />) },
      { path: "/products", element: wrap(<ProductsPage />) },
      { path: "/categories", element: admin(<CategoriesPage />) },
      { path: "/customers", element: wrap(<CustomersPage />) },
      { path: "/suppliers", element: admin(<SuppliersPage />) },
      { path: "/purchases", element: admin(<PurchasesPage />) },
      { path: "/invoices", element: wrap(<InvoicesPage />) },
      { path: "/reports", element: admin(<ReportsPage />) },
      { path: "/settings", element: admin(<SettingsPage />) },
    ],
  },
]);

const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 60_000, retry: 1 } },
});

export function AppRouter() {
  return (
    <QueryClientProvider client={queryClient}>
      <AuthProvider>
        <RouterProvider router={router} />
      </AuthProvider>
    </QueryClientProvider>
  );
}
