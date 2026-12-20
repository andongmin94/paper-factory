//! A shared size/value scale and an exact, size-aligned table. All judgments
//! about convergence come from the run, never from the plotted line.

use std::{collections::BTreeMap, sync::Arc};

use gpui::{
    Bounds, Div, FontWeight, Hsla, ParentElement as _, PathBuilder, Pixels, Styled as _, Window,
    canvas, div, fill, point, px, size, uniform_list,
};

use crate::{
    autonomy::Step,
    research::{Point, Run},
    ui::preset::Tokens,
    workspace::EDITOR_FONT,
};

struct Row {
    size: u64,
    observed_size: Option<u64>,
    values: [Option<f64>; 2],
}

pub struct Trend {
    rows: Arc<[Row]>,
    low: f64,
    high: f64,
}

/// Do the subtraction before converting to pixels. For opposite extreme
/// values even an f64 span can overflow.
fn fraction(value: f64, low: f64, high: f64) -> f32 {
    if low == high {
        0.5
    } else if (high - low).is_infinite() {
        ((value / 2. - low / 2.) / (high / 2. - low / 2.)) as f32
    } else {
        ((value - low) / (high - low)) as f32
    }
}

fn number(value: f64) -> String {
    if value != 0. && !(1e-5..1e10).contains(&value.abs()) {
        format!("{value:e}")
    } else {
        value.to_string()
    }
}

impl Trend {
    pub fn new(run: &Run, comparison: Option<&Run>) -> Self {
        Self::from_points(&run.points, comparison.map(|r| r.points.as_slice()))
    }

    pub fn from_points(points: &[Point], comparison: Option<&[Point]>) -> Self {
        let mut values = BTreeMap::<_, [Option<f64>; 2]>::new();
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for (column, series) in [Some(points), comparison].into_iter().enumerate() {
            if let Some(series) = series {
                for point in series {
                    low = low.min(point.value);
                    high = high.max(point.value);
                    // Keep repeated observations if a project contains them.
                    let mut key = (point.size, 0);
                    while values.entry(key).or_default()[column].is_some() {
                        key.1 += 1;
                    }
                    values.get_mut(&key).unwrap()[column] = Some(point.value);
                }
            }
        }
        let rows = values
            .into_iter()
            .map(|((size, _), values)| Row {
                size,
                observed_size: None,
                values,
            })
            .collect();
        Self { rows, low, high }
    }

    /// For one estimate per experiment the grid size may repeat or shrink.
    /// Keep observation order on the x axis and retain the actual size in the table.
    pub fn sequence(steps: &[Step]) -> Option<Self> {
        if steps.len() < 2 || steps.iter().any(|step| step.points.len() != 1) {
            return None;
        }
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        let rows = steps
            .iter()
            .map(|step| {
                let point = &step.points[0];
                low = low.min(point.value);
                high = high.max(point.value);
                Row {
                    size: step.index as u64,
                    observed_size: Some(point.size),
                    values: [Some(point.value), None],
                }
            })
            .collect();
        Some(Self { rows, low, high })
    }

    pub fn render(&self, tokens: Tokens, selected: usize, comparison: Option<usize>) -> Div {
        let rows = self.rows.clone();
        let by_step = rows[0].observed_size.is_some();
        let (min, max) = (rows[0].size, rows[rows.len() - 1].size);
        let (low, high) = (self.low, self.high);
        let x_labels = div()
            .flex()
            .justify_between()
            .child(min.to_string())
            .child(div().font_weight(FontWeight::MEDIUM).child(if by_step {
                "실험 순서"
            } else {
                "size"
            }))
            .child(max.to_string());
        let plot = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                for i in 0..=4 {
                    let y = bounds.top() + bounds.size.height * (i as f32 / 4.);
                    window.paint_quad(fill(
                        Bounds::new(point(bounds.left(), y), size(bounds.size.width, px(1.))),
                        tokens.border.opacity(0.6),
                    ));
                }
                for column in [1, 0] {
                    if column == 1 && comparison.is_none() {
                        continue;
                    }
                    let color = [tokens.accent, tokens.chart[0]][column];
                    let positions = rows.iter().filter_map(|row| {
                        let value = row.values[column]?;
                        let x = fraction((row.size - min) as f64, 0., (max - min) as f64);
                        let y = fraction(value, low, high);
                        Some(point(
                            bounds.left() + bounds.size.width * x,
                            bounds.bottom() - bounds.size.height * y,
                        ))
                    });
                    draw_series(positions, color, column == 1, window);
                }
            },
        )
        .size_full();
        let labels = div()
            .h(px(164.))
            .flex()
            .flex_col()
            .items_end()
            .justify_between()
            .child(number(high))
            .child("value")
            .child(number(low));
        let table_rows = self.rows.clone();
        let count = table_rows.len();
        let table = uniform_list("observations", count, move |range, _, _| {
            range
                .map(|index| {
                    let row = &table_rows[index];
                    let cell = |column: usize| {
                        row.values[column].map(number).unwrap_or_else(|| "—".into())
                    };
                    table_row(
                        tokens,
                        if let Some(size) = row.observed_size {
                            format!("#{}  ·  {size}", row.size)
                        } else {
                            row.size.to_string()
                        },
                        cell(0),
                        comparison.map(|_| cell(1)),
                    )
                    .font_family(EDITOR_FONT)
                })
                .collect()
        })
        .w_full()
        .h(px(29. * count.min(8) as f32));
        tokens
            .panel()
            .p_4()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(if by_step {
                        "실험별 추정값"
                    } else if count == 1 {
                        "관측값"
                    } else {
                        "수렴 추이"
                    }))
                    .child(div().text_xs().text_color(tokens.accent).child(if by_step {
                        format!("●  전체 {count}회")
                    } else {
                        format!("●  #{}", selected + 1)
                    }))
                    .children(comparison.map(|i| {
                        div()
                            .text_xs()
                            .text_color(tokens.chart[0])
                            .child(format!("■  #{}", i + 1))
                    })),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .text_color(tokens.muted)
                    .text_xs()
                    .child(labels)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .mr_2()
                            .child(div().mt(px(8.)).h(px(148.)).child(plot))
                            .child(x_labels),
                    ),
            )
            .child(
                table_row(
                    tokens,
                    if by_step { "실험  ·  size" } else { "size" }.into(),
                    if by_step {
                        "value".into()
                    } else {
                        format!("#{}  value", selected + 1)
                    },
                    comparison.map(|i| format!("#{}  value", i + 1)),
                )
                .bg(tokens.canvas)
                .font_weight(FontWeight::SEMIBOLD),
            )
            .child(table)
    }
}

