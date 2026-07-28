import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { TauriApp } from "./TauriApp";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <TauriApp />
  </StrictMode>,
);
