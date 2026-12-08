import { announce } from "./announce";
import { shareFormSelector, webShareSelector } from "./selectors";
import { storage } from "./utils";

const instanceKey = "cf_mastodon_instance";

const setupWebShare = (container: HTMLElement): void => {
  if (typeof navigator.share !== "function") return;

  const button = container.querySelector("button");
  if (!button) return;

  const data: ShareData = {
    title: container.dataset.title,
    url: container.dataset.url,
  };

  container.hidden = false;
  button.addEventListener("click", () => {
    navigator.share(data).catch((error: unknown) => {
      if (error instanceof DOMException && error.name === "AbortError") return;
      announce("Das Teilen ist fehlgeschlagen.");
    });
  });
};

const setupInstance = (form: HTMLFormElement): void => {
  const store = storage();
  const input = form.elements.namedItem("instance");
  if (!store || !(input instanceof HTMLInputElement)) return;

  const saved = store.getItem(instanceKey);
  if (saved && !input.value) input.value = saved;

  form.addEventListener("submit", () => {
    const value = input.value.trim();
    if (value) store.setItem(instanceKey, value);
  });
};

export const setupShare = (): void => {
  document.querySelectorAll<HTMLElement>(webShareSelector).forEach(setupWebShare);
  document.querySelectorAll<HTMLFormElement>(shareFormSelector).forEach(setupInstance);
};
