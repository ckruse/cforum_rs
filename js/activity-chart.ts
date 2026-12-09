import type { Series } from "./activity-chart-render";
import { report } from "./error-reporting";
import { activityChartSelector } from "./selectors";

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

      const series = readSeries(table);
      return series.length > 0 ? [{ container, table, series }] : [];
    },
  );

  if (charts.length === 0) {
    return;
  }

  const { renderActivityChart } = await import("./activity-chart-render");

  for (const { container, table, series } of charts) {
    try {
      container.hidden = false;
      renderActivityChart(container, series);
      foldTable(table);
    } catch (error) {
      container.hidden = true;
      container.replaceChildren();
      console.error("activity chart:", error);
      report(error);
    }
  }
};
