import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { devicesRepo } from "@/data/repositories-tauri/devices";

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
  signIn(email: string, password: string): Promise<void>;
  signOutUser(): Promise<void>;
}

const Ctx = createContext<AuthCtx | null>(null);

export function AuthProvider({ children }: { children: ReactNode }) {
  const [user, setUser] = useState<CurrentUser | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    let cancelled = false;
    async function restoreSession() {
      const rememberedId = await invoke<string | null>("get_remembered_user");
      if (!cancelled) {
        // Phase 1 scope: a remembered id restores nothing more than "was
        // logged in before" -- resolving it to full user details requires
        // a lookup command not yet built. Treat as signed-out until signIn.
        void rememberedId;
        setLoading(false);
      }
    }
    restoreSession().catch((error: unknown) => {
      console.error("AuthProvider: get_remembered_user failed", error);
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
    async signIn(email, password) {
      const loggedIn = await invoke<CurrentUser>("login", { email, password });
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
