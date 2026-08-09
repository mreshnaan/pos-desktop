import {
  LayoutDashboard,
  Tags,
  Package,
  Users,
  ShoppingCart,
  Receipt,
  FileSpreadsheet,
  Truck,
  PackagePlus,
  BarChart3,
  Settings,
  type LucideIcon,
} from "lucide-react";
import { useAuth } from "@/auth/AuthProvider";
import { Sidebar, SidebarHeader, SidebarContent, SidebarMenu } from "@/components/ui/sidebar";
import { Logo } from "@/components/branding/Logo";
import { NavItem } from "./NavItem";

interface RouteDef {
  path: string;
  label: string;
  icon: LucideIcon;
  adminOnly: boolean;
}

// Same paths and adminOnly flags as the nav bar this replaces
// (previously Layout.tsx's ROUTES array) -- a rendering change, not a
// routing/permissions change.
const ROUTES: RouteDef[] = [
  { path: "/dashboard", label: "Dashboard", icon: LayoutDashboard, adminOnly: false },
  { path: "/categories", label: "Categories", icon: Tags, adminOnly: true },
  { path: "/products", label: "Products", icon: Package, adminOnly: false },
  { path: "/customers", label: "Customers", icon: Users, adminOnly: false },
  { path: "/pos", label: "POS", icon: ShoppingCart, adminOnly: false },
  { path: "/invoices", label: "Invoices", icon: Receipt, adminOnly: false },
  { path: "/quotations", label: "Quotations", icon: FileSpreadsheet, adminOnly: false },
  { path: "/suppliers", label: "Suppliers", icon: Truck, adminOnly: true },
  { path: "/purchases", label: "Purchases", icon: PackagePlus, adminOnly: true },
  { path: "/reports", label: "Reports", icon: BarChart3, adminOnly: true },
  { path: "/settings", label: "Settings", icon: Settings, adminOnly: true },
];

export function AppSidebar() {
  const { isAdmin } = useAuth();
  const visibleRoutes = ROUTES.filter((route) => !route.adminOnly || isAdmin);

  return (
    <Sidebar>
      <SidebarHeader>
        <Logo />
      </SidebarHeader>
      <SidebarContent>
        <SidebarMenu>
          {visibleRoutes.map((route) => (
            <NavItem key={route.path} path={route.path} label={route.label} icon={route.icon} />
          ))}
        </SidebarMenu>
      </SidebarContent>
    </Sidebar>
  );
}
