import { showNotice } from "./alerts";

const UPDATE_MESSAGE = "Eine neue Version des Forums ist verfügbar – neu laden";

export const registerServiceWorker = (url: string): void => {
  const scriptUrl = new URL(url, location.href).href;

  navigator.serviceWorker.addEventListener("controllerchange", () => {
    const controller = navigator.serviceWorker.controller;
    if (controller && controller.scriptURL !== scriptUrl) showNotice(UPDATE_MESSAGE, location.href);
  });

  navigator.serviceWorker.register(url).catch((error: unknown) => {
    console.error("service worker:", error);
  });
};
