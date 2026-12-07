import { storage } from "./utils";

const OWNER_KEY = "cf_push_user";

export const currentUserId = (): string | undefined => document.body.dataset.userId;

export const pushOwnedByCurrentUser = (): boolean => {
  const userId = currentUserId();

  return userId !== undefined && storage()?.getItem(OWNER_KEY) === userId;
};

export const claimPush = (): void => {
  const userId = currentUserId();
  if (userId) storage()?.setItem(OWNER_KEY, userId);
};

export const releasePush = (): void => {
  storage()?.removeItem(OWNER_KEY);
};
