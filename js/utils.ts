export type Result<T> = { ok: true; value: T } | { ok: false };
export type UploadResult<T> = { ok: true; value: T } | { ok: false; error?: string };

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

export const debounce = <A extends unknown[]>(fn: (...args: A) => void, ms: number) => {
  let timer: ReturnType<typeof setTimeout> | undefined;

  const debounced = (...args: A): void => {
    clearTimeout(timer);
    timer = setTimeout(() => fn(...args), ms);
  };

  debounced.cancel = (): void => clearTimeout(timer);

  return debounced;
};
