const parseEntry = (html: string): HTMLElement | undefined => {
  const template = document.createElement("template");
  template.innerHTML = html.trim();
  const entry = template.content.firstElementChild;
  return entry instanceof HTMLElement && entry.matches("article.cf-thread") ? entry : undefined;
};

export const fetchThreadEntry = async (
  entryUrl: string,
  threadId: string,
): Promise<HTMLElement | null | undefined> => {
  try {
    const response = await fetch(entryUrl.replace(":id", threadId), { credentials: "same-origin" });

    if (response.status === 204) return null;
    if (!response.ok) return undefined;

    return parseEntry(await response.text());
  } catch {
    return undefined;
  }
};
