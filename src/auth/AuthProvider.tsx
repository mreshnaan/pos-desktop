import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { onAuthStateChanged, signInWithEmailAndPassword, signOut } from "firebase/auth";
import { auth } from "@/data/firebase";
import { usersRepo } from "@/data/repositories/users";
import { devicesRepo } from "@/data/repositories/devices";
import type { UserDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";

interface AuthCtx {
  user: WithId<UserDoc> | null;
  uid: string | null;
  loading: boolean;
  isAdmin: boolean;
  signIn(email: string, password: string): Promise<void>;
  signOutUser(): Promise<void>;
}

const Ctx = createContext<AuthCtx | null>(null);

export function AuthProvider({ children }: { children: ReactNode }) {
  const [uid, setUid] = useState<string | null>(null);
  const [user, setUser] = useState<WithId<UserDoc> | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(
    () =>
      onAuthStateChanged(auth, (u) => {
        setUid(u?.uid ?? null);
        if (!u) {
          setUser(null);
          setLoading(false);
        }
      }),
    [],
  );

  useEffect(() => {
    if (!uid) return;
    const unsub = usersRepo.watch(uid, (u) => {
      setUser(u && u.active ? u : null);
      setLoading(false);
      if (u?.active) void devicesRepo.getDeviceCode(); // ensure device code exists early
    });
    return unsub;
  }, [uid]);

  const value: AuthCtx = {
    user,
    uid,
    loading,
    isAdmin: user?.role === "admin",
    async signIn(email, password) {
      await signInWithEmailAndPassword(auth, email, password);
    },
    async signOutUser() {
      await signOut(auth);
    },
  };
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useAuth(): AuthCtx {
  const ctx = useContext(Ctx);
  if (!ctx) throw new Error("useAuth outside AuthProvider");
  return ctx;
}
