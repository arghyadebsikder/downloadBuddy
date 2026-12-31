import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

let progress: (e: { done: number; total: number | null }) => void = () => {};
vi.mock("../api", () => ({
  api: { checkUpdate: vi.fn(), installUpdate: vi.fn() },
  errText: (e: unknown) => (e as { message: string }).message,
  onUpdateProgress: vi.fn(async (f: typeof progress) => { progress = f; return () => {}; }),
}));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: vi.fn().mockResolvedValue("1.0.0") }));

import { api } from "../api";
import { UpdateBar, UpdateSettings, useUpdateCheck } from "../components/UpdateBar";
import { useUpdate } from "../update";

const NEW = { version: "1.0.1", current: "1.0.0" };

beforeEach(() => { vi.clearAllMocks(); useUpdate.setState({ info: null, later: null, installing: false, percent: null, error: "" }); });
afterEach(() => { cleanup(); vi.useRealTimers(); });

describe("the update bar", () => {
  it("stays away until there is a new version, and goes away for that version on Later", async () => {
    vi.mocked(api.checkUpdate).mockResolvedValue(NEW);
    render(<UpdateBar />);
    expect(screen.queryByRole("status")).toBeNull();
    await act(async () => { await useUpdate.getState().check(); });
    expect(screen.getByText(/1\.0\.1 is ready/)).toBeTruthy();
    fireEvent.click(screen.getByText("Later"));
    expect(screen.queryByRole("status")).toBeNull();
    // A newer one is offered again.
    await act(async () => { useUpdate.setState({ info: { ...NEW, version: "1.0.2" } }); });
    expect(screen.getByText(/1\.0\.2 is ready/)).toBeTruthy();
  });

  it("shows the download as it goes, and what went wrong with a way to try again", async () => {
    let fail: (e: unknown) => void = () => {};
    vi.mocked(api.installUpdate).mockImplementation(() => new Promise((_, reject) => { fail = reject; }));
    useUpdate.setState({ info: NEW });
    render(<UpdateBar />);
    fireEvent.click(screen.getByText("Update and restart"));
    await waitFor(() => expect(api.installUpdate).toHaveBeenCalled());
    act(() => progress({ done: 42, total: 100 }));
    expect(screen.getByText("Downloading version 1.0.1… 42%")).toBeTruthy();
    expect(screen.queryByText("Later")).toBeNull();
    await act(async () => fail({ message: "Couldn't update: the signature doesn't match" }));
    expect(screen.getByText("Couldn't update: the signature doesn't match")).toBeTruthy();
    expect(screen.getByText("Try again")).toBeTruthy();
  });
});

describe("Settings", () => {
  it("says so when there is nothing newer, and why it couldn't look", async () => {
    vi.mocked(api.checkUpdate).mockResolvedValueOnce(null).mockRejectedValueOnce({ message: "Couldn't check for updates: offline" });
    render(<UpdateSettings />);
    await waitFor(() => expect(screen.getByText("Version 1.0.0")).toBeTruthy());
    fireEvent.click(screen.getByText("Check now"));
    await waitFor(() => expect(screen.getByText("You have the latest version.")).toBeTruthy());
    fireEvent.click(screen.getByText("Check now"));
    await waitFor(() => expect(screen.getByText("Couldn't check for updates: offline")).toBeTruthy());
  });

  it("offers the version it found", async () => {
    vi.mocked(api.checkUpdate).mockResolvedValue(NEW);
    render(<UpdateSettings />);
    fireEvent.click(screen.getByText("Check now"));
    await waitFor(() => expect(screen.getByText("Version 1.0.1 is available. You have 1.0.0.")).toBeTruthy());
    expect(screen.getByText("Update and restart")).toBeTruthy();
  });
});

function Checker({ on }: { on: boolean }) {
  useUpdateCheck(on);
  return null;
}

describe("looking by itself", () => {
  it("looks after the start and then once a day, and not when switched off", async () => {
    vi.useFakeTimers();
    vi.mocked(api.checkUpdate).mockResolvedValue(null);
    const off = render(<Checker on={false} />);
    await act(() => vi.advanceTimersByTimeAsync(3 * 24 * 3_600_000));
    expect(api.checkUpdate).not.toHaveBeenCalled();
    off.unmount();
    render(<Checker on />);
    await act(() => vi.advanceTimersByTimeAsync(5000));
    expect(api.checkUpdate).toHaveBeenCalledTimes(1);
    await act(() => vi.advanceTimersByTimeAsync(23 * 3_600_000));
    expect(api.checkUpdate).toHaveBeenCalledTimes(1);
    await act(() => vi.advanceTimersByTimeAsync(2 * 3_600_000));
    expect(api.checkUpdate).toHaveBeenCalledTimes(2);
  });

  it("tries again within the hour when it couldn't look", async () => {
    vi.useFakeTimers();
    vi.mocked(api.checkUpdate).mockRejectedValueOnce({ message: "offline" }).mockResolvedValue(null);
    render(<Checker on />);
    await act(() => vi.advanceTimersByTimeAsync(5000));
    await act(() => vi.advanceTimersByTimeAsync(3_600_000));
    expect(api.checkUpdate).toHaveBeenCalledTimes(2);
  });
});
