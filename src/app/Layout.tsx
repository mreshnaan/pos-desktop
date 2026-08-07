import { RequireAuth } from "@/auth/RequireRole";
import { AppShell } from "@/components/layout/AppShell";

export function Layout() {
  return (
    <RequireAuth>
      <AppShell />
    </RequireAuth>
  );
}
