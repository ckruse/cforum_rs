import { enhance } from "../posting-content/enhance";
import { observeScrollables } from "../posting-content/scrollables";
import { postJson } from "../utils";

export type PreviewKind = "posting" | "mail" | "advent";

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
  observeScrollables(target);
  return true;
};
