import { describe, expect, it } from "vitest";
import { handle, pickFormat } from "./handler";

describe("pickFormat", () => {
  it("prefers AAC 128k and skips DRC copies", () => {
    const f = pickFormat([
      { itag: 251, url: "https://x/opus" },
      { itag: 140, url: "https://x/aac?drc=1", isDrc: true },
      { itag: 140, url: "https://x/aac" },
    ]);
    expect(f?.url).toBe("https://x/aac");
  });

  it("falls back to Opus and ignores formats without a direct URL", () => {
    expect(pickFormat([{ itag: 140 }, { itag: 251, url: "https://x/opus" }])?.itag).toBe(251);
    expect(pickFormat([{ itag: 18, url: "https://x/video" }])).toBeNull();
  });
});

describe("handle", () => {
  it("leaves non-API paths to the static site", async () => {
    expect(await handle(new Request("http://s/search?q=x"))).toBeNull();
  });

  it("refuses endpoints other than catalog reads, before any network call", async () => {
    const res = await handle(
      new Request("http://s/api/yt/like/like", { method: "POST", body: "{}" }),
    );
    expect(res?.status).toBe(403);
    const get = await handle(new Request("http://s/api/yt/search"));
    expect(get?.status).toBe(405);
  });

  it("validates the video id", async () => {
    const res = await handle(new Request("http://s/api/stream/not-an-id!"));
    expect(res?.status).toBe(400);
  });
});
