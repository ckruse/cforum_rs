// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import { createReporter, sendSeen } from "./nested-mark-read";

const setup = (answers: boolean[]) => {
  const sent: string[][] = [];
  const done: string[] = [];
  const timers: (() => void)[] = [];
  const reporter = createReporter(
    async (ids) => {
      sent.push(ids);
      return answers.shift() ?? true;
    },
    (id) => done.push(id),
    (fn) => timers.push(fn),
  );
  return { reporter, sent, done, timers };
};

describe("createReporter", () => {
  it("sends what was seen together, once", async () => {
    const { reporter, sent, done, timers } = setup([true]);
    reporter.seen("1");
    reporter.seen("2");
    reporter.seen("1");
    expect(timers.length).toBe(1);
    await reporter.flush();
    expect(sent).toEqual([["1", "2"]]);
    expect(done).toEqual(["1", "2"]);
  });

  it("keeps what failed for the next time", async () => {
    const { reporter, sent, done } = setup([false, true]);
    reporter.seen("1");
    await reporter.flush();
    expect(done).toEqual([]);
    reporter.seen("2");
    await reporter.flush();
    expect(sent).toEqual([["1"], ["1", "2"]]);
    expect(done).toEqual(["1", "2"]);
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

    expect(await sendSeen("/forum/2025/nov/25/thema/mark-read", ["1", "2"])).toBe(true);

    const [url, init] = fetch.mock.calls[0]!;
    expect(url).toBe("/forum/2025/nov/25/thema/mark-read");
    expect(init?.method).toBe("POST");
    expect(String(init?.body)).toBe("message_ids=1&message_ids=2");
  });

  it("reports failures", async () => {
    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response(null, { status: 500 }));
    expect(await sendSeen("/x/mark-read", ["1"])).toBe(false);

    vi.spyOn(globalThis, "fetch").mockRejectedValue(new TypeError("offline"));
    expect(await sendSeen("/x/mark-read", ["1"])).toBe(false);
  });
});
