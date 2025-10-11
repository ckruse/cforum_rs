import { flagFormSelector } from "./selectors";

const FIELDS = [
  { reason: "duplicate", name: "duplicate_url" },
  { reason: "custom", name: "custom_reason" },
] as const;

export const setupFlagForm = (): void => {
  const form = document.querySelector<HTMLFormElement>(flagFormSelector);
  if (!form) return;

  const update = (): void => {
    const chosen = new FormData(form).get("reason");

    for (const { reason, name } of FIELDS) {
      const field = form.querySelector<HTMLInputElement | HTMLTextAreaElement>(`[name="${name}"]`);
      const group = field?.closest<HTMLElement>(".cf-cgroup");
      if (!field || !group) continue;

      group.hidden = chosen !== reason;
      field.required = chosen === reason;
    }
  };

  form.addEventListener("change", update);
  update();
};
