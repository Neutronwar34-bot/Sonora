import { render } from "@solidjs/testing-library";
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("../ipc", () => ({
  ipc: {
    libTracksCount: vi.fn(async () => 1204),
    toolsStatus: vi.fn(async () => ({
      yt_dlp: { installed: true, version: "2026.09.01", checked_at: null },
    })),
    audioOutputDevices: vi.fn(async () => [
      { id: "a", name: "Altavoces", is_default: true },
    ]),
    cacheUsage: vi.fn(async () => ({
      audio_bytes: 300 * 1024 * 1024,
      image_bytes: 0,
      download_bytes: 0,
      download_files: 0,
      database_bytes: 0,
      log_bytes: 0,
      other_bytes: 0,
    })),
  },
}));

afterEach(() => {
  vi.useRealTimers();
  vi.resetModules();
  vi.unstubAllGlobals();
});

async function mount() {
  const { default: BootSequence } = await import("./BootSequence");
  return render(() => <BootSequence />);
}

describe("BootSequence", () => {
  it("prints real data line by line, then goes away", async () => {
    vi.useFakeTimers();
    const { container } = await mount();
    await vi.advanceTimersByTimeAsync(1);
    await vi.advanceTimersByTimeAsync(400);
    const text = container.textContent ?? "";
    expect(text).toMatch(/1204/);
    expect(text).toMatch(/2026\.09\.01/);
    expect(text).toMatch(/Altavoces/);
    expect(text).toMatch(/300 MB/);
    await vi.advanceTimersByTimeAsync(2000);
    expect(container.querySelector('[data-ui="boot"]')).toBeNull();
  });

  it("is skipped by a key", async () => {
    vi.useFakeTimers();
    const { container } = await mount();
    await vi.advanceTimersByTimeAsync(100);
    expect(container.querySelector('[data-ui="boot"]')).not.toBeNull();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "x" }));
    await vi.advanceTimersByTimeAsync(0);
    expect(container.querySelector('[data-ui="boot"]')).toBeNull();
  });

  it("never shows with reduced motion", async () => {
    vi.stubGlobal("matchMedia", (q: string) => ({ matches: q.includes("reduce") }));
    const { container } = await mount();
    expect(container.querySelector('[data-ui="boot"]')).toBeNull();
  });
});
