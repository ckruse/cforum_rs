// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import { setupShare } from "./share";

const container = (): HTMLElement => document.querySelector("[data-web-share]") as HTMLElement;

describe("setupShare", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("shows the system share button only with navigator.share", () => {
    document.body.innerHTML =
      '<p data-web-share data-title="T" data-url="https://example.org/" hidden><button type="button">Weitere Apps…</button></p>';
    setupShare();
    expect(container().hidden).toBe(true);

    vi.stubGlobal("navigator", { ...navigator, share: () => Promise.resolve() });
    setupShare();
    expect(container().hidden).toBe(false);
  });
});
