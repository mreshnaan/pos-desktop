import { Outlet, useLocation, useNavigate } from "react-router-dom";
import { RequireAuth } from "@/auth/RequireRole";

const TAURI_ROUTES = [
  { path: "/dashboard", label: "Dashboard" },
  { path: "/categories", label: "Categories" },
  { path: "/products", label: "Products" },
  { path: "/customers", label: "Customers" },
  { path: "/pos", label: "POS" },
  { path: "/invoices", label: "Invoices" },
  { path: "/suppliers", label: "Suppliers" },
  { path: "/purchases", label: "Purchases" },
] as const;

// Minimal, Tauri-only nav -- NOT a reuse of the real app's Layout.tsx/nav.ts,
// which list all ten app sections. Most of those have no working Tauri page
// yet; reusing that nav verbatim would show live-looking links to pages
// that don't work in this build. This scopes the nav to exactly the three
// pages that actually exist here today (see the design spec §4).
function TauriNav() {
  const location = useLocation();
  const navigate = useNavigate();
  return (
    <nav style={{ display: "flex", gap: "0.5rem", padding: "0.5rem 0" }}>
      {TAURI_ROUTES.map((route) => (
        <button
          key={route.path}
          disabled={location.pathname === route.path}
          onClick={() => navigate(route.path)}
        >
          {route.label}
        </button>
      ))}
    </nav>
  );
}

export function TauriLayout() {
  return (
    <RequireAuth>
      <TauriNav />
      <Outlet />
    </RequireAuth>
  );
}
