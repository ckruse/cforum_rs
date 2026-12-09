import { tagsCloudSelector } from "./selectors";
import { sorted } from "./utils";

type Sort = "name" | "count";

const collator = new Intl.Collator("de", { sensitivity: "base" });

export const countText = (visible: number, total: number): string =>
  visible === total ? `${total} Tags` : `${visible} von ${total} Tags`;

export const applyFilter = (items: HTMLElement[], query: string): number => {
  const needle = query.trim().toLowerCase();
  let visible = 0;

  for (const item of items) {
    const matches = (item.dataset.name ?? "").includes(needle);
    item.hidden = !matches;

    if (matches) {
      visible += 1;
    }
  }

  return visible;
};

export const sortItems = (list: HTMLElement, items: HTMLElement[], sort: Sort): void => {
  const ordered = sorted(items, (a, b) => {
    if (sort === "count") {
      const diff = Number(b.dataset.count) - Number(a.dataset.count);

      if (diff !== 0) {
        return diff;
      }
    }

    return collator.compare(a.dataset.name ?? "", b.dataset.name ?? "");
  });

  list.append(...ordered);
};

const updateUrl = (query: string, sort: Sort): void => {
  const url = new URL(window.location.href);

  if (query) {
    url.searchParams.set("q", query);
  } else {
    url.searchParams.delete("q");
  }

  if (sort === "count") {
    url.searchParams.set("sort", sort);
  } else {
    url.searchParams.delete("sort");
  }

  window.history.replaceState(null, "", url);
};

export const enhanceTagsCloud = (root: Document = document): void => {
  const list = root.querySelector<HTMLElement>(tagsCloudSelector);
  const form = root.querySelector<HTMLFormElement>("[data-tags-filter]");
  const count = root.querySelector<HTMLElement>("[data-tags-count]");
  const empty = root.querySelector<HTMLElement>("[data-tags-empty]");

  if (!list || !form || !count) {
    return;
  }

  const input = form.querySelector<HTMLInputElement>("input[name='q']");
  const submit = form.querySelector<HTMLElement>("[data-tags-submit]");
  const items = [...list.querySelectorAll<HTMLElement>(":scope > li")];
  let announce: ReturnType<typeof setTimeout> | undefined;

  if (submit) {
    submit.hidden = true;
  }

  const currentSort = (): Sort => {
    const checked = form.querySelector<HTMLInputElement>("input[name='sort']:checked");
    return checked?.value === "count" ? "count" : "name";
  };

  const filter = (): void => {
    const query = input?.value.trim() ?? "";
    const visible = applyFilter(items, query);

    if (empty) {
      empty.hidden = visible > 0;
    }

    clearTimeout(announce);
    announce = setTimeout(() => {
      count.textContent = countText(visible, items.length);
    }, 400);

    updateUrl(query, currentSort());
  };

  form.addEventListener("submit", (event) => {
    event.preventDefault();
    filter();
  });

  input?.addEventListener("input", filter);

  form.addEventListener("change", (event) => {
    if (event.target instanceof HTMLInputElement && event.target.name === "sort") {
      sortItems(list, items, currentSort());
      updateUrl(input?.value.trim() ?? "", currentSort());
    }
  });
};
