export const DRAFT_PREFIX = "cf-draft:";
const SUBMITTED = "cf-draft-submitted";

export const removeDraft = (storage: Storage, key: string): void => {
  try {
    storage.removeItem(DRAFT_PREFIX + key);
  } catch {
    return;
  }
};

export const markSubmitted = (key: string): void => {
  try {
    sessionStorage.setItem(SUBMITTED, key);
  } catch {
    return;
  }
};

export const settleDrafts = (): void => {
  try {
    const key = sessionStorage.getItem(SUBMITTED);

    if (key === null) {
      return;
    }

    sessionStorage.removeItem(SUBMITTED);

    const [nav] = performance.getEntriesByType("navigation") as PerformanceNavigationTiming[];

    if (nav?.type === "navigate" && nav.redirectCount > 0) {
      removeDraft(localStorage, key);
    }
  } catch {
    return;
  }
};
