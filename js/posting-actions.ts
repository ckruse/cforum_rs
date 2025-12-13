import { showSuccess } from "./alerts";
import { syncPostings, syncTree } from "./posting-sync";
import { postingActionsSelector } from "./selectors";
import { postFormForDocument } from "./utils";

const GROUPS = ":is(.controls, .admin-links)";
const FOCUSABLE = ":is(button, a[href])";

interface Position {
  group: number;
  index: number;
}

const positionOf = (footer: Element, button: HTMLButtonElement): Position => {
  const groups = [...footer.querySelectorAll(GROUPS)];
  const group = button.closest(GROUPS);
  const index = group ? [...group.querySelectorAll(FOCUSABLE)].indexOf(button) : -1;

  return { group: group ? groups.indexOf(group) : -1, index };
};

const focusAt = (articleId: string, { group, index }: Position): void => {
  const footer = document.getElementById(articleId)?.querySelector(".posting-footer");
  const target = footer?.querySelectorAll(GROUPS)[group];
  const controls = target?.querySelectorAll<HTMLElement>(FOCUSABLE);

  (controls?.[index] ?? controls?.[0] ?? footer?.querySelector<HTMLElement>(FOCUSABLE))?.focus();
};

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

  const position = positionOf(footer, button);

  syncTree(doc);
  syncPostings(doc);
  focusAt(article.id, position);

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
