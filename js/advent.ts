import { adventCalendarSelector } from "./selectors";

const readNumbers = (key: string): number[] | null => {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(key) ?? "null");

    if (Array.isArray(value) && value.every((no) => Number.isInteger(no))) {
      return value as number[];
    }
  } catch {
    return null;
  }

  return null;
};

const writeNumbers = (key: string, numbers: number[]): void => {
  try {
    localStorage.setItem(key, JSON.stringify(numbers));
  } catch {
    return;
  }
};

const dayNo = (day: HTMLElement): number => Number(day.dataset.adventDay);

const shuffled = (numbers: number[]): number[] => {
  const pool = [...numbers];
  const result: number[] = [];

  while (pool.length > 0) {
    result.push(...pool.splice(Math.floor(Math.random() * pool.length), 1));
  }

  return result;
};

const isPermutationOf = (order: number[], numbers: number[]): boolean =>
  order.length === numbers.length &&
  new Set(order).size === order.length &&
  numbers.every((no) => order.includes(no));

export const shuffleDays = (list: HTMLElement, year: string): void => {
  const days = [...list.querySelectorAll<HTMLElement>(":scope > [data-advent-day]")];
  const numbers = days.map(dayNo);
  const key = `advent-order-${year}`;
  let order = readNumbers(key);

  if (!order || !isPermutationOf(order, numbers)) {
    order = shuffled(numbers);
    writeNumbers(key, order);
  }

  const byNo = new Map(days.map((day) => [dayNo(day), day]));
  list.append(...order.flatMap((no) => byNo.get(no) ?? []));
};

const openDay = (
  day: HTMLElement,
  body: HTMLElement,
  button: HTMLButtonElement,
  key: string,
): void => {
  body.hidden = false;
  day.classList.remove("closed");
  button.remove();

  body.tabIndex = -1;
  body.focus();

  const opened = readNumbers(key) ?? [];
  writeNumbers(key, [...opened, dayNo(day)]);
};

export const enhanceDoors = (list: HTMLElement, year: string): void => {
  const key = `advent-calendar-${year}`;
  const opened = readNumbers(key) ?? [];

  for (const day of list.querySelectorAll<HTMLElement>("[data-advent-openable]")) {
    const no = dayNo(day);
    const heading = day.querySelector("h2");
    const body = day.querySelector<HTMLElement>(".cf-advent-day-body");

    if (opened.includes(no) || !heading || !body) {
      continue;
    }

    const button = document.createElement("button");
    button.type = "button";
    button.className = "cf-advent-door";
    button.textContent = `Türchen ${no} öffnen`;
    button.setAttribute("aria-expanded", "false");
    button.setAttribute("aria-controls", body.id);
    button.addEventListener("click", () => openDay(day, body, button, key));

    heading.after(button);
    body.hidden = true;
    day.classList.add("closed");
  }
};

export const setupAdventCalendar = (): void => {
  for (const list of document.querySelectorAll<HTMLElement>(adventCalendarSelector)) {
    const year = list.dataset.year ?? "";

    shuffleDays(list, year);
    enhanceDoors(list, year);
  }
};
