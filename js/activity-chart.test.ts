// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";

const renderActivityChart = vi.fn();
const renderHoursChart = vi.fn();
vi.mock("./activity-chart-render", () => ({ renderActivityChart, renderHoursChart }));

import { readSeries, setupActivityChart } from "./activity-chart";

const figure = `
  <figure class="cf-activity-chart">
    <figcaption>Neue Beiträge pro Monat</figcaption>
    <div class="chart" hidden></div>
    <table>
      <thead><tr><th>Monat</th><th class="numeric">neue Beiträge</th></tr></thead>
      <tbody>
        <tr><th><time datetime="2023-12">Dezember 2023</time></th><td class="numeric" data-value="0">0</td></tr>
        <tr><th><time datetime="2024-01">Januar 2024</time></th><td class="numeric" data-value="1234">1.234</td></tr>
      </tbody>
    </table>
  </figure>`;

beforeEach(() => {
  renderActivityChart.mockReset();
  renderHoursChart.mockReset();
  document.body.innerHTML = figure;
});

describe("activity chart", () => {
  it("reads months as UTC timestamps with their raw counts", () => {
    expect(readSeries(document.querySelector("table") as HTMLTableElement)).toEqual([
      {
        name: "neue Beiträge",
        points: [
          [Date.UTC(2023, 11), 0],
          [Date.UTC(2024, 0), 1234],
        ],
      },
    ]);
  });

  it("shows the chart and folds the table into a details element", async () => {
    await setupActivityChart();

    expect(renderActivityChart).toHaveBeenCalledOnce();
    expect(document.querySelector<HTMLElement>(".chart")?.hidden).toBe(false);
    expect(document.querySelector("details.cf-activity-numbers > table")).not.toBeNull();
  });
});

describe("hours chart", () => {
  it("renders the hours as a column chart and folds the table", async () => {
    document.body.innerHTML = `
      <figure class="cf-activity-chart cf-hours-chart">
        <figcaption>Die meisten Beiträge entstanden zwischen 16 und 17 Uhr.</figcaption>
        <div class="chart" hidden></div>
        <table>
          <thead><tr><th>Uhrzeit</th><th class="numeric">Beiträge</th></tr></thead>
          <tbody>
            <tr><th data-hour="0">0 bis 1 Uhr</th><td class="numeric" data-value="25">25</td></tr>
            <tr><th data-hour="1">1 bis 2 Uhr</th><td class="numeric" data-value="1234">1.234</td></tr>
          </tbody>
        </table>
      </figure>`;

    await setupActivityChart();

    expect(renderActivityChart).not.toHaveBeenCalled();
    expect(renderHoursChart).toHaveBeenCalledWith(document.querySelector(".chart"), [
      { hour: 0, label: "0 bis 1 Uhr", value: 25 },
      { hour: 1, label: "1 bis 2 Uhr", value: 1234 },
    ]);
    expect(document.querySelector("details.cf-activity-numbers > table")).not.toBeNull();
  });
});
