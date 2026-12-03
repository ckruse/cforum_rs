// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import { pageUrl } from "./utils";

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
