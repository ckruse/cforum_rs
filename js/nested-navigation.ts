import { nestedSelector } from "./selectors";

const POSTING = "article.cf-thread-message";
const TREE_LINK = "#thread-tree a.message-link";
const DRAFT_PREFIX = "Entwurf: ";

export const POSTING_ACTIVATED = "cf:posting-activated";

export type PostingActivated = CustomEvent<{ previous: Element | null }>;

type NavigationState = { messageId: string };

const postings = (): Element | null => document.querySelector(nestedSelector);

const messageId = (posting: Element): string => posting.id.replace(/^m/, "");

const visibleSubject = (posting: Element): string => {
  const heading = posting.querySelector(`#${posting.id}-title.subject`);
  if (heading) return heading.textContent?.trim().replace(DRAFT_PREFIX, "") ?? "";

  const parent = posting
    .closest("li")
    ?.parentElement?.closest("li")
    ?.querySelector(`:scope > ${POSTING}`);
  return parent ? visibleSubject(parent) : "";
};

const authorName = (posting: Element): string => {
  const author = posting.querySelector(":scope > .posting-header .details .author");
  if (!author) return "";

  const profile = author.querySelector(".author-profile");
  if (profile) return profile.textContent?.trim() ?? "";

  const copy = author.cloneNode(true) as Element;
  for (const hidden of copy.querySelectorAll(".visually-hidden")) hidden.remove();
  return copy.textContent?.trim() ?? "";
};

const titlePart = (posting: Element): string => {
  const date =
    posting.querySelector(":scope > .posting-header .permalink time")?.textContent?.trim() ?? "";
  return `${visibleSubject(posting)} von ${authorName(posting)}, ${date}`;
};

const updateTitle = (previous: Element, posting: Element): void => {
  const before = titlePart(previous);
  if (document.title.includes(before))
    document.title = document.title.replace(before, titlePart(posting));
};

const updateSubnav = (previousId: string, id: string): void => {
  for (const link of document.querySelectorAll<HTMLAnchorElement>("nav.subnav a[href]")) {
    if (!link.pathname.endsWith(`/${previousId}`)) continue;

    link.pathname = link.pathname.replace(new RegExp(`/${previousId}$`), `/${id}`);
    link.hash = `#m${id}`;
  }
};

const updateSkipLink = (posting: Element, root: Element | null): void => {
  const list = document.querySelector(".cf-skip-links ul");
  if (!list) return;

  const current = list.querySelector<HTMLAnchorElement>('a[href^="#m"]');

  if (posting === root) {
    current?.closest("li")?.remove();
    return;
  }

  if (current) {
    current.href = `#${posting.id}`;
    return;
  }

  const item = document.createElement("li");
  const link = document.createElement("a");
  link.href = `#${posting.id}`;
  link.textContent = "Zum aktuellen Beitrag";
  item.append(link);

  const postingsLink = list.querySelector('a[href="#postings"]')?.closest("li");
  if (postingsLink) postingsLink.after(item);
  else list.prepend(item);
};

const updateTree = (previousId: string | null, id: string): void => {
  if (previousId) {
    const old = document.getElementById(`tree-m${previousId}`);
    old?.classList.remove("active");
    old?.querySelector("a.message-link")?.removeAttribute("aria-current");
  }

  const header = document.getElementById(`tree-m${id}`);
  header?.classList.add("active");
  header?.querySelector("a.message-link")?.setAttribute("aria-current", "true");
};

export const activatePosting = (posting: Element): void => {
  const container = posting.closest(nestedSelector);
  const previous = container?.querySelector(`${POSTING}.active`) ?? null;

  if (previous) {
    previous.classList.remove("active");
    previous.querySelector(":scope > .posting-header .permalink")?.removeAttribute("aria-current");
  }

  posting.classList.add("active");
  posting
    .querySelector(":scope > .posting-header .permalink")
    ?.setAttribute("aria-current", "true");

  const id = messageId(posting);
  const previousId = previous ? messageId(previous) : null;

  updateTree(previousId, id);
  updateSkipLink(posting, container?.querySelector(POSTING) ?? null);

  if (previous && previousId && previous !== posting) {
    updateTitle(previous, posting);
    updateSubnav(previousId, id);
  }

  posting.dispatchEvent(
    new CustomEvent(POSTING_ACTIVATED, { bubbles: true, detail: { previous } }),
  );
};

const focusHeading = (posting: Element): void => {
  const heading = posting.querySelector<HTMLElement>(`#${posting.id}-title`);
  if (!heading) return;

  if (!heading.hasAttribute("tabindex")) heading.setAttribute("tabindex", "-1");
  heading.focus();
};

const postingFor = (id: string | undefined): Element | null => {
  const posting = id ? document.getElementById(`m${id}`) : null;
  return posting?.matches(POSTING) && postings()?.contains(posting) ? posting : null;
};

const hashId = (hash: string): string | undefined => /^#m(\d+)$/.exec(hash)?.[1];

const targetPosting = (link: HTMLAnchorElement): Element | null => {
  if (link.origin !== location.origin || link.search !== location.search) return null;
  return postingFor(hashId(link.hash));
};

const isPlainClick = (event: MouseEvent): boolean =>
  !event.defaultPrevented &&
  event.button === 0 &&
  !event.ctrlKey &&
  !event.metaKey &&
  !event.shiftKey &&
  !event.altKey;

const onClick = (event: MouseEvent): void => {
  if (!isPlainClick(event) || !(event.target instanceof Element)) return;

  const link = event.target.closest<HTMLAnchorElement>(TREE_LINK);
  const posting = link ? targetPosting(link) : null;
  if (!link || !posting) return;

  event.preventDefault();
  history.pushState({ messageId: messageId(posting) } satisfies NavigationState, "", link.href);
  activatePosting(posting);
  focusHeading(posting);
};

const onPopState = (event: PopStateEvent): void => {
  const id = (event.state as NavigationState | null)?.messageId;
  if (!id) return;

  const posting = postingFor(id);

  if (posting) {
    activatePosting(posting);
  } else {
    location.reload();
  }
};

export const setupNestedNavigation = (): void => {
  const active = postings()?.querySelector(`${POSTING}.active`);
  if (!active) return;

  history.replaceState({ messageId: messageId(active) } satisfies NavigationState, "");
  document.addEventListener("click", onClick);
  window.addEventListener("popstate", onPopState);
};
