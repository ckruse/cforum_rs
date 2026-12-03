const CLIENT_CLASSES = ["folded", "active", "new"] as const;

const replaceChild = (article: Element, fresh: Element, selector: string): void => {
  const current = article.querySelector(selector);
  const next = fresh.querySelector(selector);
  if (current && next) current.replaceWith(document.adoptNode(next));
};

const syncModerationText = (article: Element, fresh: Element): void => {
  const current = article.querySelector(":scope > .cf-moderation-text");
  const next = fresh.querySelector(":scope > .cf-moderation-text");

  if (!next) {
    current?.remove();
  } else if (current) {
    current.replaceWith(document.adoptNode(next));
  } else {
    article.querySelector(":scope > .posting-header")?.after(document.adoptNode(next));
  }
};

const syncDeleted = (article: Element, fresh: Element): void => {
  const deleted =
    fresh.querySelector(":scope > .cf-posting-content")?.classList.contains("deleted") ?? false;
  article.querySelector(":scope > .cf-posting-content")?.classList.toggle("deleted", deleted);
};

export const syncPostings = (doc: Document): void => {
  for (const article of document.querySelectorAll<HTMLElement>("article.cf-thread-message[id]")) {
    const fresh = doc.getElementById(article.id);
    if (!fresh?.matches("article.cf-thread-message")) continue;

    const kept = CLIENT_CLASSES.filter((name) => article.classList.contains(name));
    article.className = fresh.className;
    for (const name of CLIENT_CLASSES) article.classList.toggle(name, kept.includes(name));

    replaceChild(article, fresh, ":scope > .posting-header .details");
    syncModerationText(article, fresh);
    syncDeleted(article, fresh);
    replaceChild(article, fresh, ":scope > .posting-footer");
  }
};

export const syncTree = (doc: Document): void => {
  const tree = document.getElementById("thread-tree");
  const fresh = doc.getElementById("thread-tree");
  if (!tree || !fresh) return;

  tree.replaceWith(document.adoptNode(fresh));
  document.dispatchEvent(new CustomEvent("cf:thread-replaced"));
};
