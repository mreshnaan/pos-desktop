import { LogOut } from "lucide-react";
import { Outlet } from "react-router-dom";
import { useAuth } from "@/auth/AuthProvider";
import { branding } from "@/config/branding";
import { Button } from "@/components/ui/button";
import { SidebarProvider, SidebarInset, SidebarTrigger } from "@/components/ui/sidebar";
import { TooltipProvider } from "@/components/ui/tooltip";
import { AppSidebar } from "./AppSidebar";
import { ThemeToggle } from "@/theme/ThemeToggle";

export function AppShell() {
  const { signOutUser } = useAuth();

  return (
    <TooltipProvider>
      <SidebarProvider>
        <AppSidebar />
        <SidebarInset>
          <header className="flex h-12 shrink-0 items-center gap-2 border-b px-2">
            <SidebarTrigger />
            <span className="text-sm font-medium text-muted-foreground">{branding.appName}</span>
            <ThemeToggle variant="header" />
            <Button variant="ghost" size="sm" className="ml-auto" onClick={() => void signOutUser()}>
              <LogOut className="h-4 w-4" />
              Log out
            </Button>
          </header>
          <div className="min-h-0 flex-1 overflow-auto p-4">
            <Outlet />
          </div>
        </SidebarInset>
      </SidebarProvider>
    </TooltipProvider>
  );
}
