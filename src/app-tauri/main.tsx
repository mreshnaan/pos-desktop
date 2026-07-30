import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { TauriApp } from "./TauriApp";
import "@/index.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <TauriApp />
  </StrictMode>,
);
