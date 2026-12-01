import { highlight } from "../posting-content/highlight";
import { updateScrollable } from "../posting-content/scrollables";
import { scrollableSelector } from "../selectors";
import { postJson } from "../utils";

export type PreviewKind = "posting" | "mail" | "advent";

const enhance = async (root: HTMLElement): Promise<void> => {
  if (root.querySelector("code.math-source")) {
    const { renderFormulas } = await import("../posting-content/math");
    renderFormulas(root.parentElement ?? root);
  }

  await highlight(root.parentElement ?? root);

  for (const element of root.querySelectorAll<HTMLElement>(scrollableSelector)) {
    updateScrollable(element);
  }
};

const CACHE_SIZE = 20;
const cache = new Map<string, string>();

const cached = (key: string): string | undefined => {
  const html = cache.get(key);

  if (html !== undefined) {
    cache.delete(key);
    cache.set(key, html);
  }

  return html;
};

const remember = (key: string, html: string): void => {
  cache.set(key, html);

  if (cache.size > CACHE_SIZE) {
    const oldest = cache.keys().next();

    if (!oldest.done) {
      cache.delete(oldest.value);
    }
  }
};

const cacheKey = (content: string, kind: PreviewKind): string => `${kind}\n${content}`;

export const isCached = (content: string, kind: PreviewKind): boolean =>
  cache.has(cacheKey(content, kind));

const fetchHtml = async (content: string, kind: PreviewKind): Promise<string | undefined> => {
  const key = cacheKey(content, kind);
  const hit = cached(key);

  if (hit !== undefined) {
    return hit;
  }

  const result = await postJson<{ html: string }>("/api/preview", { content, kind });

  if (!result.ok) {
    return undefined;
  }

  remember(key, result.value.html);
  return result.value.html;
};

export const renderPreview = async (
  target: HTMLElement,
  content: string,
  kind: PreviewKind,
): Promise<boolean> => {
  const html = await fetchHtml(content, kind);

  if (html === undefined) {
    target.textContent = "Die Vorschau konnte nicht erstellt werden.";
    return false;
  }

  target.innerHTML = html;
  await enhance(target);
  return true;
};
