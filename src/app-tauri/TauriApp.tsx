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
  return <CategoriesPage />;
}

export function TauriApp() {
  return (
    <AuthProvider>
      <LoginGate />
    </AuthProvider>
  );
}
