// @vitest-environment happy-dom
import Appsignal from "@appsignal/javascript";
import { describe, expect, it, vi } from "vitest";

import { report, setupErrorReporting } from "./error-reporting";

vi.mock("@appsignal/javascript", () => ({ default: vi.fn() }));

describe("setupErrorReporting", () => {
  it("does nothing without the meta tag", async () => {
    document.head.innerHTML = "";

    await setupErrorReporting();
    report(new Error("boom"));

    expect(Appsignal).not.toHaveBeenCalled();
  });
});
