import { useEffect, useState } from "react";

export function OnlineIndicator() {
  const [online, setOnline] = useState(navigator.onLine);
  useEffect(() => {
    const up = () => setOnline(true);
    const down = () => setOnline(false);
    window.addEventListener("online", up);
    window.addEventListener("offline", down);
    return () => {
      window.removeEventListener("online", up);
      window.removeEventListener("offline", down);
    };
  }, []);
  return (
    <span
      data-testid="online-indicator"
      className={`rounded-full px-2 py-0.5 text-xs font-medium ${online ? "bg-green-100 text-green-700" : "bg-amber-100 text-amber-700"}`}
    >
      {online ? "Online" : "Offline — sales are saved locally"}
    </span>
  );
}
