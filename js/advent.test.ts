// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from "vitest";

import { enhanceDoors, shuffleDays } from "./advent";
import { sorted } from "./utils";

const calendar = (openable: number[], upcoming: number[] = []): HTMLElement => {
  const list = document.createElement("ul");

  for (const no of [...openable, ...upcoming]) {
    const day = document.createElement("li");
    day.dataset.adventDay = String(no);

    if (openable.includes(no)) {
      day.dataset.adventOpenable = "";
    }

    day.innerHTML = `<h2>${no}</h2><div class="cf-advent-day-body" id="advent-day-${no}">Inhalt ${no}</div>`;
    list.append(day);
  }

  document.body.replaceChildren(list);

  return list;
};

const order = (list: HTMLElement): number[] =>
  [...list.querySelectorAll<HTMLElement>("li")].map((day) => Number(day.dataset.adventDay));

beforeEach(() => localStorage.clear());

describe("shuffleDays", () => {
  it("keeps a stored order and replaces an invalid one", () => {
    const list = calendar([1, 2, 3]);

    localStorage.setItem("advent-order-2025", "[3,1,2]");
    shuffleDays(list, "2025");
    expect(order(list)).toEqual([3, 1, 2]);

    localStorage.setItem("advent-order-2025", "[1,1,2]");
    shuffleDays(list, "2025");
    expect(sorted(order(list), (a, b) => a - b)).toEqual([1, 2, 3]);
    expect(JSON.parse(localStorage.getItem("advent-order-2025") ?? "[]")).toEqual(order(list));
  });
});

describe("enhanceDoors", () => {
  it("turns unopened past days into doors that open and persist", () => {
    localStorage.setItem("advent-calendar-2025", "[1]");
    const list = calendar([1, 2], [3]);

    enhanceDoors(list, "2025");

    const buttons = [...list.querySelectorAll("button")];
    expect(buttons.map((button) => button.textContent)).toEqual(["Türchen 2 öffnen"]);

    const button = list.querySelector("button")!;

    const body = list.querySelector<HTMLElement>("#advent-day-2")!;
    expect(body.hidden).toBe(true);
    expect(button.getAttribute("aria-controls")).toBe("advent-day-2");

    button.click();

    expect(body.hidden).toBe(false);
    expect(document.activeElement).toBe(body);
    expect(list.querySelector("button")).toBeNull();
    expect(JSON.parse(localStorage.getItem("advent-calendar-2025") ?? "[]")).toEqual([1, 2]);
  });
});
