import { disclosure } from "./disclosure";
import { postingDisclosureSelector } from "./selectors";

const enhance = (wrapper: HTMLElement, open: ReadonlySet<string>): void => {
  const panel = wrapper.querySelector<HTMLElement>(":scope > [id]");
  const label = wrapper.dataset.disclosureLabel;
  if (wrapper.hasAttribute("data-disclosure") || !panel || !label) return;

  const menu = disclosure(wrapper, panel, label, "cf-btn cf-posting-disclosure-toggle");
  wrapper.setAttribute("data-disclosure", "");

  if (wrapper.hasAttribute("data-disclosure-compact")) {
    const text = document.createElement("span");
    text.className = "visually-hidden";
    text.textContent = label;
    menu.button.replaceChildren(text);
    menu.button.title = label;
    menu.button.classList.add("cf-posting-disclosure-toggle-compact");
  }

  const article = wrapper.closest("article[id]");
  if (article) menu.button.setAttribute("aria-describedby", `${article.id}-title`);

  menu.setOpen(open.has(panel.id) || panel.contains(document.activeElement));
};

export const enhancePostingDisclosures = (root: ParentNode, open: ReadonlySet<string>): void => {
  for (const wrapper of root.querySelectorAll<HTMLElement>(postingDisclosureSelector)) {
    enhance(wrapper, open);
  }
};

export const setupPostingDisclosures = (): void => {
  const none = new Set<string>();
  enhancePostingDisclosures(document, none);

  new MutationObserver((records) => {
    for (const { addedNodes } of records) {
      for (const node of addedNodes) {
        if (!(node instanceof HTMLElement)) continue;
        if (node.matches(postingDisclosureSelector)) enhance(node, none);
        enhancePostingDisclosures(node, none);
      }
    }
  }).observe(document.body, { childList: true, subtree: true });
};
