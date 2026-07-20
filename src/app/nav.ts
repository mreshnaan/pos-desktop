export interface NavItem {
  to: string;
  label: string;
  adminOnly: boolean;
}
export const NAV_ITEMS: NavItem[] = [
  { to: "/", label: "Dashboard", adminOnly: false },
  { to: "/pos", label: "POS", adminOnly: false },
  { to: "/invoices", label: "Invoices", adminOnly: false },
  { to: "/products", label: "Products", adminOnly: false },
  { to: "/categories", label: "Categories", adminOnly: true },
  { to: "/customers", label: "Customers", adminOnly: false },
  { to: "/suppliers", label: "Suppliers", adminOnly: true },
  { to: "/purchases", label: "Purchases", adminOnly: true },
  { to: "/reports", label: "Reports", adminOnly: true },
  { to: "/settings", label: "Settings", adminOnly: true },
];
