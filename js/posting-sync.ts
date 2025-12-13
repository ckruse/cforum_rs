export const syncPostings = (doc: Document): void => {
  for (const article of document.querySelectorAll<HTMLElement>("article.cf-thread-message[id]")) {
    const fresh = doc.getElementById(article.id);
    if (!fresh?.matches("article.cf-thread-message")) continue;

    article.className = fresh.className;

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
