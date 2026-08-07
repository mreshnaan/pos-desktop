import { useLocation, useNavigate } from "react-router-dom";
import type { LucideIcon } from "lucide-react";
import { SidebarMenuButton, SidebarMenuItem } from "@/components/ui/sidebar";

export function NavItem({ path, label, icon: Icon }: { path: string; label: string; icon: LucideIcon }) {
  const location = useLocation();
  const navigate = useNavigate();
  const isActive = location.pathname === path;

  return (
    <SidebarMenuItem>
      <SidebarMenuButton isActive={isActive} tooltip={label} onClick={() => navigate(path)}>
        <Icon className="h-4 w-4 shrink-0" />
        <span>{label}</span>
      </SidebarMenuButton>
    </SidebarMenuItem>
  );
}
