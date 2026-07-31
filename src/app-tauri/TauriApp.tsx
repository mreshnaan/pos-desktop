import { useEffect, useState } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { AuthProvider, useAuth } from "@/auth-tauri/AuthProvider";
import { createSyncOrchestrator } from "@/data/repositories-tauri/syncOrchestrator";
import CategoriesPage from "@/features/categories/CategoriesPage";
import ProductsPage from "@/features/products/ProductsPage";
import CustomersPage from "@/features/customers/CustomersPage";

// Same defaults as the real Firebase web app's QueryClient (src/app/router.tsx)
// — ProductsPage.tsx is unmodified feature code and its useQuery/useInfiniteQuery
// calls (via useInfiniteList) throw "No QueryClient set" without a
// QueryClientProvider somewhere above them in the tree; CategoriesPage never
// hit this because it doesn't use react-query at all.
const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 60_000, retry: 1 } },
});

// This build has no router yet (see task-8-brief.md — adding one is out of
// scope for "wire in Products for verification"). A tab toggle is the
// smallest thing that lets a human manually verify both Categories and
// Products against the real, unmodified feature pages.
type Tab = "categories" | "products" | "customers";

function Nav({ tab, onChange }: { tab: Tab; onChange: (tab: Tab) => void }) {
  return (
    <nav style={{ display: "flex", gap: "0.5rem", padding: "0.5rem 0" }}>
      <button disabled={tab === "categories"} onClick={() => onChange("categories")}>
        Categories
      </button>
      <button disabled={tab === "products"} onClick={() => onChange("products")}>
        Products
      </button>
      <button disabled={tab === "customers"} onClick={() => onChange("customers")}>
        Customers
      </button>
    </nav>
  );
}

function LoginGate() {
  const { user, loading, signIn } = useAuth();
  const [tab, setTab] = useState<Tab>("categories");

  useEffect(() => {
    const orchestrator = createSyncOrchestrator();
    orchestrator.start();
    return () => orchestrator.stop();
  }, []);

  if (loading) return <div>Loading...</div>;
  if (!user) {
    // Dev-only convenience: nothing must ship a hardcoded credential into a
    // `desktop:build` release. `import.meta.env.DEV` is Vite's own build-mode
    // flag, false in a production build, so this button doesn't even render
    // there (a real login form is planned for a later phase).
    if (import.meta.env.DEV) {
      return (
        <button
          onClick={() => {
            void signIn("admin@novapos.test", "admin123");
          }}
        >
          Sign in as seeded admin (dev proof only)
        </button>
      );
    }
    return <div>Sign-in required. (A real login form is planned for a later phase.)</div>;
  }
  return (
    <>
      <Nav tab={tab} onChange={setTab} />
      {tab === "categories" ? <CategoriesPage /> : tab === "products" ? <ProductsPage /> : <CustomersPage />}
    </>
  );
}

export function TauriApp() {
  return (
    <QueryClientProvider client={queryClient}>
      <AuthProvider>
        <LoginGate />
      </AuthProvider>
    </QueryClientProvider>
  );
}
