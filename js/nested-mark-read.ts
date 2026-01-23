import { nestedMarkReadSelector } from "./selectors";

const DELAY = 500;
const POSTING = "article.cf-thread-message";

export const createReporter = (
  send: (ids: string[]) => Promise<boolean>,
  done: (id: string) => void,
  schedule: (fn: () => void, ms: number) => unknown = setTimeout,
) => {
  const waiting = new Set<string>();
  let scheduled = false;

  const flush = async (): Promise<void> => {
    scheduled = false;
    const ids = [...waiting];
    if (ids.length === 0) return;

    waiting.clear();

    if (await send(ids)) {
      ids.forEach(done);
    } else {
      for (const id of ids) waiting.add(id);
    }
  };

  return {
    flush,
    seen(id: string): void {
      waiting.add(id);
      if (scheduled) return;

      scheduled = true;
      schedule(() => void flush(), DELAY);
    },
  };
};

export const sendSeen = async (url: string, ids: string[]): Promise<boolean> => {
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

    return response.ok;
  } catch {
    return false;
  }
};

const messageId = (element: Element): string | undefined =>
  element.closest(POSTING)?.id.replace(/^m/, "");

export const setupNestedMarkRead = (): void => {
  const nested = document.querySelector<HTMLElement>(nestedMarkReadSelector);
  const url = nested?.dataset.markRead;
  if (!nested || !url || !("IntersectionObserver" in window)) return;

  const contents = new Map<string, Element>();

  const reporter = createReporter(
    (ids) => sendSeen(url, ids),
    (id) => {
      document.getElementById(`m${id}`)?.classList.add("visited");
      document.getElementById(`tree-m${id}`)?.classList.add("visited");

      const content = contents.get(id);
      if (content) observer.unobserve(content);
      contents.delete(id);
    },
  );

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

  window.addEventListener("pagehide", () => void reporter.flush());
};
