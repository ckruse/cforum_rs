// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from "vitest";

import { READ_MAX_AGE, readMessages, recordRead, touchVisit, VISIT_GAP } from "./store";

describe("guest store", () => {
  beforeEach(() => localStorage.clear());

  it("starts a new visit only after a pause", () => {
    expect(touchVisit(localStorage, 1000)).toEqual({
      first: 1000,
      start: 1000,
      previous: 1000,
      last: 1000,
    });

    expect(touchVisit(localStorage, 2000).previous).toBe(1000);

    const later = 2000 + VISIT_GAP + 1;
    expect(touchVisit(localStorage, later)).toEqual({
      first: 1000,
      start: later,
      previous: 1000,
      last: later,
    });
  });

  it("forgets read messages that are too old", () => {
    recordRead(localStorage, ["1"], 0);
    recordRead(localStorage, ["2"], READ_MAX_AGE + 1);

    expect([...readMessages(localStorage).keys()]).toEqual(["2"]);
  });
});
