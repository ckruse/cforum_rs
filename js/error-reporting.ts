import type Appsignal from "@appsignal/javascript";

import { errorReportingSelector } from "./selectors";

let appsignal: Appsignal | undefined;

const ignoreErrors = [
  /^Script error\.?$/,
  /ResizeObserver loop/,
  /can't access dead object/,
  /Failed to create a WebSocket: the provided URL is invalid/,
  /Failed to fetch dynamically imported module:/,
];

const pageTags = (meta: HTMLMetaElement): Record<string, string> => {
  const tags: Record<string, string> = { path: window.location.pathname };
  const { requestId } = meta.dataset;
  const { userId } = document.body.dataset;

  if (requestId) tags.request_id = requestId;
  if (userId) tags.user_id = userId;

  return tags;
};

export const setupErrorReporting = async (): Promise<void> => {
  const meta = document.querySelector<HTMLMetaElement>(errorReportingSelector);
  if (!meta) return;

  const [{ default: Appsignal }, { plugin }] = await Promise.all([
    import("@appsignal/javascript"),
    import("@appsignal/plugin-window-events"),
  ]);

  const instance = new Appsignal({
    key: "proxy",
    uri: "/__errors",
    revision: meta.dataset.revision,
    ignoreErrors,
  });

  instance.use(plugin());
  instance.addDecorator((span) => span.setTags(pageTags(meta)));
  appsignal = instance;
};

export const report = (error: unknown): void => {
  void appsignal?.sendError(error instanceof Error ? error : new Error(String(error)));
};
