import { useEffect } from "react";
import { AuthProvider, useAuth } from "@/auth-tauri/AuthProvider";
import { createSyncOrchestrator } from "@/data/repositories-tauri/syncOrchestrator";
import CategoriesPage from "@/features/categories/CategoriesPage";

function LoginGate() {
  const { user, loading, signIn } = useAuth();

  useEffect(() => {
    const orchestrator = createSyncOrchestrator();
    orchestrator.start();
    return () => orchestrator.stop();
  }, []);

  if (loading) return <div>Loading...</div>;
  if (!user) {
    // Dev-only convenience: nothing must ship a hardcoded credential into a
    // `desktop:build` release. `import.meta.env.DEV` is Vite's own build-mode
    // flag, false in a production build, so this button doesn't even render
    // there (a real login form is planned for a later phase).
    if (import.meta.env.DEV) {
      return (
        <button
          onClick={() => {
            void signIn("admin@novapos.test", "admin123");
          }}
        >
          Sign in as seeded admin (dev proof only)
        </button>
      );
    }
    return <div>Sign-in required. (A real login form is planned for a later phase.)</div>;
  }
  return <CategoriesPage />;
}

export function TauriApp() {
  return (
    <AuthProvider>
      <LoginGate />
    </AuthProvider>
  );
}
