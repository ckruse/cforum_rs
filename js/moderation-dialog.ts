import { footerPosition, headerIndex, refreshHeader, refreshPosting } from "./action-refresh";
import { announce } from "./announce";
import { moderationDialogSelector } from "./selectors";
import { getDocument, postFormResponse } from "./utils";

const ACTIONS = ["delete", "no-answer"];
const TITLE_ID = "moderate-title";
const DETAILS_ID = "moderate-details";

interface Content {
  title: string;
  details: Element | null;
  alert: Element | null;
  form: HTMLFormElement;
}

let opening = false;

const isModerationLink = (link: HTMLAnchorElement): boolean =>
  ACTIONS.includes(new URL(link.href).pathname.split("/").at(-1) ?? "");

const contentOf = (doc: Document): Content | null => {
  const form = doc.querySelector<HTMLFormElement>(`form[aria-labelledby="${TITLE_ID}"]`);
  const title = doc.getElementById(TITLE_ID)?.textContent?.trim();
  if (!form || !title) return null;

  return {
    title,
    details: doc.getElementById(DETAILS_ID),
    alert: doc.querySelector(`#${TITLE_ID} ~ .cf-alert`),
    form,
  };
};

const syncCustomReason = (form: HTMLFormElement): void => {
  const field = form.querySelector<HTMLTextAreaElement>('textarea[name="custom_reason"]');
  const group = field?.closest<HTMLElement>(".cf-cgroup");
  if (!field || !group) return;

  const custom = new FormData(form).get("reason") === "custom";
  group.hidden = !custom;
  field.required = custom;
};

const replaceCancel = (form: HTMLFormElement, dialog: HTMLDialogElement): void => {
  const link = form.querySelector<HTMLAnchorElement>(".form-actions a");
  if (!link) return;

  const button = document.createElement("button");
  button.type = "button";
  button.className = link.className;
  button.textContent = link.textContent;
  button.addEventListener("click", () => dialog.close());
  link.replaceWith(button);
};

const focusFirstField = (form: HTMLFormElement): void => {
  const invalid = form.querySelector<HTMLElement>('[aria-invalid="true"]');
  const scope = invalid ?? form;
  const target = invalid?.matches("input, textarea, select")
    ? invalid
    : (scope.querySelector<HTMLElement>('input[name="reason"]:checked') ??
      scope.querySelector<HTMLElement>('input[name="reason"], textarea'));

  target?.focus();
};

const render = (
  dialog: HTMLDialogElement,
  body: HTMLElement,
  content: Content,
): HTMLFormElement => {
  const form = document.adoptNode(content.form);
  const nodes: Node[] = [];

  if (content.alert) nodes.push(document.adoptNode(content.alert));
  if (content.details) nodes.push(document.adoptNode(content.details));
  nodes.push(form);

  body.replaceChildren(...nodes);
  replaceCancel(form, dialog);
  syncCustomReason(form);

  return form;
};

const refresh = (trigger: HTMLAnchorElement): Promise<boolean> => {
  const thread = trigger.closest<HTMLElement>(".cf-thread");
  const header = trigger.closest<HTMLElement>(".cf-message-header");
  if (thread && header) return refreshHeader(thread, header, headerIndex(header, trigger));

  const article = trigger.closest<HTMLElement>("article.cf-thread-message[id]");
  const footer = trigger.closest(".posting-footer");
  if (article && footer) return refreshPosting(article.id, footerPosition(footer, trigger));

  location.reload();
  return Promise.resolve(false);
};

const messageOf = (body: string): string | null => {
  try {
    const answer = JSON.parse(body) as { message?: unknown };
    return typeof answer.message === "string" ? answer.message : null;
  } catch {
    return null;
  }
};

const submit = async (
  dialog: HTMLDialogElement,
  body: HTMLElement,
  form: HTMLFormElement,
  trigger: HTMLAnchorElement,
): Promise<void> => {
  const button = form.querySelector<HTMLButtonElement>('button[type="submit"]');
  form.setAttribute("aria-busy", "true");
  button?.setAttribute("aria-disabled", "true");

  const response = await postFormResponse(form, "application/json");

  form.removeAttribute("aria-busy");
  button?.removeAttribute("aria-disabled");

  if (response?.status === 422) {
    const content = contentOf(new DOMParser().parseFromString(response.body, "text/html"));

    if (content) {
      focusFirstField(render(dialog, body, content));
      return;
    }
  }

  const message = response?.status === 200 ? messageOf(response.body) : null;

  if (message === null) {
    form.submit();
    return;
  }

  dialog.dataset.done = "";
  dialog.close();

  if (await refresh(trigger)) announce(message);
};

const open = (trigger: HTMLAnchorElement, content: Content): void => {
  const dialog = document.createElement("dialog");
  dialog.className = "cf-moderation-dialog";
  dialog.setAttribute("aria-labelledby", TITLE_ID);
  if (content.details) dialog.setAttribute("aria-describedby", DETAILS_ID);

  const heading = document.createElement("h2");
  heading.id = TITLE_ID;
  heading.textContent = content.title;

  const body = document.createElement("div");
  body.className = "cf-moderation-dialog-body";

  dialog.append(heading, body);
  const form = render(dialog, body, content);

  dialog.addEventListener("change", (event) => {
    if (event.target instanceof HTMLInputElement && event.target.form) {
      syncCustomReason(event.target.form);
    }
  });

  dialog.addEventListener("submit", (event) => {
    const target = event.target instanceof HTMLFormElement ? event.target : null;
    if (!target) return;

    event.preventDefault();
    if (target.getAttribute("aria-busy") === "true") return;

    void submit(dialog, body, target, trigger);
  });

  dialog.addEventListener("close", () => {
    const done = dialog.dataset.done !== undefined;
    dialog.remove();
    if (!done && trigger.isConnected) trigger.focus();
  });

  document.body.append(dialog);
  dialog.showModal();
  focusFirstField(form);
};

const load = async (trigger: HTMLAnchorElement): Promise<void> => {
  opening = true;
  trigger.setAttribute("aria-busy", "true");

  const doc = await getDocument(trigger.href);
  const content = doc ? contentOf(doc) : null;

  trigger.removeAttribute("aria-busy");
  opening = false;

  if (!content) {
    location.assign(trigger.href);
    return;
  }

  open(trigger, content);
};

export const setupModerationDialog = (): void => {
  document.addEventListener("click", (event) => {
    if (event.defaultPrevented || event.button !== 0) return;
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;

    const trigger =
      event.target instanceof Element
        ? event.target.closest<HTMLAnchorElement>(moderationDialogSelector)
        : null;
    if (!trigger || !isModerationLink(trigger)) return;

    event.preventDefault();
    if (opening) return;

    void load(trigger);
  });

  document.addEventListener("keydown", (event) => {
    if (event.key !== " " || event.defaultPrevented) return;

    const trigger =
      event.target instanceof Element
        ? event.target.closest<HTMLAnchorElement>(moderationDialogSelector)
        : null;
    if (trigger?.getAttribute("role") !== "button") return;

    event.preventDefault();
    trigger.click();
  });
};
