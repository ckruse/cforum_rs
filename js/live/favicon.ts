let original: string | undefined;

const icon = (): HTMLLinkElement | null =>
  document.querySelector<HTMLLinkElement>('link[rel="icon"][data-new-href]');

const reset = (): void => {
  const link = icon();

  if (link && original !== undefined) {
    link.href = original;
    original = undefined;
  }
};

export const markFavicon = (): void => {
  if (!document.hidden && document.hasFocus()) return;

  const link = icon();
  const href = link?.dataset.newHref;
  if (!link || !href) return;

  original ??= link.href;
  link.href = href;
};

window.addEventListener("focus", reset);
document.addEventListener("visibilitychange", () => {
  if (!document.hidden && document.hasFocus()) reset();
});