fn draw_series(
    points: impl Iterator<Item = gpui::Point<Pixels>> + Clone,
    color: Hsla,
    comparison: bool,
    window: &mut Window,
) {
    let mut line = PathBuilder::stroke(px(2.));
    if comparison {
        line = line.dash_array(&[px(5.), px(4.)]);
    }
    let mut count = 0;
    for p in points.clone() {
        if count == 0 {
            line.move_to(p);
        } else {
            line.line_to(p);
        }
        count += 1;
    }
    if count > 1
        && let Ok(path) = line.build()
    {
        window.paint_path(path, color);
    }
    if count <= 128 {
        for p in points {
            let bounds = Bounds::new(p - point(px(3.), px(3.)), size(px(6.), px(6.)));
            window.paint_quad(fill(bounds, color).corner_radii(px(if comparison {
                0.
            } else {
                3.
            })));
        }
    }
}

fn table_row(tokens: Tokens, size: String, first: String, second: Option<String>) -> Div {
    div()
        .flex()
        .items_center()
        .w_full()
        .h(px(29.))
        .text_xs()
        .px_2()
        .border_b_1()
        .border_color(tokens.border.opacity(0.5))
        .child(div().flex_1().child(size))
        .child(
            div()
                .flex_1()
                .text_right()
                .text_color(tokens.accent)
                .child(first),
        )
        .children(second.map(|text| {
            div()
                .flex_1()
                .text_right()
                .text_color(tokens.chart[0])
                .child(text)
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn compares_by_size_without_interpolating_missing_data() {
        let run = |points: &[(u64, f64)]| {
            let points: Vec<_> = points
                .iter()
                .map(|(size, value)| json!({"size": size, "value": value}))
                .collect();
            serde_json::from_value::<Run>(json!({
                "id":"r", "kind":"csv", "points":points,
                "conclusion":"recorded", "next_step":"repeat"
            }))
            .unwrap()
        };
        let first = run(&[(8, 0.5), (4, 0.4)]);
        let other = run(&[(2, 0.3), (8, 0.6)]);
        let trend = Trend::new(&first, Some(&other));
        let rows: Vec<_> = trend
            .rows
            .iter()
            .map(|row| (row.size, row.values))
            .collect();
        assert_eq!(
            rows,
            [
                (2, [None, Some(0.3)]),
                (4, [Some(0.4), None]),
                (8, [Some(0.5), Some(0.6)])
            ]
        );
        assert_eq!((trend.low, trend.high), (0.3, 0.6));
    }

    #[test]
    fn orders_estimates_by_experiment_even_when_sizes_repeat() {
        let step = |index, size, value| {
            serde_json::from_value::<Step>(json!({
                "index":index, "action":"a", "observation":"o", "reason":"r", "next_step":"n",
                "points":[{"size":size, "value":value}]
            }))
            .unwrap()
        };
        let mut steps = [step(1, 8, 1.5), step(2, 8, 1.3), step(3, 4, 1.2)];
        let trend = Trend::sequence(&steps).unwrap();
        let rows: Vec<_> = trend
            .rows
            .iter()
            .map(|r| (r.size, r.observed_size.unwrap()))
            .collect();
        assert_eq!(rows, [(1, 8), (2, 8), (3, 4)]);
        assert_eq!((trend.low, trend.high), (1.2, 1.5));
        steps[1].points.clear();
        assert!(Trend::sequence(&steps).is_none());
    }

    #[test]
    fn positions_flat_series_and_extreme_finite_values() {
        assert_eq!(fraction(0.2, 0.2, 0.2), 0.5);
        assert_eq!(fraction(0., -f64::MAX, f64::MAX), 0.5);
        assert_eq!(fraction(f64::MAX, -f64::MAX, f64::MAX), 1.);
        assert_eq!(number(1.2e-110), "1.2e-110");
    }
}
