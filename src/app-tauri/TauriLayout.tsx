import { Outlet, useLocation, useNavigate } from "react-router-dom";
import { RequireAuth } from "@/auth/RequireRole";
import { useAuth } from "@/auth-tauri/AuthProvider";

// adminOnly values copied verbatim from src/app/nav.ts (the real Firebase
// app's own nav list) for every path that exists in both.
const TAURI_ROUTES = [
  { path: "/dashboard", label: "Dashboard", adminOnly: false },
  { path: "/categories", label: "Categories", adminOnly: true },
  { path: "/products", label: "Products", adminOnly: false },
  { path: "/customers", label: "Customers", adminOnly: false },
  { path: "/pos", label: "POS", adminOnly: false },
  { path: "/invoices", label: "Invoices", adminOnly: false },
  { path: "/suppliers", label: "Suppliers", adminOnly: true },
  { path: "/purchases", label: "Purchases", adminOnly: true },
  { path: "/reports", label: "Reports", adminOnly: true },
  { path: "/settings", label: "Settings", adminOnly: true },
] as const;

// Minimal, Tauri-only nav -- NOT a reuse of the real app's Layout.tsx/nav.ts,
// which also lists Settings (not wired in the Tauri build yet). Admin-only
// entries are filtered out for non-admin users, mirroring
// src/app/Layout.tsx's `NAV_ITEMS.filter((i) => !i.adminOnly || isAdmin)`
// exactly. Route-level enforcement (RequireRole, in TauriApp.tsx) is what
// actually blocks direct navigation to a hidden path -- this filter only
// controls what's visibly clickable.
function TauriNav() {
  const location = useLocation();
  const navigate = useNavigate();
  const { isAdmin } = useAuth();
  return (
    <nav style={{ display: "flex", gap: "0.5rem", padding: "0.5rem 0" }}>
      {TAURI_ROUTES.filter((route) => !route.adminOnly || isAdmin).map((route) => (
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
