import { disclosure } from "./disclosure";
import { postingDisclosureSelector } from "./selectors";

const enhance = (wrapper: HTMLElement): void => {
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

  if (panel.contains(document.activeElement)) menu.setOpen(true);
};

const enhanceWithin = (root: ParentNode): void => {
  root.querySelectorAll<HTMLElement>(postingDisclosureSelector).forEach(enhance);
};

export const setupPostingDisclosures = (): void => {
  enhanceWithin(document);

  new MutationObserver((records) => {
    for (const { addedNodes } of records) {
      for (const node of addedNodes) {
        if (!(node instanceof HTMLElement)) continue;
        if (node.matches(postingDisclosureSelector)) enhance(node);
        enhanceWithin(node);
      }
    }
  }).observe(document.body, { childList: true, subtree: true });
};
