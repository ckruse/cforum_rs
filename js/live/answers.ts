import { showNotice } from "../alerts";
import { subscribe, type LiveFrame } from "./connection";
import { markFavicon } from "./favicon";

const subjectOf = (header: Element): string | undefined => {
  let current: Element | null | undefined = header;

  while (current) {
    const subject = current.querySelector(".subject")?.textContent?.trim();
    if (subject) return subject;

    current = current
      .closest("li")
      ?.parentElement?.closest("li, article")
      ?.querySelector(":scope > .cf-message-header");
  }

  return undefined;
};

interface Answer {
  href: string;
  text: string;
}

const fetchAnswer = async (entryUrl: string, messageId: string): Promise<Answer | undefined> => {
  try {
    const response = await fetch(entryUrl, { credentials: "same-origin" });
    if (response.status !== 200) return undefined;

    const template = document.createElement("template");
    template.innerHTML = await response.text();

    const header = template.content.getElementById(`m${messageId}`);
    const href = header?.querySelector<HTMLAnchorElement>("a.message-link")?.href;
    const author = header?.querySelector(".author")?.textContent?.trim();
    const subject = header ? subjectOf(header) : undefined;
    if (!href || !author || !subject) return undefined;

    return { href, text: `Neue Antwort von ${author}: „${subject}“` };
  } catch {
    return undefined;
  }
};

export const watchAnswers = (form: HTMLElement): (() => void) => {
  const threadId = form.dataset.threadId;
  const entryUrl = form.dataset.liveEntry;
  if (!threadId || !entryUrl || typeof WebSocket === "undefined") return () => {};

  let current: HTMLElement | undefined;

  const showAnswer = async (messageId: string): Promise<void> => {
    const answer = await fetchAnswer(entryUrl, messageId);
    if (!answer) return;

    current?.remove();
    current = showNotice(answer.text, answer.href);
  };

  return subscribe(`thread:${threadId}`, (frame: LiveFrame) => {
    if (frame.type !== "message:new" || !form.isConnected) return;

    markFavicon();
    void showAnswer(String(frame.message_id));
  });
};
