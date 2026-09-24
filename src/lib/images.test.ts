import { describe, expect, it } from "vitest";
import { encodeUrl, imgUrl, normalizedSize } from "./images";

describe("image urls", () => {
  it("encodes as base64url without padding (matches Rust URL_SAFE_NO_PAD)", () => {
    // "https://a/?b=c~" → base64 "aHR0cHM6Ly9hLz9iPWN+" → url-safe, no padding.
    expect(encodeUrl("https://a/?b=c~")).toBe("aHR0cHM6Ly9hLz9iPWN-");
    expect(encodeUrl("https://x/ñ")).not.toMatch(/[+/=]/);
  });

  it("rounds sizes up, including device pixel ratio", () => {
    expect(normalizedSize(48, 1)).toBe(64);
    expect(normalizedSize(48, 2)).toBe(128);
    expect(normalizedSize(232, 2)).toBe(512);
    expect(normalizedSize(2000, 1)).toBe(1024);
  });

  it("builds protocol urls", () => {
    expect(imgUrl(null, 64)).toBeUndefined();
    expect(imgUrl("https://lh3.googleusercontent.com/x", 60)).toMatch(/img\/[\w-]+\?s=\d+$/);
  });
});
