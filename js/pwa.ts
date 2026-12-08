export const registerServiceWorker = (url: string): void => {
  navigator.serviceWorker.register(url).catch((error: unknown) => {
    console.error("service worker:", error);
  });
};
