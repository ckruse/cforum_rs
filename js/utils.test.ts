// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import { pageUrl, sorted } from "./utils";

describe("pageUrl", () => {
  it("returns the thread page while an inline form url is shown", () => {
    const page = location.href;
    history.pushState(
      { inlineForm: "/self/2026/dec/1/thema/2/new", page },
      "",
      "/self/2026/dec/1/thema/2/new",
    );

    expect(pageUrl()).toBe(page);
    expect(location.pathname).toBe("/self/2026/dec/1/thema/2/new");
  });
});

describe("sorted", () => {
  it("returns a sorted copy without touching the original", () => {
    const list = [3, 1, 2];

    expect(sorted(list, (a, b) => a - b)).toEqual([1, 2, 3]);
    expect(list).toEqual([3, 1, 2]);
  });
});
