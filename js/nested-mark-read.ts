import { nestedMarkReadSelector } from "./selectors";

const DELAY = 500;
const RETRY_DELAY = 1000;
const MAX_RETRY_DELAY = 30_000;
const POSTING = "article.cf-thread-message";

export type SeenResult = "ok" | "retry" | "drop";

export const createReporter = (
  send: (ids: string[]) => Promise<SeenResult>,
  done: (id: string) => void,
  schedule: (fn: () => void, ms: number) => unknown = setTimeout,
) => {
  const waiting = new Set<string>();
  let scheduled = false;
  let inFlight = false;
  let failures = 0;

  const plan = (ms: number): void => {
    if (scheduled) return;

    scheduled = true;
    schedule(() => void flush(), ms);
  };

  const flush = async (force = false): Promise<void> => {
    scheduled = false;
    if (inFlight && !force) return;

    const ids = [...waiting];
    if (ids.length === 0) return;

    waiting.clear();
    inFlight = true;

    const result = await send(ids);
    inFlight = false;

    if (result === "retry") {
      for (const id of ids) waiting.add(id);
      plan(Math.min(MAX_RETRY_DELAY, RETRY_DELAY * 2 ** failures));
      failures += 1;
      return;
    }

    failures = 0;
    if (result === "ok") ids.forEach(done);
    if (waiting.size > 0) plan(DELAY);
  };

  return {
    flush,
    seen(id: string): void {
      waiting.add(id);
      plan(DELAY);
    },
  };
};

export const sendSeen = async (url: string, ids: string[]): Promise<SeenResult> => {
  const body = new URLSearchParams();
  for (const id of ids) body.append("message_ids", id);

  try {
    const response = await fetch(url, {
      method: "POST",
      credentials: "same-origin",
      keepalive: true,
      headers: { accept: "application/json" },
      body,
    });

    if (response.ok) return "ok";
    return response.status >= 500 ? "retry" : "drop";
  } catch {
    return "retry";
  }
};

const messageId = (element: Element): string | undefined =>
  element.closest(POSTING)?.id.replace(/^m/, "");

export const observePostings = (
  nested: HTMLElement,
  send: (ids: string[]) => Promise<SeenResult>,
): ((force?: boolean) => Promise<void>) => {
  const contents = new Map<string, Element>();

  const reporter = createReporter(send, (id) => {
    document.getElementById(`m${id}`)?.classList.add("visited");
    document.getElementById(`tree-m${id}`)?.classList.add("visited");

    const content = contents.get(id);
    if (content) observer.unobserve(content);
    contents.delete(id);
  });

  const observer = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        const id = messageId(entry.target);
        if (entry.isIntersecting && id) reporter.seen(id);
      }
    },
    { threshold: 0.2 },
  );

  const watch = (content: Element): void => {
    const posting = content.closest(POSTING);
    if (!posting || posting.classList.contains("visited")) return;

    contents.set(posting.id.replace(/^m/, ""), content);
    observer.observe(content);
  };

  for (const content of nested.querySelectorAll(".cf-posting-content")) watch(content);

  new MutationObserver((records) => {
    for (const { addedNodes } of records) {
      for (const node of addedNodes) {
        if (!(node instanceof Element)) continue;

        if (node.matches(".cf-posting-content")) {
          watch(node);
        }

        for (const content of node.querySelectorAll(".cf-posting-content")) {
          watch(content);
        }
      }
    }
  }).observe(nested, { childList: true, subtree: true });

  return reporter.flush;
};

export const setupNestedMarkRead = (): void => {
  const nested = document.querySelector<HTMLElement>(nestedMarkReadSelector);
  const url = nested?.dataset.markRead;
  if (!nested || !url || !("IntersectionObserver" in window)) return;

  const flush = observePostings(nested, (ids) => sendSeen(url, ids));
  window.addEventListener("pagehide", () => void flush(true));
};
