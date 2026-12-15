import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("../api", () => ({
  api: { probeUrl: vi.fn(), addDownload: vi.fn(), pickFolder: vi.fn(), list: vi.fn(), getSettings: vi.fn() },
  errText: (e: unknown) => (e as { message: string }).message,
}));

import { api } from "../api";
import { AddDialog } from "../components/AddDialog";
import { DownloadRow } from "../components/DownloadRow";
import { formatEta, formatSize, formatWhen } from "../format";
import { useDownloads } from "../store";
import type { DownloadView, State } from "../types";

const view = (o: Partial<DownloadView> = {}): DownloadView => ({
  id: "1", url: "http://h/file.zip", fileName: "file.zip", dir: "C:/d", size: 1000, downloaded: 640, speed: 100, etaSecs: 4,
  state: "downloading", error: null, connectionsActive: 8, resumable: true, createdAt: 1, completedAt: null, ...o,
});

vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });
afterEach(cleanup);

describe("format", () => {
  it("sizes, eta, dates", () => {
    expect(formatSize(812)).toBe("812 B");
    expect(formatSize(4.2 * 1024 * 1024)).toBe("4.2 MB");
    expect(formatSize(1.8 * 1024 ** 3)).toBe("1.8 GB");
    expect(formatEta(45)).toBe("45 s");
    expect(formatEta(200)).toBe("3 min 20 s");
    expect(formatEta(3900)).toBe("1 h 5 min");
    expect(formatEta(null)).toBe("—");
    expect(formatWhen(1000, 1120)).toBe("2 min ago");
  });
});

describe("store", () => {
  it("applies events", () => {
    const s = useDownloads.getState();
    act(() => {
      s.onAdded(view({ state: "queued", downloaded: 0 }));
      s.onState({ id: "1", state: "downloading", error: null, fileName: "a.zip", size: 1000 });
      s.onProgress([{ id: "1", downloaded: 500, speed: 50, etaSecs: 10, connectionsActive: 4 }]);
    });
    let it = useDownloads.getState().items["1"];
    expect(it.fileName).toBe("a.zip");
    expect(it.downloaded).toBe(500);
    act(() => useDownloads.getState().onState({ id: "1", state: "completed", error: null, fileName: "a.zip", size: 1000 }));
    it = useDownloads.getState().items["1"];
    expect(it.downloaded).toBe(1000);
    expect(it.speed).toBe(0);
    act(() => useDownloads.getState().onRemoved("1"));
    expect(useDownloads.getState().order).toEqual([]);
  });
});

describe("row", () => {
  const noop = () => {};
  const states: [State, Partial<DownloadView>, string][] = [
    ["queued", { downloaded: 0 }, "Queued"],
    ["probing", {}, "Connecting…"],
    ["downloading", {}, "64%"],
    ["downloading", { size: null }, "640 B"],
    ["paused", {}, "Paused"],
    ["completed", { completedAt: 1 }, "Done"],
    ["failed", { error: { code: "E_HTTP_404", message: "File not found on the server." } }, "Failed"],
  ];
  it.each(states)("renders %s", (state, o, text) => {
    const { container } = render(<DownloadRow item={view({ state, ...o })} selected={false} onSelect={noop} onOpen={noop} onMenu={noop} onRetry={noop} />);
    expect(container.textContent).toContain(text);
    if (state === "failed") expect(container.textContent).toContain("File not found on the server.");
  });
  it("never shows 100% before completion", () => {
    const { container } = render(<DownloadRow item={view({ downloaded: 1000 })} selected={false} onSelect={noop} onOpen={noop} onMenu={noop} onRetry={noop} />);
    expect(container.textContent).toContain("99%");
  });
});

describe("add dialog", () => {
  it("shows probe result and enables download", async () => {
    vi.mocked(api.probeUrl).mockResolvedValue({ finalUrl: "x", size: 5 * 1024 * 1024, ranges: true, suggestedName: "a 1.iso", baseName: "a.iso" });
    useDownloads.setState({ settings: { downloadDir: "C:/d", maxConnections: 8, maxActive: 3, minSegment: 1, userAgent: "", theme: "system", closeToTray: true } });
    render(<AddDialog initialUrl="http://h/a.iso" onClose={() => {}} />);
    await waitFor(() => expect(screen.getByText(/Resumable/)).toBeTruthy());
    expect((screen.getByLabelText("Save as") as HTMLInputElement).value).toBe("a 1.iso");
    expect(screen.getByText(/It will be saved as a 1.iso/)).toBeTruthy();
    expect(screen.getByText("Download")).toBeTruthy();
  });
  it("shows probe failure and offers Try anyway", async () => {
    vi.mocked(api.probeUrl).mockRejectedValue({ code: "E_HTTP_404", message: "File not found on the server." });
    render(<AddDialog initialUrl="http://h/missing" onClose={() => {}} />);
    await waitFor(() => expect(screen.getByText("File not found on the server.")).toBeTruthy());
    expect(screen.getByText("Try anyway")).toBeTruthy();
  });
  it("warns when the server can't resume", async () => {
    vi.mocked(api.probeUrl).mockResolvedValue({ finalUrl: "x", size: 10, ranges: false, suggestedName: "a.bin", baseName: "a.bin" });
    render(<AddDialog initialUrl="http://h/a.bin" onClose={() => {}} />);
    await waitFor(() => expect(screen.getByText(/Not resumable · 1 connection/)).toBeTruthy());
  });
  it("rejects non-links", () => {
    render(<AddDialog initialUrl="hello" onClose={() => {}} />);
    expect(screen.getByText(/starts with http/)).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Link"), { target: { value: "http://ok/x" } });
  });
});
