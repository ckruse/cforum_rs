import { showSuccess } from "./alerts";
import { markUnreadSelector } from "./selectors";
import { postForm } from "./utils";

interface UnreadResult {
  message: string;
}

const isUnreadAction = (form: HTMLFormElement): boolean =>
  new URL(form.action).pathname.endsWith("/unread");

const markTreeUnread = (article: HTMLElement): void => {
  const header = document.getElementById(`tree-${article.id}`);
  if (!header) return;

  header.classList.remove("visited");

  const status = header.querySelector(".message-link > .visually-hidden:last-child");
  if (!status) return;

  const remaining = (status.textContent ?? "")
    .trim()
    .replace(/^\(|\)$/g, "")
    .split(", ")
    .filter((entry) => entry !== "gelesen");

  if (remaining.length > 0) {
    status.textContent = ` (${remaining.join(", ")})`;
  } else {
    status.remove();
  }
};

const submit = async (
  article: HTMLElement,
  form: HTMLFormElement,
  button: HTMLButtonElement,
): Promise<void> => {
  button.setAttribute("aria-disabled", "true");
  const result = await postForm<UnreadResult>(form);

  if (!result.ok) {
    button.removeAttribute("aria-disabled");
    form.submit();
    return;
  }

  markTreeUnread(article);
  button.textContent = "als ungelesen markiert";
  showSuccess(result.value.message);
};

export const setupMarkUnread = (): void => {
  document.addEventListener("submit", (event) => {
    const form = event.target instanceof HTMLFormElement ? event.target : null;
    const button = event.submitter instanceof HTMLButtonElement ? event.submitter : null;
    if (!form?.matches(markUnreadSelector) || !button || !isUnreadAction(form)) return;

    const article = form.closest<HTMLElement>(".cf-thread-message");
    if (!article) return;

    event.preventDefault();
    if (button.getAttribute("aria-disabled") === "true") return;

    void submit(article, form, button);
  });
};
