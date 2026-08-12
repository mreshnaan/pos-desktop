import { useLocation, useNavigate } from "react-router-dom";
import type { LucideIcon } from "lucide-react";
import { SidebarMenuButton, SidebarMenuItem, useSidebar } from "@/components/ui/sidebar";

export function NavItem({ path, label, icon: Icon }: { path: string; label: string; icon: LucideIcon }) {
  const location = useLocation();
  const navigate = useNavigate();
  const { open } = useSidebar();
  const isActive = location.pathname === path;

  return (
    <SidebarMenuItem>
      <SidebarMenuButton isActive={isActive} tooltip={label} onClick={() => navigate(path)}>
        <Icon className="h-4 w-4 shrink-0" />
        {/* Collapsed rail: the button centers its (single) child via
            justify-center -- rendering the label hidden-but-present would
            still occupy flex layout width, pushing/clipping the icon
            instead of showing it centered alone. */}
        {open && <span>{label}</span>}
      </SidebarMenuButton>
    </SidebarMenuItem>
  );
}
