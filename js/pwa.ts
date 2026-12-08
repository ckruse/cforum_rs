import { showNotice } from "./alerts";

const UPDATE_MESSAGE = "Eine neue Version des Forums ist verfügbar – neu laden";
const SKIP_WAITING = { type: "skip-waiting" };

export const registerServiceWorker = (url: string): void => {
  let requested = false;

  const offerUpdate = (worker: ServiceWorker | null): void => {
    if (!worker || !navigator.serviceWorker.controller) return;

    const notice = showNotice(UPDATE_MESSAGE, location.href);

    notice.querySelector("a")?.addEventListener("click", (event) => {
      event.preventDefault();
      requested = true;
      worker.postMessage(SKIP_WAITING, []);
    });
  };

  navigator.serviceWorker.addEventListener("controllerchange", () => {
    if (requested) location.reload();
  });

  navigator.serviceWorker
    .register(url)
    .then((registration) => {
      offerUpdate(registration.waiting);

      registration.addEventListener("updatefound", () => {
        const worker = registration.installing;

        worker?.addEventListener("statechange", () => {
          if (worker.state === "installed") offerUpdate(worker);
        });
      });
    })
    .catch((error: unknown) => {
      console.error("service worker:", error);
    });
};
