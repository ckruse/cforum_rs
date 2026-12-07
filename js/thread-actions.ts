import { applyThreadDocument, entryUrlOf, headerIndex, replaceThread } from "./action-refresh";
import { announce } from "./announce";
import { threadActionsSelector } from "./selectors";
import { fetchThreadEntry } from "./thread-entry";
import { postForm, postFormForDocument } from "./utils";

const ACTIONS = [
  "open",
  "close",
  "hide",
  "unhide",
  "mark-read",
  "interesting",
  "boring",
  "subscribe",
  "unsubscribe",
  "sticky",
  "unsticky",
  "no-archive",
  "do-archive",
  "restore",
  "answer",
];

const isThreadAction = (form: HTMLFormElement): boolean =>
  ACTIONS.includes(new URL(form.action).pathname.split("/").at(-1) ?? "");

const submitForEntry = async (
  thread: HTMLElement,
  header: HTMLElement,
  form: HTMLFormElement,
  button: HTMLButtonElement,
  entryUrl: string,
): Promise<void> => {
  button.setAttribute("aria-disabled", "true");
  const result = await postForm<{ message: string }>(form);
  const entry = result.ok ? await fetchThreadEntry(entryUrl, thread.id.slice(1)) : undefined;
  button.removeAttribute("aria-disabled");

  if (!result.ok) {
    form.submit();
    return;
  }

  if (entry === undefined) {
    location.reload();
    return;
  }

  replaceThread(thread, entry, header, headerIndex(header, button));
  announce(result.value.message);
};

const submitForDocument = async (
  thread: HTMLElement,
  header: HTMLElement,
  form: HTMLFormElement,
  button: HTMLButtonElement,
): Promise<void> => {
  button.setAttribute("aria-disabled", "true");
  const doc = await postFormForDocument(form);
  button.removeAttribute("aria-disabled");

  if (!doc) {
    form.submit();
    return;
  }

  applyThreadDocument(thread, header, headerIndex(header, button), doc);

  const flash = doc.querySelector("#alerts-container .cf-success")?.textContent?.trim();
  if (flash) announce(flash);
};

const submit = (
  thread: HTMLElement,
  header: HTMLElement,
  form: HTMLFormElement,
  button: HTMLButtonElement,
): Promise<void> => {
  const entryUrl = entryUrlOf(thread);

  if (entryUrl) {
    return submitForEntry(thread, header, form, button, entryUrl);
  }

  return submitForDocument(thread, header, form, button);
};

export const setupThreadActions = (): void => {
  document.addEventListener("submit", (event) => {
    const form = event.target instanceof HTMLFormElement ? event.target : null;
    const button = event.submitter instanceof HTMLButtonElement ? event.submitter : null;
    if (!form?.matches(threadActionsSelector) || !button || !isThreadAction(form)) return;

    const thread = form.closest<HTMLElement>(".cf-thread");
    const header = form.closest<HTMLElement>(".cf-message-header");
    if (!thread || !header) return;

    event.preventDefault();
    if (button.getAttribute("aria-disabled") === "true") return;

    void submit(thread, header, form, button);
  });
};
