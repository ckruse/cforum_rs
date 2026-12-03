import { afterEach, describe, expect, it, vi } from "vitest";

import { OFFLINE_URL, isAssetRequest, offlineAssets, precacheOffline } from "./offline";

describe("precacheOffline", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("keeps the offline page when single assets fail", async () => {
    const html = `<link href="/assets/css/app.css"><img src="/assets/images/logo.svg">`;
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => new Response(html)),
    );

    const put = vi.fn(async () => undefined);
    const add = vi.fn(async (url: string) => {
      if (url.endsWith(".css")) throw new Error("offline");
    });
    const cache = { put, add } as unknown as Cache;

    await expect(precacheOffline(cache, "https://forum.example.org")).resolves.toBeUndefined();

    expect(put).toHaveBeenCalledWith(OFFLINE_URL, expect.any(Response));
    expect(add).toHaveBeenCalledTimes(2);
  });
});

describe("isAssetRequest", () => {
  const origin = "https://forum.example.org";

  it("matches GET requests for own assets only", () => {
    expect(isAssetRequest({ method: "GET", url: `${origin}/assets/css/app.css` }, origin)).toBe(
      true,
    );
    expect(isAssetRequest({ method: "POST", url: `${origin}/assets/css/app.css` }, origin)).toBe(
      false,
    );
    expect(isAssetRequest({ method: "GET", url: `${origin}/notifications` }, origin)).toBe(false);
    expect(
      isAssetRequest({ method: "GET", url: "https://cdn.example.com/assets/x.css" }, origin),
    ).toBe(false);
  });
});

describe("offlineAssets", () => {
  const base = "https://forum.example.org";

  it("ignores foreign origins, non-asset paths and duplicates", () => {
    const html = `
      <link href="https://cdn.example.com/assets/x.css">
      <a href="/">Erneut versuchen</a>
      <img src="/assets/images/logo.png"><img src="/assets/images/logo.png">
    `;

    expect(offlineAssets(html, base)).toEqual(["https://forum.example.org/assets/images/logo.png"]);
  });

  it("collects every candidate of a srcset", () => {
    const html = `
      <source media="(min-width: 35em)" srcset="/assets/images/logo.svg">
      <img srcset="/assets/images/a.png 1x, /assets/images/b.png 2x" src="/assets/images/a.png">
    `;

    expect(offlineAssets(html, base)).toEqual([
      "https://forum.example.org/assets/images/logo.svg",
      "https://forum.example.org/assets/images/a.png",
      "https://forum.example.org/assets/images/b.png",
    ]);
  });
});
