import { Outlet, useLocation, useNavigate } from "react-router-dom";
import { RequireAuth } from "@/auth/RequireRole";
import { useAuth } from "@/auth/AuthProvider";

const ROUTES = [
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

// Hides admin-only buttons for non-admins; RequireRole (App.tsx) is what
// actually blocks direct navigation.
function Nav() {
  const location = useLocation();
  const navigate = useNavigate();
  const { isAdmin, signOutUser } = useAuth();
  return (
    <nav style={{ display: "flex", gap: "0.5rem", padding: "0.5rem 0" }}>
      {ROUTES.filter((route) => !route.adminOnly || isAdmin).map((route) => (
        <button
          key={route.path}
          disabled={location.pathname === route.path}
          onClick={() => navigate(route.path)}
        >
          {route.label}
        </button>
      ))}
      <button onClick={() => void signOutUser()}>Log out</button>
    </nav>
  );
}

export function Layout() {
  return (
    <RequireAuth>
      <Nav />
      <Outlet />
    </RequireAuth>
  );
}
