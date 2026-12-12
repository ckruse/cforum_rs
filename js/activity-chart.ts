import type { HourCount, Series } from "./activity-chart-render";
import { report } from "./error-reporting";
import { activityChartSelector } from "./selectors";

type ChartData = { kind: "months"; series: Series[] } | { kind: "hours"; hours: HourCount[] };

export const readSeries = (table: HTMLTableElement): Series[] => {
  const series: Series[] = [...table.querySelectorAll("thead th.numeric")].map((heading) => ({
    name: heading.textContent?.trim() ?? "",
    points: [],
  }));

  for (const row of table.querySelectorAll("tbody tr")) {
    const [year, month] = (row.querySelector("time")?.getAttribute("datetime") ?? "")
      .split("-")
      .map(Number);

    if (!year || !month) {
      continue;
    }

    row.querySelectorAll<HTMLElement>("[data-value]").forEach((cell, index) => {
      const value = Number(cell.dataset.value);

      if (Number.isFinite(value)) {
        series[index]?.points.push([Date.UTC(year, month - 1), value]);
      }
    });
  }

  return series.filter(({ points }) => points.length > 0);
};

export const readHours = (table: HTMLTableElement): HourCount[] =>
  [...table.querySelectorAll("tbody tr")].flatMap((row) => {
    const heading = row.querySelector<HTMLElement>("th[data-hour]");
    const cell = row.querySelector<HTMLElement>("td[data-value]");
    const hour = Number(heading?.dataset.hour);
    const value = Number(cell?.dataset.value);

    if (!heading || !cell || !Number.isInteger(hour) || !Number.isFinite(value)) {
      return [];
    }

    return [{ hour, label: heading.textContent?.trim() ?? "", value }];
  });

const readChartData = (figure: HTMLElement, table: HTMLTableElement): ChartData | null => {
  if (figure.classList.contains("cf-hours-chart")) {
    const hours = readHours(table);
    return hours.length > 0 ? { kind: "hours", hours } : null;
  }

  const series = readSeries(table);
  return series.length > 0 ? { kind: "months", series } : null;
};

const foldTable = (table: HTMLTableElement): void => {
  const details = document.createElement("details");
  details.className = "cf-activity-numbers";

  const summary = document.createElement("summary");
  summary.textContent = "Zahlen als Tabelle";

  table.replaceWith(details);
  details.append(summary, table);
};

export const setupActivityChart = async (root: Document = document): Promise<void> => {
  const charts = [...root.querySelectorAll<HTMLElement>(activityChartSelector)].flatMap(
    (figure) => {
      const container = figure.querySelector<HTMLElement>(".chart");
      const table = figure.querySelector<HTMLTableElement>("table");

      if (!container || !table) {
        return [];
      }

      const data = readChartData(figure, table);
      return data ? [{ container, table, data }] : [];
    },
  );

  if (charts.length === 0) {
    return;
  }

  const { renderActivityChart, renderHoursChart } = await import("./activity-chart-render");

  for (const { container, table, data } of charts) {
    try {
      container.hidden = false;

      if (data.kind === "hours") {
        renderHoursChart(container, data.hours);
      } else {
        renderActivityChart(container, data.series);
      }

      foldTable(table);
    } catch (error) {
      container.hidden = true;
      container.replaceChildren();
      console.error("activity chart:", error);
      report(error);
    }
  }
};
