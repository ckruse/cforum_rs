const QUOTE = "article.cf-thread-message .cf-posting-content blockquote";
const FOLDED = "cf-quote-folded";

const isLong = (text: string): boolean => {
  let newlines = 0;

  for (let i = 0; i < text.length; ++i) {
    if (text.charAt(i) === "\n") {
      newlines++;
      if (newlines >= 3 && i >= 100) return true;
    }

    if (i > 300) return true;
  }

  return false;
};

const unfold = (quote: HTMLElement, button: HTMLButtonElement): void => {
  quote.classList.remove(FOLDED);
  button.remove();
};

const enhance = (quote: HTMLElement): void => {
  if (quote.hasAttribute("data-quote-fold") || quote.parentElement?.closest("blockquote")) return;
  if (!isLong(quote.textContent.trim()) || quote.contains(document.activeElement)) return;

  quote.setAttribute("data-quote-fold", "");
  quote.classList.add(FOLDED);
  quote.tabIndex = -1;

  const button = document.createElement("button");
  button.type = "button";
  button.className = "cf-quote-unfold";
  button.textContent = "Zitat vollständig anzeigen";
  button.addEventListener("click", () => {
    unfold(quote, button);
    quote.focus();
  });
  quote.addEventListener("focusin", () => unfold(quote, button), { once: true });
  quote.after(button);
};

const enhanceWithin = (root: ParentNode): void => {
  root.querySelectorAll<HTMLElement>(QUOTE).forEach(enhance);
};

export const setupFoldQuotes = (): void => {
  enhanceWithin(document);

  new MutationObserver((records) => {
    for (const { addedNodes } of records) {
      for (const node of addedNodes) {
        if (!(node instanceof HTMLElement)) continue;
        if (node.matches(QUOTE)) enhance(node);
        enhanceWithin(node);
      }
    }
  }).observe(document.body, { childList: true, subtree: true });
};
