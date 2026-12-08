import { describe, expect, it } from "vitest";

import { clickTarget, parsePayload } from "./push";

const origin = "https://forum.example.org";

const targetOf = (target: unknown) => parsePayload({ url: "/mails/1", target }, origin)?.target;

describe("parsePayload", () => {
  it("fills in defaults", () => {
    expect(parsePayload({ url: "/mails/1" }, origin)).toEqual({
      title: "SELFHTML Forum",
      body: "",
      url: "/mails/1",
      tag: "/mails/1",
      renotify: false,
      target: null,
      badge: 0,
    });
  });

  it("accepts only well-formed targets", () => {
    expect(targetOf({ priv_message: 7 })).toEqual({ priv_message: 7 });
    expect(targetOf({ notification: 7, priv_message: 8 })).toBeNull();
    expect(targetOf({ thread: 7 })).toBeNull();
    expect(targetOf({ notification: "7" })).toBeNull();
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
