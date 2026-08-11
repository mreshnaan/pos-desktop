import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { devicesRepo } from "@/data/repositories/devices";

interface CurrentUser {
  id: string;
  name: string;
  role: "admin" | "cashier";
  active: boolean;
}

interface AuthCtx {
  user: CurrentUser | null;
  uid: string | null;
  loading: boolean;
  isAdmin: boolean;
  signIn(username: string, pin: string): Promise<void>;
  signOutUser(): Promise<void>;
}

const Ctx = createContext<AuthCtx | null>(null);

export function AuthProvider({ children }: { children: ReactNode }) {
  const [user, setUser] = useState<CurrentUser | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    let cancelled = false;
    async function restoreSession() {
      // The backend process keeps the session alive across a webview reload
      // (F5, right-click Reload) -- only a full app restart loses it, at
      // which point this correctly falls through to the login screen.
      const current = await invoke<CurrentUser | null>("get_current_session");
      if (!cancelled) {
        if (current) setUser(current);
        setLoading(false);
      }
    }
    restoreSession().catch((error: unknown) => {
      console.error("AuthProvider: get_current_session failed", error);
      if (!cancelled) setLoading(false);
    });
    return () => {
      cancelled = true;
    };
  }, []);

  const value: AuthCtx = {
    user,
    uid: user?.id ?? null,
    loading,
    isAdmin: user?.role === "admin",
    async signIn(username, pin) {
      const loggedIn = await invoke<CurrentUser>("login", { username, pin });
      await invoke("remember_user", { userId: loggedIn.id });
      setUser(loggedIn);
      if (loggedIn.active) void devicesRepo.getDeviceCode(); // ensure device code exists early
    },
    async signOutUser() {
      await invoke("forget_user");
      setUser(null);
    },
  };

  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useAuth(): AuthCtx {
  const ctx = useContext(Ctx);
  if (!ctx) throw new Error("useAuth outside AuthProvider");
  return ctx;
}
