import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import type { IApiClient } from "@/data/local/IApiClient";

interface SessionUser {
  id: string;
  name: string;
  role: "admin" | "cashier";
  active: boolean;
}

interface AuthCtx {
  user: SessionUser | null;
  uid: string | null;
  loading: boolean;
  isAdmin: boolean;
  signIn(email: string, password: string): Promise<void>;
  signOutUser(): Promise<void>;
}

const AUTH_ME_PATH = "/auth/me";
const AUTH_LOGIN_PATH = "/auth/login";
const AUTH_LOGOUT_PATH = "/auth/logout";

const Ctx = createContext<AuthCtx | null>(null);

export function AuthProvider({ children, api }: { children: ReactNode; api: IApiClient }) {
  const [user, setUser] = useState<SessionUser | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    let cancelled = false;

    async function refreshMe() {
      try {
        const res = await api.request<{ user: SessionUser }>("GET", AUTH_ME_PATH);
        if (!cancelled) setUser(res.user);
      } catch {
        if (!cancelled) setUser(null);
      } finally {
        if (!cancelled) setLoading(false);
      }
    }

    void refreshMe();
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [api]);

  const value: AuthCtx = {
    user,
    uid: user?.id ?? null,
    loading,
    isAdmin: user?.role === "admin",
    async signIn(email, password) {
      const res = await api.request<{ user: SessionUser }>("POST", AUTH_LOGIN_PATH, { email, password });
      setUser(res.user);
    },
    async signOutUser() {
      await api.request("POST", AUTH_LOGOUT_PATH);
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
