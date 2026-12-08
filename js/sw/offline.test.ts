import { describe, expect, it } from "vitest";

import { OFFLINE_URL, offlineConfig } from "./offline";

describe("offlineConfig", () => {
  it("precaches the offline page and the stylesheet from the script URL", () => {
    const css = "http://localhost/assets/css/style-abc.css";
    const config = offlineConfig(`http://localhost/sw.js?css=${encodeURIComponent(css)}&v=1`);

    expect(config.urls).toEqual([OFFLINE_URL, css]);
  });
});
