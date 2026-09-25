import { MemoryRouter, Route } from "@solidjs/router";
import { render } from "@solidjs/testing-library";
import { describe, expect, it } from "vitest";
import { fakeTracks } from "../views/DevList";
import TrackList from "./TrackList";

describe("TrackList", () => {
  it("keeps the DOM small with 10 000 tracks (virtualized)", () => {
    const tracks = fakeTracks(10_000);
    const { container } = render(() => (
      <MemoryRouter>
        <Route
          path="/"
          component={() => (
            <main data-scroll style={{ height: "600px", overflow: "auto" }}>
              <TrackList tracks={tracks} context={{ kind: "tracks" }} label="t" />
            </main>
          )}
        />
      </MemoryRouter>
    ));
    const list = container.querySelector('[data-ui="track-list"]');
    expect(list?.getAttribute("role")).toBe("listbox");
    const rows = container.querySelectorAll('[role="option"]');
    expect(rows.length).toBeLessThan(100);
    // The spacer reserves the full height so the scrollbar is right.
    const spacer = list?.querySelector<HTMLElement>("div[style*='height']");
    expect(spacer?.style.height).toBe(`${10_000 * 56}px`);
  });
});
