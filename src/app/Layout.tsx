import { NavLink, Outlet } from "react-router-dom";
import { Toaster } from "sonner";
import { useAuth } from "@/auth/AuthProvider";
import { Button } from "@/components/ui/button";
import { NAV_ITEMS } from "./nav";
import { OnlineIndicator } from "./OnlineIndicator";
import { ErrorBoundary } from "./ErrorBoundary";

export default function Layout() {
  const { user, isAdmin, signOutUser } = useAuth();
  return (
    <div className="flex min-h-screen">
      <aside className="flex w-52 flex-col border-r bg-gray-900 p-3 text-gray-100">
        <div className="mb-4 px-2 text-lg font-bold">NovaPOS</div>
        <nav className="flex-1 space-y-1">
          {NAV_ITEMS.filter((i) => !i.adminOnly || isAdmin).map((i) => (
            <NavLink
              key={i.to}
              to={i.to}
              end={i.to === "/"}
              className={({ isActive }) =>
                `block rounded px-2 py-1.5 text-sm ${isActive ? "bg-gray-700" : "hover:bg-gray-800"}`
              }
            >
              {i.label}
            </NavLink>
          ))}
        </nav>
        <div className="space-y-2 px-2 text-xs">
          <div>
            {user?.name} ({user?.role})
          </div>
          <Button variant="secondary" size="sm" onClick={() => void signOutUser()}>
            Sign out
          </Button>
        </div>
      </aside>
      <main className="flex-1 bg-gray-50">
        <header className="flex items-center justify-end border-b bg-white px-4 py-2">
          <OnlineIndicator />
        </header>
        <ErrorBoundary>
          <div className="p-4">
            <Outlet />
          </div>
        </ErrorBoundary>
      </main>
      <Toaster richColors position="top-right" />
    </div>
  );
}
