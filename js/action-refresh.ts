import { syncPostings, syncTree } from "./posting-sync";
import { fetchThreadEntry } from "./thread-entry";
import { getDocument, pageUrl, suppressPreview } from "./utils";

const HEADER_CONTROLS = ":is(.thread-icons, .message-icons) :is(button, a[href])";
const FOOTER_GROUPS = ":is(.controls, .admin-links)";
const FOOTER_CONTROLS = ":is(button, a[href])";

export interface Position {
  group: number;
  index: number;
}

export const headerIndex = (header: Element, control: Element): number =>
  [...header.querySelectorAll(HEADER_CONTROLS)].indexOf(control);

const focusHeaderControl = (headerId: string, index: number): void => {
  const controls = document
    .getElementById(headerId)
    ?.querySelectorAll<HTMLElement>(HEADER_CONTROLS);
  const control = controls?.[index];
  suppressPreview(control);
  control?.focus();
};

const removeThread = (thread: HTMLElement): void => {
  const neighbour = thread.nextElementSibling ?? thread.previousElementSibling;
  const target =
    neighbour?.querySelector<HTMLElement>(".message-link") ??
    document.getElementById("main-content");

  thread.remove();
  target?.focus();
};

export const replaceThread = (
  thread: HTMLElement,
  fresh: Element | null | undefined,
  header: HTMLElement,
  index: number,
): void => {
  if (fresh) {
    thread.replaceWith(fresh);
    focusHeaderControl(header.id, index);
  } else {
    removeThread(thread);
  }

  document.dispatchEvent(new CustomEvent("cf:thread-replaced"));
};

export const entryUrlOf = (thread: HTMLElement): string | undefined =>
  thread.id
    ? thread.closest<HTMLElement>(".cf-thread-list[data-live-entry]")?.dataset.liveEntry
    : undefined;

export const applyThreadDocument = (
  thread: HTMLElement,
  header: HTMLElement,
  index: number,
  doc: Document,
): void => {
  replaceThread(
    thread,
    doc.getElementById(thread.id || header.id)?.closest(".cf-thread"),
    header,
    index,
  );
  syncPostings(doc);
};

export const refreshHeader = async (
  thread: HTMLElement,
  header: HTMLElement,
  index: number,
): Promise<boolean> => {
  const entryUrl = entryUrlOf(thread);

  if (entryUrl) {
    const entry = await fetchThreadEntry(entryUrl, thread.id.slice(1));

    if (entry === undefined) {
      location.reload();
      return false;
    }

    replaceThread(thread, entry, header, index);
    return true;
  }

  const doc = await getDocument(pageUrl());

  if (!doc) {
    location.reload();
    return false;
  }

  applyThreadDocument(thread, header, index, doc);
  return true;
};

export const footerPosition = (footer: Element, control: Element): Position => {
  const groups = [...footer.querySelectorAll(FOOTER_GROUPS)];
  const group = control.closest(FOOTER_GROUPS);
  const index = group ? [...group.querySelectorAll(FOOTER_CONTROLS)].indexOf(control) : -1;

  return { group: group ? groups.indexOf(group) : -1, index };
};

const focusFooterControl = (articleId: string, { group, index }: Position): void => {
  const footer = document.getElementById(articleId)?.querySelector(".posting-footer");
  const target = footer?.querySelectorAll(FOOTER_GROUPS)[group];
  const controls = target?.querySelectorAll<HTMLElement>(FOOTER_CONTROLS);

  (
    controls?.[index] ??
    controls?.[0] ??
    footer?.querySelector<HTMLElement>(FOOTER_CONTROLS)
  )?.focus();
};

export const applyPostingDocument = (
  articleId: string,
  position: Position,
  doc: Document,
): void => {
  syncTree(doc);
  syncPostings(doc);
  focusFooterControl(articleId, position);
};

export const refreshPosting = async (articleId: string, position: Position): Promise<boolean> => {
  const doc = await getDocument(pageUrl());

  if (!doc) {
    location.reload();
    return false;
  }

  applyPostingDocument(articleId, position, doc);
  return true;
};
