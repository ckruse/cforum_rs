import { pushOwnedByCurrentUser } from "../push-owner";

const NOTIFICATION_TITLE = "SELFHTML Forum";
const NOTIFICATION_ICON = "/assets/images/icon-192.png";

const userIsLooking = (): boolean => !document.hidden && document.hasFocus();

export const notificationsSupported = (): boolean => "Notification" in window;

const permitted = (): boolean => notificationsSupported() && Notification.permission === "granted";

const workerRegistration = async (): Promise<ServiceWorkerRegistration | undefined> => {
  if (!("serviceWorker" in navigator)) return undefined;

  return navigator.serviceWorker.getRegistration();
};

const showWithConstructor = (body: string, url: string, tag: string): void => {
  try {
    const notification = new Notification(NOTIFICATION_TITLE, {
      body,
      tag,
      icon: NOTIFICATION_ICON,
    });

    notification.addEventListener("click", () => {
      window.focus();
      window.location.assign(url);
      notification.close();
    });
  } catch {
    return;
  }
};

export const showSystemNotification = async (
  body: string,
  url: string,
  tag: string = url,
): Promise<void> => {
  if (userIsLooking() || !permitted()) return;

  const registration = await workerRegistration().catch(() => undefined);

  if (registration) {
    await registration.showNotification(NOTIFICATION_TITLE, {
      body,
      tag,
      icon: NOTIFICATION_ICON,
      data: { url },
    });
    return;
  }

  showWithConstructor(body, url, tag);
};

const subscribed = async (): Promise<boolean> => {
  if (!permitted()) return false;

  const registration = await workerRegistration();
  const subscription = await registration?.pushManager?.getSubscription();

  return Boolean(subscription) && pushOwnedByCurrentUser();
};

export const notifySystem = async (body: string, url: string): Promise<void> => {
  if (userIsLooking() || !(await subscribed())) return;

  await showSystemNotification(body, url);
};

export const updateAppBadge = (count: number): void => {
  if (!("setAppBadge" in navigator)) return;

  const update = count > 0 ? navigator.setAppBadge(count) : navigator.clearAppBadge();
  update.catch(() => undefined);
};
