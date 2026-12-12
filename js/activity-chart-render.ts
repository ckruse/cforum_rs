import Highcharts from "highcharts/esm/highcharts.js";
import "highcharts/esm/modules/accessibility.js";

type Point = [number, number];

export interface Series {
  name: string;
  points: Point[];
}

export interface HourCount {
  hour: number;
  label: string;
  value: number;
}

const pointsGerman = (n: string): string => `{${n}} {#eq ${n} 1}Datenpunkt{else}Datenpunkten{/eq}`;

Highcharts.setOptions({
  credits: { enabled: false },
  palette: { injectCSS: false },
  lang: {
    locale: "de-DE",
    decimalPoint: ",",
    thousandsSep: ".",
    accessibility: {
      defaultChartTitle: "Verlauf pro Monat",
      chartContainerLabel: "{title}. Interaktives Diagramm.",
      svgContainerLabel: "Interaktives Diagramm",
      thousandsSep: ".",
      screenReaderSection: {
        endOfChartMarker: "Ende des interaktiven Diagramms.",
      },
      chartTypes: {
        emptyChart: "Leeres Diagramm",
        lineSingle: `Liniendiagramm mit ${pointsGerman("numPoints")}.`,
        lineMultiple: "Liniendiagramm mit {numSeries} Linien.",
        columnSingle: `Säulendiagramm mit ${pointsGerman("numPoints")}.`,
        columnMultiple: "Säulendiagramm mit {numSeries} Datenreihen.",
        defaultSingle: `Diagramm mit ${pointsGerman("numPoints")}.`,
        defaultMultiple: "Diagramm mit {numSeries} Datenreihen.",
      },
      axis: {
        xAxisDescriptionSingular: "Die x-Achse zeigt {names[0]}. {ranges[0]}",
        yAxisDescriptionSingular: "Die y-Achse zeigt {names[0]}. {ranges[0]}",
        timeRangeDays: "Zeitraum: {range} Tage.",
        rangeFromTo: "Die Daten reichen von {rangeFrom} bis {rangeTo}.",
        defaultAxisNames: { categories: "Kategorien", time: "Zeit", values: "Werte" },
      },
      series: {
        summary: {
          line: `{series.name}, Linie {seriesNumber} von {chart.series.length} mit ${pointsGerman("series.points.length")}.`,
          column: `{series.name}, Säulenreihe {seriesNumber} von {chart.series.length} mit ${pointsGerman("series.points.length")}.`,
        },
        xAxisDescription: "x-Achse, {name}",
        yAxisDescription: "y-Achse, {name}",
        nullPointValue: "Kein Wert",
      },
    },
  },
});

const seriesStyles = [
  { color: "var(--primary)", dashStyle: "Solid" },
  { color: "var(--muted)", dashStyle: "ShortDash" },
] as const;

export const renderActivityChart = (container: HTMLElement, series: Series[]): Highcharts.Chart => {
  const animation = !matchMedia("(prefers-reduced-motion: reduce)").matches;

  return Highcharts.chart(container, {
    chart: {
      type: "line",
      backgroundColor: "transparent",
      animation,
      style: { fontFamily: "inherit", fontSize: "1rem" },
      spacing: [8, 4, 8, 0],
    },
    title: { text: undefined },
    legend: {
      enabled: series.length > 1,
      itemStyle: { color: "var(--foreground)", fontWeight: "normal" },
      itemHoverStyle: { color: "var(--foreground)" },
    },
    accessibility: {
      point: { dateFormat: "%B %Y" },
      keyboardNavigation: {
        focusBorder: { style: { color: "var(--focus)", lineWidth: 2, borderRadius: 3 } },
      },
    },
    xAxis: {
      type: "datetime",
      title: { text: "Monat", style: { color: "var(--muted)" } },
      lineColor: "var(--border)",
      tickColor: "var(--border)",
      labels: { style: { color: "var(--muted)" } },
      accessibility: { description: "Monat" },
    },
    yAxis: {
      title: { text: undefined },
      min: 0,
      allowDecimals: false,
      gridLineColor: "var(--border)",
      labels: { style: { color: "var(--muted)" } },
      accessibility: { description: series.map(({ name }) => name).join(", ") },
    },
    tooltip: {
      xDateFormat: "%B %Y",
      backgroundColor: "var(--background)",
      borderColor: "var(--border)",
      style: { color: "var(--foreground)" },
      followTouchMove: false,
    },
    plotOptions: {
      series: {
        animation,
        lineWidth: 2,
        marker: { enabled: false, lineColor: "var(--background)" },
        states: { hover: { lineWidthPlus: 0 } },
      },
    },
    responsive: {
      rules: [
        {
          condition: { maxWidth: 480 },
          chartOptions: { xAxis: { title: { text: undefined } } },
        },
      ],
    },
    series: series.map(({ name, points }, index) => ({
      type: "line" as const,
      name,
      data: points,
      ...seriesStyles[index % seriesStyles.length],
    })),
  });
};

export const renderHoursChart = (container: HTMLElement, hours: HourCount[]): Highcharts.Chart => {
  const animation = !matchMedia("(prefers-reduced-motion: reduce)").matches;

  return Highcharts.chart(container, {
    chart: {
      type: "column",
      backgroundColor: "transparent",
      animation,
      style: { fontFamily: "inherit", fontSize: "1rem" },
      spacing: [8, 4, 8, 0],
    },
    lang: { accessibility: { defaultChartTitle: "Beiträge nach Uhrzeit" } },
    title: { text: undefined },
    legend: { enabled: false },
    accessibility: {
      keyboardNavigation: {
        focusBorder: { style: { color: "var(--focus)", lineWidth: 2, borderRadius: 3 } },
      },
    },
    xAxis: {
      categories: hours.map(({ hour }) => String(hour)),
      title: { text: "Uhrzeit", style: { color: "var(--muted)" } },
      lineColor: "var(--border)",
      tickColor: "var(--border)",
      labels: { style: { color: "var(--muted)" } },
      accessibility: { description: "Uhrzeit" },
    },
    yAxis: {
      title: { text: undefined },
      min: 0,
      allowDecimals: false,
      gridLineColor: "var(--border)",
      labels: { style: { color: "var(--muted)" } },
      accessibility: { description: "Beiträge" },
    },
    tooltip: {
      headerFormat: "",
      pointFormat: "{point.name}: <b>{point.y}</b>",
      backgroundColor: "var(--background)",
      borderColor: "var(--border)",
      style: { color: "var(--foreground)" },
      followTouchMove: false,
    },
    plotOptions: {
      column: {
        animation,
        borderWidth: 0,
        groupPadding: 0.05,
        pointPadding: 0.05,
      },
    },
    responsive: {
      rules: [
        {
          condition: { maxWidth: 480 },
          chartOptions: { xAxis: { title: { text: undefined } } },
        },
      ],
    },
    series: [
      {
        type: "column" as const,
        name: "Beiträge",
        color: "var(--primary)",
        data: hours.map(({ label, value }) => ({ name: label, y: value })),
      },
    ],
  });
};
