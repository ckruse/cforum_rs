import { applyPostingDocument, footerPosition } from "./action-refresh";
import { showSuccess } from "./alerts";
import { postingActionsSelector } from "./selectors";
import { postFormForDocument } from "./utils";

const isUnreadAction = (form: HTMLFormElement): boolean =>
  new URL(form.action).pathname.endsWith("/unread");

const submit = async (
  article: HTMLElement,
  footer: Element,
  form: HTMLFormElement,
  button: HTMLButtonElement,
): Promise<void> => {
  button.setAttribute("aria-disabled", "true");
  const doc = await postFormForDocument(form);

  if (!doc) {
    button.removeAttribute("aria-disabled");
    form.submit();
    return;
  }

  applyPostingDocument(article.id, footerPosition(footer, button), doc);

  const flash = doc.querySelector("#alerts-container .cf-success")?.textContent?.trim();
  if (flash) showSuccess(flash);
};

export const setupPostingActions = (): void => {
  document.addEventListener("submit", (event) => {
    const form = event.target instanceof HTMLFormElement ? event.target : null;
    const button = event.submitter instanceof HTMLButtonElement ? event.submitter : null;
    if (!form?.matches(postingActionsSelector) || !button || isUnreadAction(form)) return;

    const article = form.closest<HTMLElement>("article.cf-thread-message[id]");
    const footer = form.closest(".posting-footer");
    if (!article || !footer) return;

    event.preventDefault();
    if (button.getAttribute("aria-disabled") === "true") return;

    void submit(article, footer, form, button);
  });
};
