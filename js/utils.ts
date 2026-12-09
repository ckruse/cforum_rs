type Result<T> = { ok: true; value: T } | { ok: false };
type UploadResult<T> = { ok: true; value: T } | { ok: false; error?: string };

const request = async <T>(url: string, init: RequestInit): Promise<Result<T>> => {
  try {
    const response = await fetch(url, { credentials: "same-origin", ...init });

    if (!response.ok) {
      return { ok: false };
    }

    return { ok: true, value: (await response.json()) as T };
  } catch {
    return { ok: false };
  }
};

export const getJson = <T>(url: string, signal?: AbortSignal): Promise<Result<T>> =>
  request<T>(url, { signal, headers: { accept: "application/json" } });

export const postJson = <T>(url: string, body: unknown, signal?: AbortSignal): Promise<Result<T>> =>
  request<T>(url, {
    method: "POST",
    signal,
    headers: {
      accept: "application/json",
      "content-type": "application/json",
    },
    body: JSON.stringify(body),
  });

export const sendJson = async (
  url: string,
  body: unknown,
  init: RequestInit = {},
): Promise<boolean> => {
  try {
    const response = await fetch(url, {
      method: "POST",
      credentials: "same-origin",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
      ...init,
    });

    return response.ok;
  } catch {
    return false;
  }
};

const formBody = (form: HTMLFormElement, submitter?: HTMLButtonElement): URLSearchParams => {
  const body = new URLSearchParams();

  for (const [name, value] of new FormData(form)) {
    if (typeof value === "string") body.append(name, value);
  }

  if (submitter?.name) body.append(submitter.name, submitter.value);

  return body;
};

export const postForm = <T>(
  form: HTMLFormElement,
  submitter?: HTMLButtonElement,
): Promise<Result<T>> =>
  request<T>(form.action, {
    method: "POST",
    headers: { accept: "application/json" },
    body: formBody(form, submitter),
  });

export const postFormForDocument = async (form: HTMLFormElement): Promise<Document | null> => {
  try {
    const response = await fetch(form.action, {
      method: "POST",
      credentials: "same-origin",
      cache: "no-store",
      body: formBody(form),
    });

    if (!response.ok) {
      return null;
    }

    return new DOMParser().parseFromString(await response.text(), "text/html");
  } catch {
    return null;
  }
};

interface FormResponse {
  status: number;
  body: string;
}

export const postFormResponse = async (
  form: HTMLFormElement,
  accept: string,
): Promise<FormResponse | null> => {
  try {
    const response = await fetch(form.action, {
      method: "POST",
      credentials: "same-origin",
      cache: "no-store",
      headers: { accept },
      body: formBody(form),
    });

    return { status: response.status, body: await response.text() };
  } catch {
    return null;
  }
};

export const pageUrl = (): string =>
  (history.state as { page?: string } | null)?.page ?? location.href;

export const getDocument = async (url: string): Promise<Document | null> => {
  try {
    const response = await fetch(url, {
      credentials: "same-origin",
      cache: "no-store",
      headers: { "cf-background": "1" },
    });

    if (!response.ok) {
      return null;
    }

    return new DOMParser().parseFromString(await response.text(), "text/html");
  } catch {
    return null;
  }
};

export const postFile = async <T>(url: string, body: FormData): Promise<UploadResult<T>> => {
  try {
    const response = await fetch(url, {
      method: "POST",
      credentials: "same-origin",
      headers: { accept: "application/json" },
      body,
    });

    if (response.ok) {
      return { ok: true, value: (await response.json()) as T };
    }

    const answer = (await response.json().catch(() => null)) as {
      error?: string;
    } | null;
    return { ok: false, error: answer?.error };
  } catch {
    return { ok: false };
  }
};

export const sorted = <T>(list: readonly T[], compare: (a: T, b: T) => number): T[] => {
  const copy = [...list];
  copy.sort(compare);

  return copy;
};

export const debounce = <A extends unknown[]>(fn: (...args: A) => void, ms: number) => {
  let timer: ReturnType<typeof setTimeout> | undefined;

  const debounced = (...args: A): void => {
    clearTimeout(timer);
    timer = setTimeout(() => fn(...args), ms);
  };

  debounced.cancel = (): void => clearTimeout(timer);

  return debounced;
};

export const isPlainClick = (event: MouseEvent): boolean =>
  !event.defaultPrevented &&
  event.button === 0 &&
  !event.ctrlKey &&
  !event.metaKey &&
  !event.shiftKey &&
  !event.altKey;

export const isUnreadAction = (form: HTMLFormElement): boolean =>
  new URL(form.action).pathname.endsWith("/unread");

export const storage = (): Storage | undefined => {
  try {
    const store = window.localStorage;
    const probe = "cf_storage_probe";
    store.setItem(probe, probe);
    store.removeItem(probe);
    return store;
  } catch {
    return undefined;
  }
};

export const suppressPreview = (control: Element | null | undefined): void => {
  if (!(control instanceof HTMLElement)) return;

  control.dataset.noPreview = "";
  control.addEventListener(
    "pointerleave",
    () => {
      delete control.dataset.noPreview;
    },
    { once: true },
  );
};
