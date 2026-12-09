import { announce } from "../announce";
import { setupValidation } from "../form-validation";
import { inlineAnswerSelector } from "../selectors";
import { isPlainClick } from "../utils";
import type { CfPostingForm } from "./posting-form-element";
import { replaceQuote } from "./text-ops";

interface Open {
  href: string;
  section: HTMLElement;
  trigger: HTMLAnchorElement;
  posting: Element;
  content: string;
}

interface PressedSelection {
  trigger: Element;
  text: string;
}

const cache = new Map<string, Open>();
let open: Open | undefined;
let forms = 0;
let pressedSelection: PressedSelection | undefined;

const postingForm = (entry: Open | undefined): CfPostingForm | null =>
  entry?.section.querySelector<CfPostingForm>("cf-posting-form") ?? null;

const selectedIn = (posting: Element): string => {
  const selection = document.getSelection();
  const content = posting.querySelector(".cf-posting-content");

  if (!selection || selection.isCollapsed || !content) {
    return "";
  }

  const range = selection.getRangeAt(0);
  return content.contains(range.commonAncestorContainer) ? selection.toString().trim() : "";
};

const close = (restoreFocus: boolean): void => {
  if (!open) {
    return;
  }

  const { section, trigger } = open;
  section.remove();
  open = undefined;

  if (restoreFocus && trigger.isConnected) {
    trigger.focus();
  }
};

const show = (entry: Open): void => {
  entry.posting.after(entry.section);
  open = entry;
  postingForm(entry)?.focusStart();
  entry.section.scrollIntoView({ block: "nearest" });
};

const heading = (posting: Element): HTMLHeadingElement => {
  const title = posting.querySelector("[id$='-title']");
  const level = Math.min(Number(title?.tagName.slice(1)) + 1 || 3, 6);
  const subject = title?.textContent?.trim();

  forms += 1;

  const element = document.createElement(`h${level}`) as HTMLHeadingElement;
  element.id = `inline-form-${forms}`;
  element.textContent = subject ? `Antwort auf „${subject}“` : "Antwort verfassen";

  return element;
};

const load = async (
  href: string,
  trigger: HTMLAnchorElement,
  posting: Element,
): Promise<Open | undefined> => {
  try {
    const response = await fetch(href, {
      credentials: "same-origin",
      headers: { accept: "text/html" },
    });

    if (!response.ok) {
      return undefined;
    }

    const page = new DOMParser().parseFromString(await response.text(), "text/html");
    const form = page.querySelector("cf-posting-form");

    if (!form) {
      return undefined;
    }

    const title = heading(posting);
    const section = document.createElement("section");
    section.className = "cf-inline-posting";
    section.setAttribute("aria-labelledby", title.id);
    section.append(title, document.adoptNode(form));

    const inner = form.querySelector("form");

    if (inner) {
      inner.setAttribute("aria-labelledby", title.id);
      setupValidation(inner);
    }

    const content = form.querySelector<HTMLTextAreaElement>("textarea[name=content]")?.value ?? "";

    return { href, section, trigger, posting, content };
  } catch {
    return undefined;
  }
};

const prefill = (entry: Open, selection: string): void => {
  const form = postingForm(entry);
  const textarea = entry.section.querySelector<HTMLTextAreaElement>("textarea[name=content]");

  if (!form || !textarea || form.changed) {
    return;
  }

  const content = selection ? replaceQuote(entry.content, selection) : entry.content;

  if (content !== textarea.value) {
    form.prefill(content);
  }

  if (selection) {
    announce("Markierung zitiert");
  }
};

const onPress = (event: PointerEvent): void => {
  const trigger = (event.target as Element).closest(inlineAnswerSelector);
  const posting = trigger?.closest("article.cf-thread-message");

  pressedSelection = trigger && posting ? { trigger, text: selectedIn(posting) } : undefined;
};

const onClick = async (event: MouseEvent): Promise<void> => {
  if (!isPlainClick(event)) {
    return;
  }

  const trigger = (event.target as Element).closest<HTMLAnchorElement>(inlineAnswerSelector);
  const posting = trigger?.closest("article.cf-thread-message");

  if (!trigger || !posting) {
    return;
  }

  event.preventDefault();

  const selection =
    pressedSelection?.trigger === trigger ? pressedSelection.text : selectedIn(posting);
  pressedSelection = undefined;

  const href = trigger.href;

  if (open?.href === href) {
    postingForm(open)?.focusStart();
    return;
  }

  const current = postingForm(open);

  if (current?.changed) {
    current.focusStart();
    announce("Sie schreiben bereits einen Beitrag. Speichern oder verwerfen Sie ihn zuerst.");
    return;
  }

  trigger.setAttribute("aria-busy", "true");
  const entry = cache.get(href) ?? (await load(href, trigger, posting));
  trigger.removeAttribute("aria-busy");

  if (!entry) {
    location.assign(href);
    return;
  }

  cache.set(href, entry);
  close(false);
  history.pushState({ inlineForm: href, page: location.href }, "", href);
  show(entry);
  prefill(entry, selection);
};

const onCancel = (event: MouseEvent): void => {
  const cancel = (event.target as Element).closest("a[data-cancel]");

  if (!cancel || !open?.section.contains(cancel)) {
    return;
  }

  event.preventDefault();

  const state = history.state as { inlineForm?: string } | null;

  if (state?.inlineForm === open.href) {
    history.back();
  } else {
    close(true);
  }
};

const onPopState = (event: PopStateEvent): void => {
  const href = (event.state as { inlineForm?: string } | null)?.inlineForm;
  const entry = href ? cache.get(href) : undefined;

  if (!entry) {
    close(true);
    return;
  }

  if (open !== entry) {
    close(false);
    show(entry);
  }
};

export const setupInlineForms = (): void => {
  document.addEventListener("pointerdown", onPress, { capture: true });
  document.addEventListener("click", (event) => void onClick(event));
  document.addEventListener("click", onCancel);
  window.addEventListener("popstate", onPopState);
};
