import { showSuccess } from "./alerts";
import { syncPostings } from "./posting-sync";
import { threadActionsSelector } from "./selectors";
import { postFormForDocument } from "./utils";

const ACTIONS = [
  "hide",
  "unhide",
  "mark-read",
  "interesting",
  "boring",
  "subscribe",
  "unsubscribe",
];
const BUTTONS = ":is(.thread-icons, .message-icons) button";

const isThreadAction = (form: HTMLFormElement): boolean =>
  ACTIONS.includes(new URL(form.action).pathname.split("/").at(-1) ?? "");

const focusButton = (headerId: string, index: number): void => {
  const buttons = document.getElementById(headerId)?.querySelectorAll<HTMLButtonElement>(BUTTONS);
  buttons?.[index]?.focus();
};

const removeThread = (thread: HTMLElement): void => {
  const next = thread.nextElementSibling?.querySelector<HTMLElement>(".message-link");
  thread.remove();
  next?.focus();
};

const submit = async (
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

  const index = [...header.querySelectorAll(BUTTONS)].indexOf(button);
  const fresh = doc.getElementById(thread.id || header.id)?.closest(".cf-thread");

  if (fresh) {
    thread.replaceWith(fresh);
    focusButton(header.id, index);
  } else {
    removeThread(thread);
  }

  syncPostings(doc);

  const flash = doc.querySelector("#alerts-container .cf-success")?.textContent?.trim();
  if (flash) showSuccess(flash);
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
