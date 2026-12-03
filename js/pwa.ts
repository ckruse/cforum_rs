import { report } from "./error-reporting";

export const SERVICE_WORKER_URL = "/sw.js";

export const registerServiceWorker = (): void => {
  navigator.serviceWorker.register(SERVICE_WORKER_URL).catch((error: unknown) => {
    console.error("service worker:", error);
    report(error);
  });
};
