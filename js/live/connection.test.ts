// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import { onStatus, subscribe, type LiveFrame } from "./connection";
import { FakeSocket } from "./test-socket";

vi.stubGlobal("WebSocket", FakeSocket);

describe("live connection", () => {
  afterEach(() => vi.useRealTimers());

  it("resubscribes and requests a resync after reconnecting", () => {
    vi.useFakeTimers();
    const frames: LiveFrame[] = [];

    subscribe("forum:1", (frame) => frames.push(frame));
    const first = FakeSocket.latest();
    first.open();

    expect(first.sent).toEqual([{ subscribe: "forum:1" }]);

    first.receive({ type: "message:new", topic: "forum:1", thread_id: 1 });
    first.close();
    vi.advanceTimersByTime(60_000);

    const second = FakeSocket.latest();
    expect(second).not.toBe(first);

    second.open();

    expect(second.sent).toEqual([{ subscribe: "forum:1" }]);
    expect(frames.map((frame) => frame.type)).toEqual(["message:new", "resync"]);
  });

  it("reports the connection status", () => {
    vi.useFakeTimers();
    const states: boolean[] = [];

    onStatus((open) => states.push(open));
    const current = FakeSocket.latest();
    current.close();
    vi.advanceTimersByTime(60_000);
    FakeSocket.latest().open();

    expect(states).toEqual([true, false, true]);
  });
});
