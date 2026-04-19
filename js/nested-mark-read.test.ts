// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import { createReporter, sendSeen, type SeenResult } from "./nested-mark-read";

const setup = (answers: SeenResult[]) => {
  const sent: string[][] = [];
  const done: string[] = [];
  const timers: (() => void)[] = [];
  const delays: number[] = [];
  const reporter = createReporter(
    async (ids) => {
      sent.push(ids);
      return answers.shift() ?? "ok";
    },
    (id) => done.push(id),
    (fn, ms) => {
      timers.push(fn);
      delays.push(ms);
    },
  );
  return { reporter, sent, done, timers, delays };
};

describe("createReporter", () => {
  it("sends what was seen together, once", async () => {
    const { reporter, sent, done, timers } = setup(["ok"]);
    reporter.seen("1");
    reporter.seen("2");
    reporter.seen("1");
    expect(timers.length).toBe(1);
    await reporter.flush();
    expect(sent).toEqual([["1", "2"]]);
    expect(done).toEqual(["1", "2"]);
  });

  it("retries transient failures with growing delays", async () => {
    const { reporter, sent, done, delays } = setup(["retry", "retry", "ok"]);
    reporter.seen("1");
    await reporter.flush();
    expect(done).toEqual([]);
    expect(delays).toEqual([500, 1000]);

    reporter.seen("2");
    expect(delays).toEqual([500, 1000]);

    await reporter.flush();
    expect(delays).toEqual([500, 1000, 2000]);

    await reporter.flush();
    expect(sent).toEqual([["1"], ["1", "2"], ["1", "2"]]);
    expect(done).toEqual(["1", "2"]);
  });

  it("drops what will not succeed when repeated", async () => {
    const { reporter, sent, done, delays } = setup(["drop"]);
    reporter.seen("1");
    await reporter.flush();
    await reporter.flush();
    expect(sent).toEqual([["1"]]);
    expect(done).toEqual([]);
    expect(delays).toEqual([500]);
  });

  it("does not send in parallel while a request is in flight", async () => {
    const sent: string[][] = [];
    const timers: (() => void)[] = [];
    let answer: ((result: SeenResult) => void) | undefined;
    const reporter = createReporter(
      (ids) => {
        sent.push(ids);
        return new Promise<SeenResult>((resolve) => {
          answer = resolve;
        });
      },
      () => undefined,
      (fn) => {
        timers.push(fn);
      },
    );

    reporter.seen("1");
    const first = reporter.flush();
    reporter.seen("2");
    timers.at(-1)?.();

    expect(sent).toEqual([["1"]]);

    answer?.("ok");
    await first;
    timers.at(-1)?.();

    expect(sent).toEqual([["1"], ["2"]]);
  });

  it("sends nothing without news", async () => {
    const { reporter, sent } = setup([]);
    await reporter.flush();
    expect(sent).toEqual([]);
  });
});

describe("sendSeen", () => {
  afterEach(() => vi.restoreAllMocks());

  it("posts every id as message_ids", async () => {
    const fetch = vi
      .spyOn(globalThis, "fetch")
      .mockResolvedValue(new Response(null, { status: 204 }));

    expect(await sendSeen("/forum/2025/nov/25/thema/mark-read", ["1", "2"])).toBe("ok");

    const [url, init] = fetch.mock.calls[0]!;
    expect(url).toBe("/forum/2025/nov/25/thema/mark-read");
    expect(init?.method).toBe("POST");
    expect(String(init?.body)).toBe("message_ids=1&message_ids=2");
  });

  it("asks for a retry on transient failures", async () => {
    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response(null, { status: 503 }));
    expect(await sendSeen("/x/mark-read", ["1"])).toBe("retry");

    vi.spyOn(globalThis, "fetch").mockRejectedValue(new TypeError("offline"));
    expect(await sendSeen("/x/mark-read", ["1"])).toBe("retry");
  });

  it("drops requests the server rejects", async () => {
    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response(null, { status: 403 }));
    expect(await sendSeen("/x/mark-read", ["1"])).toBe("drop");
  });
});
