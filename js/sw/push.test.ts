import { describe, expect, it } from "vitest";

import { clickTarget, parsePayload } from "./push";

const origin = "https://forum.example.org";

describe("parsePayload", () => {
  it("fills in defaults", () => {
    expect(parsePayload({ url: "/mails/1" }, origin)).toEqual({
      title: "SELFHTML Forum",
      body: "",
      url: "/mails/1",
      tag: "/mails/1",
      badge: 0,
    });
  });

  it("rejects foreign or missing urls", () => {
    expect(parsePayload({ url: "https://evil.example.com/" }, origin)).toBeNull();
    expect(parsePayload({ body: "x" }, origin)).toBeNull();
    expect(parsePayload("x", origin)).toBeNull();
    expect(parsePayload(null, origin)).toBeNull();
  });
});

describe("clickTarget", () => {
  it("falls back to the start page", () => {
    expect(clickTarget({ url: "https://evil.example.com/" }, origin)).toBe(`${origin}/`);
    expect(clickTarget(undefined, origin)).toBe(`${origin}/`);
  });
});
