import { announce } from "../announce";

const ANNOUNCE_DELAY = 2000;

const remembered = new Set<string>();
let pending: string[] = [];
let announceTimer: ReturnType<typeof setTimeout> | undefined;

export const headerIds = (root: ParentNode | null | undefined): Set<string> =>
  new Set(
    [...(root?.querySelectorAll<HTMLElement>(".cf-message-header[id]") ?? [])].map(
      (header) => header.id,
    ),
  );

export const newIds = (before: Set<string>, root: ParentNode | null | undefined): string[] =>
  [...headerIds(root)].filter((id) => !before.has(id));

const text = (header: Element, selector: string): string =>
  header.querySelector(selector)?.textContent?.trim() ?? "";

const flushAnnouncement = (): void => {
  announceTimer = undefined;
  const headers = pending.flatMap((id) => document.getElementById(id) ?? []);
  pending = [];

  const [first] = headers;
  if (!first) return;

  if (headers.length === 1) {
    announce(`Neuer Beitrag von ${text(first, ".author")}: ${text(first, ".subject")}`);
  } else {
    announce(`${headers.length} neue Beiträge`);
  }
};

const queueAnnouncement = (id: string): void => {
  pending.push(id);
  announceTimer ??= setTimeout(flushAnnouncement, ANNOUNCE_DELAY);
};

const decorate = (header: HTMLElement): void => {
  if (header.classList.contains("new")) return;

  header.classList.add("new");

  const template = document.getElementById("new-marker");
  const details = header.querySelector(".details");

  if (template instanceof HTMLTemplateElement && details) {
    details.append(template.content.cloneNode(true));
  }
};

export const markNew = (ids: Iterable<string>, silent = false): number => {
  let marked = 0;

  for (const id of ids) {
    const header = document.getElementById(id);
    if (!header || header.classList.contains("visited") || remembered.has(id)) continue;

    remembered.add(id);
    decorate(header);
    marked += 1;

    if (!silent) queueAnnouncement(id);
  }

  return marked;
};

export const restoreMarks = (): void => {
  for (const id of remembered) {
    const header = document.getElementById(id);
    if (header && !header.classList.contains("visited")) decorate(header);
  }
};

document.addEventListener("cf:thread-replaced", restoreMarks);
