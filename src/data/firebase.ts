import { initializeApp } from "firebase/app";
import { getAuth, connectAuthEmulator } from "firebase/auth";
import {
  initializeFirestore,
  persistentLocalCache,
  persistentMultipleTabManager,
  connectFirestoreEmulator,
} from "firebase/firestore";

export const app = initializeApp({
  apiKey: import.meta.env.VITE_FB_API_KEY,
  authDomain: import.meta.env.VITE_FB_AUTH_DOMAIN,
  projectId: import.meta.env.VITE_FB_PROJECT_ID,
});

export const auth = getAuth(app);
export const db = initializeFirestore(app, {
  localCache: persistentLocalCache({ tabManager: persistentMultipleTabManager() }),
  // Repository writes build payloads with `?.`/`??`, which leaves explicit
  // `undefined` values on optional fields (Zod's `.optional()` does not strip
  // them). Without this, Firestore throws synchronously in batch.set()/set()
  // for the common case of an optional field being absent (e.g. a walk-in
  // sale with no customer). Required fields can never be `undefined` after a
  // successful schema `.parse()`, so this can't mask a missing required field.
  ignoreUndefinedProperties: true,
});

if (import.meta.env.VITE_USE_EMULATORS === "1") {
  connectAuthEmulator(auth, "http://127.0.0.1:9099", { disableWarnings: true });
  connectFirestoreEmulator(db, "127.0.0.1", 8080);
}
