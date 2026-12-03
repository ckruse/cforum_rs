// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import { setupGuest } from "./index";

describe("setupGuest", () => {
  afterEach(() => vi.restoreAllMocks());

  it("does nothing without local storage", () => {
    document.body.innerHTML = `<ul id="main-nav-more" data-view-options="/v" data-watched="/w"></ul>`;
    vi.spyOn(window, "localStorage", "get").mockImplementation(() => {
      throw new Error("denied");
    });

    setupGuest();

    expect(document.querySelector("[data-dropdown-label]")).toBeNull();
  });
});
