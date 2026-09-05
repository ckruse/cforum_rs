use cf_domains::forums::MonthTotals;
use jiff::civil::date;
use pretty_assertions::assert_eq;

use super::*;

#[test]
fn totals_chart_fills_missing_months_with_zero() {
    let totals = [MonthTotals {
        year: 2026,
        month: 2,
        threads: 3,
        messages: 1234,
    }];

    let chart = totals_chart("chart-year", &totals, date(2026, 1, 1), date(2026, 3, 1)).unwrap();

    let months = chart
        .months
        .iter()
        .map(|m| (m.datetime.as_str(), m.cells.iter().map(|c| c.value).collect::<Vec<_>>()))
        .collect::<Vec<_>>();

    assert_eq!(
        vec![
            ("2026-01", vec![0, 0]),
            ("2026-02", vec![3, 1234]),
            ("2026-03", vec![0, 0])
        ],
        months
    );
    assert_eq!(
        "Threads und Beiträge pro Monat von Januar 2026 bis März 2026, höchstens 3 Threads und 1.234 Beiträge in \
         einem Monat",
        chart.description
    );
}

#[test]
fn no_data_no_chart() {
    assert!(totals_chart("chart-year", &[], date(2026, 1, 1), date(2026, 3, 1)).is_none());
}
