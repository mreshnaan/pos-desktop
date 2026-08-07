import { describe, it, expect } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider, QueryClient } from "@tanstack/react-query";
import { ThemeProvider } from "@/theme/ThemeProvider";
import SettingsPage from "./SettingsPage";

function renderSettings() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <ThemeProvider>
      <QueryClientProvider client={qc}>
        <SettingsPage />
      </QueryClientProvider>
    </ThemeProvider>,
  );
}

describe("SettingsPage Appearance tab", () => {
  it("shows a theme selector under the Appearance tab", async () => {
    renderSettings();
    const user = userEvent.setup();

    await user.click(screen.getByRole("tab", { name: "Appearance" }));
    expect(screen.getByRole("combobox")).toBeInTheDocument();
  });
});
