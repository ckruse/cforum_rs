export interface LiveFrame {
  type: string;
  topic?: string;
  [key: string]: unknown;
}

export type LiveHandler = (frame: LiveFrame) => void;
type StatusHandler = (open: boolean) => void;

const MIN_DELAY = 1000;
const MAX_DELAY = 60_000;
const STABLE_AFTER = 30_000;

const handlers = new Map<string, Set<LiveHandler>>();
const statusHandlers = new Set<StatusHandler>();
const pendingResync = new Set<string>();
let socket: WebSocket | undefined;
let attempts = 0;
let connectedBefore = false;
let paused = false;
let timer: ReturnType<typeof setTimeout> | undefined;
let stableTimer: ReturnType<typeof setTimeout> | undefined;

const servedOverHttp = (): boolean =>
  location.protocol === "https:" || location.protocol === "http:";

const socketUrl = (): string => {
  const protocol = location.protocol === "https:" ? "wss:" : "ws:";
  return `${protocol}//${location.host}/ws`;
};

const send = (message: object): void => {
  if (socket?.readyState === WebSocket.OPEN) {
    socket.send(JSON.stringify(message));
  }
};

const notifyStatus = (open: boolean): void => {
  for (const handler of statusHandlers) handler(open);
};

const broadcast = (frame: LiveFrame): void => {
  for (const set of handlers.values()) {
    for (const handler of set) handler(frame);
  }
};

const dispatch = (frame: LiveFrame): void => {
  if (frame.type === "resync" && frame.topic === undefined) {
    broadcast(frame);
    return;
  }

  if (frame.topic === undefined) return;

  const topicHandlers = handlers.get(frame.topic) ?? [];
  for (const handler of topicHandlers) handler(frame);

  const confirmed = frame.type === "subscribed" || frame.type === "error";
  if (!confirmed || !pendingResync.delete(frame.topic) || frame.type !== "subscribed") return;

  for (const handler of topicHandlers) handler({ type: "resync", topic: frame.topic });
};

const scheduleReconnect = (): void => {
  if (paused || handlers.size === 0 || timer !== undefined) return;

  const delay = Math.min(MAX_DELAY, MIN_DELAY * 2 ** attempts);
  attempts += 1;

  timer = setTimeout(
    () => {
      timer = undefined;
      connect();
    },
    delay / 2 + (Math.random() * delay) / 2,
  );
};

const connect = (): void => {
  if (socket || paused || handlers.size === 0 || !servedOverHttp()) return;

  const current = new WebSocket(socketUrl());
  socket = current;

  current.addEventListener("open", () => {
    for (const topic of handlers.keys()) {
      if (connectedBefore) pendingResync.add(topic);
      send({ subscribe: topic });
    }

    connectedBefore = true;
    stableTimer = setTimeout(() => {
      attempts = 0;
    }, STABLE_AFTER);
    notifyStatus(true);
  });

  current.addEventListener("message", (event: MessageEvent<string>) => {
    try {
      dispatch(JSON.parse(event.data) as LiveFrame);
    } catch {
      return;
    }
  });

  current.addEventListener("close", () => {
    if (socket !== current) return;

    clearTimeout(stableTimer);
    pendingResync.clear();
    socket = undefined;
    notifyStatus(false);
    scheduleReconnect();
  });
};

const pause = (): void => {
  paused = true;
  clearTimeout(timer);
  clearTimeout(stableTimer);
  timer = undefined;

  const current = socket;
  socket = undefined;
  current?.close();
};

const resume = (): void => {
  paused = false;
  attempts = 0;
  connect();
};

export const subscribe = (topic: string, handler: LiveHandler): (() => void) => {
  let set = handlers.get(topic);

  if (!set) {
    set = new Set();
    handlers.set(topic, set);
    send({ subscribe: topic });
  }

  set.add(handler);
  connect();

  return () => {
    const current = handlers.get(topic);
    if (!current?.delete(handler) || current.size > 0) return;

    handlers.delete(topic);
    pendingResync.delete(topic);
    send({ unsubscribe: topic });
  };
};

export const onStatus = (handler: StatusHandler): void => {
  statusHandlers.add(handler);
  handler(socket?.readyState === WebSocket.OPEN);
};

export const resyncWhenVisible = (resync: () => void): ((apply: () => void) => void) => {
  let stale = false;

  document.addEventListener("visibilitychange", () => {
    if (!document.hidden && stale) {
      stale = false;
      resync();
    }
  });

  return (apply) => {
    if (document.hidden) {
      stale = true;
    } else {
      apply();
    }
  };
};

window.addEventListener("pagehide", pause);
window.addEventListener("pageshow", (event) => {
  if (event.persisted) resume();
});
