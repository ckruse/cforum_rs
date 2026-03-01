const CLIENT_CLASSES = ["folded", "active", "new"] as const;

export const syncPostings = (doc: Document): void => {
  for (const article of document.querySelectorAll<HTMLElement>("article.cf-thread-message[id]")) {
    const fresh = doc.getElementById(article.id);
    if (!fresh?.matches("article.cf-thread-message")) continue;

    const kept = CLIENT_CLASSES.filter((name) => article.classList.contains(name));
    article.className = fresh.className;
    for (const name of CLIENT_CLASSES) article.classList.toggle(name, kept.includes(name));

    const footer = article.querySelector(".posting-footer");
    const freshFooter = fresh.querySelector(".posting-footer");
    if (footer && freshFooter) footer.replaceWith(document.adoptNode(freshFooter));
  }
};

export const syncTree = (doc: Document): void => {
  const tree = document.getElementById("thread-tree");
  const fresh = doc.getElementById("thread-tree");
  if (tree && fresh) tree.replaceWith(document.adoptNode(fresh));
};
