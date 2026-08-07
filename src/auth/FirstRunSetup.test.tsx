import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FirstRunSetup } from "./FirstRunSetup";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));

describe("FirstRunSetup", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("skipping goes straight to the first-admin form, with zero connection attempt", async () => {
    const onComplete = vi.fn();
    const user = userEvent.setup();
    render(<FirstRunSetup onComplete={onComplete} />);

    await user.click(screen.getByRole("button", { name: /skip/i }));

    expect(screen.getByLabelText("Username")).toBeInTheDocument();
    expect(invokeMock).not.toHaveBeenCalledWith("save_remote_database_url", expect.anything());
  });

  it("entering a connection string tests it before proceeding, and surfaces a failure inline", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "save_remote_database_url") return Promise.reject(new Error("could not connect: timed out"));
      return Promise.resolve(undefined);
    });
    const user = userEvent.setup();
    render(<FirstRunSetup onComplete={vi.fn()} />);

    await user.type(screen.getByLabelText(/connection string/i), "postgres://bad");
    await user.click(screen.getByRole("button", { name: /connect/i }));

    expect(await screen.findByText(/could not connect/i)).toBeInTheDocument();
    expect(screen.queryByLabelText("Username")).not.toBeInTheDocument();
  });

  it("a successful connection completes setup directly, without creating a new admin", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "save_remote_database_url") return Promise.resolve(undefined);
      return Promise.resolve(undefined);
    });
    const onComplete = vi.fn();
    const user = userEvent.setup();
    render(<FirstRunSetup onComplete={onComplete} />);

    await user.type(screen.getByLabelText(/connection string/i), "postgres://good");
    await user.click(screen.getByRole("button", { name: /connect/i }));

    await waitFor(() => expect(onComplete).toHaveBeenCalled());
    expect(screen.queryByLabelText("Username")).not.toBeInTheDocument();
    expect(invokeMock).not.toHaveBeenCalledWith("create_user", expect.anything());
  });

  it("creating the first admin calls create_user and then onComplete", async () => {
    invokeMock.mockImplementation((cmd: string) => Promise.resolve(cmd === "create_user" ? { id: "1", name: "Admin", role: "admin", active: true } : undefined));
    const onComplete = vi.fn();
    const user = userEvent.setup();
    render(<FirstRunSetup onComplete={onComplete} />);

    await user.click(screen.getByRole("button", { name: /skip/i }));
    await user.type(screen.getByLabelText("Name"), "Store Admin");
    await user.type(screen.getByLabelText("Username"), "admin");
    // PinInput's exact interaction pattern -- check src/components/ui/pin-input.tsx
    // or an existing test that fills it (e.g. UserFormDialog's own test file,
    // if one exists) for the correct userEvent sequence rather than guessing.
    await user.type(screen.getByLabelText("PIN"), "1234");
    await user.click(screen.getByRole("button", { name: /create/i }));

    await waitFor(() => expect(onComplete).toHaveBeenCalled());
    expect(invokeMock).toHaveBeenCalledWith("create_user", expect.objectContaining({ username: "admin", pin: "1234", name: "Store Admin" }));
  });
});
