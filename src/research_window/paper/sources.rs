//! Public material stays inert. All navigation is within the loaded study.
use std::ops::Range;

use super::*;
use crate::scholar::{Dataset, FullText};

// Bound the text submitted to GPUI even when the whole article is one section.
// A quote link must land on the page that contains the complete passage.
const PAGE_BYTES: usize = 6144;
const SOURCES_PER_PAGE: usize = 5;

fn body_pages(text: &str, quote: Option<&Range<usize>>) -> Vec<Range<usize>> {
    let mut pages = Vec::new();
    let mut start = 0;
    while text.len() - start > PAGE_BYTES {
        let limit = text.floor_char_boundary(start + PAGE_BYTES);
        let tail = text.ceil_char_boundary(limit - 384);
        let mut end = text[tail..limit]
            .rmatch_indices(char::is_whitespace)
            .next()
            .map_or(limit, |(index, space)| tail + index + space.len());
        if let Some(span) = quote
            && start < span.start
            && span.start < end
            && end < span.end
        {
            end = span.start;
        }
        pages.push(start..end);
        start = end;
    }
    pages.push(start..text.len());
    pages
}

impl Dataset {
    fn preview_rows(&self) -> &[serde_json::Value] {
        &self.rows[..self.rows.len().min(5)]
    }
}

// Before body_mode, the model received at most the same-sized prefix
// of each section in a long article. Short sections left some budget unused.
fn reading_extent(body: &FullText, mode: Option<&str>, section: Option<usize>) -> String {
    let lengths: Vec<_> = body
        .sections
        .iter()
        .map(|s| s.text.chars().count())
        .collect();
    let total: usize = lengths.iter().sum();
    let stored = section.map_or(total, |i| lengths[i]);
    if mode == Some("batched") {
        return format!("저장 {stored}자  ·  묶음별 읽기");
    }
    if mode == Some("complete") {
        return format!("저장 {stored}자  ·  설계·검토 입력 전체");
    }
    if total <= 70_000 {
        return format!("저장 {stored}자  ·  이전 방식 입력 전체");
    }
    let limit = 70_000 / lengths.len();
    if section.is_some() {
        format!(
            "저장 {stored}자  ·  이전 방식 입력은 처음 {}자",
            stored.min(limit)
        )
    } else {
        let shown: usize = lengths.iter().map(|len| (*len).min(limit)).sum();
        format!("저장 {stored}자  ·  이전 방식 절별 발췌 {shown}자")
    }
}

pub(super) fn coverage(t: Tokens, record: &Record) -> Div {
    let review = &record.review_sources;
    let bodies = review
        .texts
        .iter()
        .filter(|text| !text.sections.is_empty())
        .count();
    let mut panel = card(t, "조사 범위")
        .children(review.examined.map(|count| hint(t, format!("검색에서 검토한 서지 {count}건"))))
        .child(format!("보존 문헌 {}건  ·  본문 {}건  ·  인용 기록 {}건  ·  원논문 후보 {}건",
            record.sources.len(), bodies, review.links.len(), review.candidates.len()))
        .when_some(record.scope().paper_limit(), |panel, n| {
            let batches = record.steps.iter().filter(|s| s.key.as_deref() == Some("read")).count();
            panel.child(format!("본문 최대 {n}편  ·  확보한 {bodies}편 중 {}편 읽음  ·  {batches}개 묶음 기록", record.read_count()))
                .when(record.read_count() > 0, |panel| panel.child(record.reading_breakdown()))
                .child(hint(t, batched_bodies(record.agent.name())))
        })
        .when(bodies > 0 && record.scope().paper_limit().is_none(), |panel| panel.child(hint(t, if review.complete_bodies() { whole_bodies(record.agent.name()) } else { PRIOR_EXCERPTS.into() })))
        .child(hint(t, "색인과 접근 권한에 따라 원논문을 놓칠 수 있습니다. 후보가 최초로 발표한 연구인지는 별도로 확인하세요."));
    if let Some(data) = &record.dataset {
        panel = panel.child(format!(
            "수집 데이터  ·  {}  ·  {}행 × {}열",
            data.title,
            data.row_count,
            data.columns.len()
        ));
    }
    panel.when(!review.notes.is_empty(), |p| {
        p.child(
            div()
                .id("reading-notes")
                .max_h(px(120.))
                .overflow_y_scroll()
                .children(review.notes.iter().map(|note| hint(t, note.clone()))),
        )
    })
}

pub(super) fn experiment_basis(record: &Record) -> String {
    match record.latest("design")["kind"].as_str() {
        Some("dataset") => record.dataset.as_ref().map_or_else(
            || "공개 데이터 원본을 확인할 수 없습니다".into(),
            |d| {
                format!(
                    "공개 데이터  ·  {}  ·  {}행  ·  SHA-256 {}",
                    d.title,
                    d.row_count,
                    short(&d.sha256)
                )
            },
        ),
        Some("literature") => "검색된 문헌 표본 분석".into(),
        Some("mathematical") => "수학 계산".into(),
        Some("synthetic") => "합성 실험".into(),
        Some("local") => "서버별 로컬 입력  ·  검증 손실 (loss)".into(),
        _ => "실험 입력 미확인".into(),
    }
}

fn terms(record: &Record, field: &str) -> String {
    record.latest("query")[field]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|value| value.as_str())
        .collect::<Vec<_>>()
        .join("  /  ")
}

impl ResearchWindow {
    fn page_button(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        page: Page,
        cx: &Context<Self>,
    ) -> Button {
        let label = label.into();
        ButtonVariant::Outline
            .apply(Button::new(id), self.palette())
            .accessibility_label(label.clone())
            .flex_none()
            .child(div().min_w_0().truncate().child(label))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(active) = &mut this.active {
                    active.paper.page = page;
                    cx.notify();
                }
            }))
    }

    fn link_line(&self, i: usize, label: &str, url: &str, cx: &Context<Self>) -> Div {
        let link = url.to_owned();
        let valid = url.starts_with("https://")
            && !url.chars().any(|c| c.is_whitespace() || c.is_control());
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(hint(self.tokens, label.to_owned()).flex_none())
            .child(
                div()
                    .id(("source-url", i))
                    .flex_1()
                    .min_w_0()
                    .overflow_x_scroll()
                    .text_xs()
                    .text_color(self.tokens.accent)
                    .child(link.clone()),
            )
            .when(valid, |row| {
                row.child(
                    ButtonVariant::Outline
                        .apply(Button::new(("copy-source", i)), self.palette())
                        .accessibility_label(format!("{label} 링크 복사"))
                        .flex_none()
                        .child("링크 복사")
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(link.clone()))
                        })),
                )
            })
    }

    pub(super) fn literature(
        &self,
        mut content: Div,
        record: &Record,
        page: usize,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.tokens;
        let review = &record.review_sources;
        let deep = record.scope() != Scope::Legacy;
        let mut intro = if deep {
            coverage(t, record)
        } else {
            card(t, format!("선행 문헌  ·  {}건", record.sources.len()))
                .child(hint(t, "기존 연구에서 확보한 서지 정보와 초록입니다."))
        };
        for (field, label) in [("queries", "문헌 검색어"), ("origins", "원논문 탐색어")]
        {
            let words = terms(record, field);
            if !words.is_empty() {
                intro = intro.child(format!("{label}  ·  {words}"));
            }
        }
        let large = record.scope().paper_limit().is_some();
        let (start, sources) = if large {
            let groups = record.sources.chunks(SOURCES_PER_PAGE);
            let page = page.min(groups.len().saturating_sub(1));
            if groups.len() > 1 {
                intro = intro
                    .child(hint(t, "문헌 번호를 선택해 묶음별로 탐색하세요. 각 문헌에서 읽기 요약과 인용 위치를 볼 수 있습니다."))
                    .child(div().flex().flex_wrap().gap_1().children(groups.enumerate().map(|(k, group)| {
                        let label = if group.len() == 1 {
                            group[0].id.clone()
                        } else {
                            format!("{}–{}", group[0].id, group[group.len()-1].id)
                        };
                        self.page_button(("source-group", k), label, Page::Literature(k), cx)
                            .current(k == page)
                            .when(k == page, |button| button.bg(self.palette().highlight).text_color(t.accent))
                    })));
            }
            let start = page * SOURCES_PER_PAGE;
            (
                start,
                &record.sources[start..(start + SOURCES_PER_PAGE).min(record.sources.len())],
            )
        } else {
            (0, record.sources.as_slice())
        };
        content = content.child(intro);
        if deep {
            let mut graph = card(t, "원논문 후보와 인용 방향").child(hint(
                t,
                "인용하는 문헌 → 인용된 문헌 순서입니다. 문헌 번호는 아래 목록과 같습니다.",
            ));
            let visible = |id: &str| sources.iter().any(|source| source.id == id);
            if sources.len() < record.sources.len() {
                graph = graph.child(hint(
                    t,
                    "현재 목록의 후보와 이 문헌에 연결된 인용만 표시합니다.",
                ));
            }
            for candidate in review.candidates.iter().filter(|c| visible(&c.source_id)) {
                if let Some(source) = record.source(&candidate.source_id) {
                    graph = graph
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("후보  ·  {}  ·  {}", source.id, source.title)),
                        )
                        .child(hint(t, candidate.reason.clone()));
                }
            }
            let links = review
                .links
                .iter()
                .filter(|edge| {
                    (visible(&edge.citing) || visible(&edge.cited))
                        && record.source(&edge.citing).is_some()
                        && record.source(&edge.cited).is_some()
                })
                .map(|edge| format!("{} → {}  ·  {}", edge.citing, edge.cited, edge.via))
                .collect::<Vec<_>>();
            if links.is_empty() {
                graph = graph.child("표시할 인용 관계가 없습니다.");
            } else {
                graph = graph.child(
                    div()
                        .id("citation-edges")
                        .max_h(px(144.))
                        .overflow_y_scroll()
                        .child(links.join("\n")),
                );
            }
            content = content.child(graph);
        }
        for (index, source) in sources.iter().enumerate() {
            let i = start + index;
            let year = source
                .year
                .map(|y| y.to_string())
                .unwrap_or_else(|| "연도 미상".to_owned());
            let details = [
                source.authors.join(", "),
                source.venue.clone(),
                source.provider.clone(),
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("  ·  ");
            let mut panel = card(t, format!("{}  ·  {year}  ·  {}", source.id, source.title))
                .when(!details.is_empty(), |c| c.child(hint(t, details)))
                .child(if source.abstract_text.is_empty() {
                    "초록 미제공".to_owned()
                } else {
                    source.abstract_text.clone()
                })
                .child(self.link_line(i, &source.id, &source.url, cx));
            if deep {
                if let Some((n, body)) = review
                    .texts
                    .iter()
                    .enumerate()
                    .find(|(_, body)| body.source_id == source.id && !body.sections.is_empty())
                {
                    if large {
                        if let Some(note) = record.reading_note(&source.id) {
                            panel = panel
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.accent)
                                        .child("읽기 요약"),
                                )
                                .child(note["summary"].as_str().unwrap_or_default().to_owned());
                            let quote = note["quote"].as_str().unwrap_or_default().trim();
                            if quote.is_empty() {
                                panel = panel.child(hint(t, "채택한 직접 인용 없음"));
                            } else {
                                panel = self
                                    .quote_link(panel, record, i, &source.id, quote, cx)
                                    .child(format!("“{quote}”"));
                            }
                        } else {
                            panel = panel.child(hint(t, "아직 읽기 기록이 없습니다."));
                        }
                    }
                    panel = panel
                        .child(hint(
                            t,
                            format!(
                                "{}  ·  {}  ·  {}개 절  ·  {}",
                                body.format,
                                body.license,
                                body.sections.len(),
                                reading_extent(body, review.body_mode.as_deref(), None)
                            ),
                        ))
                        .child(self.page_button(
                            ("read-source", i),
                            format!("{} 본문 읽기", source.id),
                            Page::Section(n, 0, 0),
                            cx,
                        ));
                } else {
                    panel = panel.child(hint(t, "저장된 본문이 없습니다."));
                }
            }
            content = content.child(panel);
        }
        content
    }

    pub(super) fn read_section(
        &self,
        record: &Record,
        i: usize,
        j: usize,
        offset: usize,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.tokens;
        let Some((body, section, source)) =
            record.review_sources.texts.get(i).and_then(|body| {
                Some((body, body.sections.get(j)?, record.source(&body.source_id)?))
            })
        else {
            return card(t, "본문을 찾을 수 없습니다").child("문헌과 인용에서 다시 선택하세요.");
        };
        let list_page = if record.scope().paper_limit().is_some() {
            record
                .sources
                .iter()
                .position(|s| s.id == source.id)
                .unwrap_or(0)
                / SOURCES_PER_PAGE
        } else {
            0
        };
        let quote = record.latest("design")["evidence"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| item["field"] == "full_text" && item["source_id"] == source.id)
            .chain(record.reading_note(&source.id))
            .filter_map(|item| record.passage(&source.id, item["quote"].as_str()?))
            .filter(|(work, part, _)| (*work, *part) == (i, j))
            .map(|(_, _, range)| range)
            .min_by_key(|range| range.start.abs_diff(offset));
        let pages = body_pages(&section.text, quote.as_ref());
        let page = pages.iter().position(|p| p.contains(&offset)).unwrap_or(0);
        let visible = &pages[page];
        let highlight = quote
            .filter(|r| visible.start <= r.start && r.end <= visible.end)
            .map(|range| {
                (
                    range.start - visible.start..range.end - visible.start,
                    gpui::HighlightStyle {
                        background_color: Some(t.accent.opacity(0.16)),
                        font_weight: Some(FontWeight::SEMIBOLD),
                        ..Default::default()
                    },
                )
            });
        let nav = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_2()
            .child(self.page_button("back-sources", "문헌 목록", Page::Literature(list_page), cx))
            .when(j > 0, |row| {
                row.child(self.page_button(
                    "previous-section",
                    "이전 절",
                    Page::Section(i, j - 1, 0),
                    cx,
                ))
            })
            .child(format!("{} / {}절", j + 1, body.sections.len()))
            .when(j + 1 < body.sections.len(), |row| {
                row.child(self.page_button(
                    "next-section",
                    "다음 절",
                    Page::Section(i, j + 1, 0),
                    cx,
                ))
            });
        card(t, format!("{}  ·  {}", source.id, source.title))
            .child(hint(
                t,
                format!(
                    "{}  ·  이용 조건 {}  ·  현재 절 {}",
                    body.format,
                    body.license,
                    reading_extent(body, record.review_sources.body_mode.as_deref(), Some(j))
                ),
            ))
            .child(self.link_line(0, "본문 출처", &body.url, cx))
            .children(
                body.retrieved_at
                    .as_ref()
                    .map(|date| hint(t, format!("수집 시각  ·  {date}"))),
            )
            .child(fingerprint(t, "본문 기록", &body.sha256))
            .children(
                body.download_sha256
                    .as_ref()
                    .map(|hash| fingerprint(t, "다운로드 원본", hash)),
            )
            .child(nav)
            .when(body.sections.len() > 2, |panel| {
                panel.child(
                    div()
                        .id("section-index")
                        .max_h(px(115.))
                        .overflow_y_scroll()
                        .children(body.sections.iter().enumerate().map(|(k, part)| {
                            self.page_button(
                                ("read-section", k),
                                format!("{}  ·  {}", k + 1, part.heading),
                                Page::Section(i, k, 0),
                                cx,
                            )
                            .w_full()
                            .justify_start()
                            .current(k == j)
                            .when(k == j, |b| {
                                b.bg(self.palette().highlight).text_color(t.accent)
                            })
                        })),
                )
            })
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(section.heading.clone()),
            )
            .when(pages.len() > 1, |panel| {
                panel.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .when(page > 0, |row| {
                            row.child(self.page_button(
                                "body-prev",
                                "이전 쪽",
                                Page::Section(i, j, pages[page - 1].start),
                                cx,
                            ))
                        })
                        .child(format!("이 절의 {} / {}쪽", page + 1, pages.len()))
                        .when(page + 1 < pages.len(), |row| {
                            row.child(self.page_button(
                                "body-next",
                                "다음 쪽",
                                Page::Section(i, j, pages[page + 1].start),
                                cx,
                            ))
                        }),
                )
            })
            .child(
                div().id("body-text").overflow_x_scroll().child(
                    gpui::StyledText::new(section.text[visible.clone()].to_owned())
                        .with_highlights(highlight),
                ),
            )
    }

    pub(super) fn evidence_card(
        &self,
        record: &Record,
        index: usize,
        item: &serde_json::Value,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.tokens;
        let id = item["source_id"].as_str().unwrap_or_default();
        let quote = item["quote"].as_str().unwrap_or_default();
        let field = match item["field"].as_str() {
            Some("title") => "제목",
            Some("abstract") => "초록",
            Some("full_text") => "본문",
            _ => "출처",
        };
        let mut panel = card(t, format!("{id}  ·  {field} 근거"));
        if let Some(source) = record.source(id) {
            panel = panel.child(hint(t, source.title.clone()));
        }
        if item["field"] == "full_text" {
            panel = self.quote_link(panel, record, index, id, quote, cx);
        }
        panel.child(quote.to_owned()).child(hint(
            t,
            item["relevance"].as_str().unwrap_or_default().to_owned(),
        ))
    }

    fn quote_link(
        &self,
        panel: Div,
        record: &Record,
        index: usize,
        id: &str,
        quote: &str,
        cx: &Context<Self>,
    ) -> Div {
        if let Some((i, j, range)) = record.passage(id, quote) {
            let body = &record.review_sources.texts[i];
            let section = &body.sections[j];
            panel
                .child(hint(
                    self.tokens,
                    format!(
                        "{}절  ·  {}  ·  {}번째 글자부터  ·  {}",
                        j + 1,
                        section.heading,
                        section.text[..range.start].chars().count() + 1,
                        body.license
                    ),
                ))
                .child(self.page_button(
                    ("read-evidence", index),
                    "인용한 절 읽기",
                    Page::Section(i, j, range.start),
                    cx,
                ))
        } else {
            panel.child(
                div()
                    .text_color(self.palette().error)
                    .child("저장된 해당 문헌의 본문에서 이 구절을 찾지 못했습니다."),
            )
        }
    }

    pub(super) fn dataset(&self, record: &Record, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        let mut panel = card(t, "공개 데이터셋");
        let queries = terms(record, "dataset_queries");
        if !queries.is_empty() {
            panel = panel.child(hint(t, format!("검색어  ·  {queries}")));
        }
        let Some(data) = &record.dataset else {
            return panel
                .child("수집된 데이터셋이 없습니다. 진행 기록에서 조사 결과를 확인하세요.");
        };
        panel = panel
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(data.title.clone()),
            )
            .child(format!(
                "{}  ·  {}  ·  {}행 × {}열",
                data.provider,
                data.license,
                data.row_count,
                data.columns.len()
            ))
            .child(data.description.clone())
            .child(hint(t, format!("수집 시각  ·  {}", data.retrieved_at)));
        if let Some(bytes) = data.byte_count
            && data.storage.as_deref() == Some("csv")
        {
            panel = panel
                .child(format!("scholar/dataset.csv  ·  {bytes}바이트"))
                .child(hint(t, if record.ddp_config.is_some() {
                    "DDP 학습기는 검증한 수치 표를 사용합니다. 앱은 저장된 미리보기만 표시합니다."
                } else if record.scope().python().is_some() {
                    "Think Tank가 격리 Python 실험에 CSV를 제공합니다. 이 화면에는 기록에 저장된 미리보기만 표시합니다."
                } else {
                    "Think Tank가 로컬 CSV 전체를 읽기 전용 SQLite로 분석합니다. 이 화면에는 기록에 저장된 미리보기만 표시합니다."
                }));
        }
        for (label, value) in [
            ("저자", data.authors.join(", ")),
            ("DOI", data.doi.clone()),
            ("선택된 검색어", data.matched_query.clone()),
            ("결측값", properties(&data.missing_values)),
        ] {
            if !value.is_empty() {
                panel = panel.child(hint(t, format!("{label}  ·  {value}")));
            }
        }
        panel = panel
            .child(self.link_line(0, "자료 출처", &data.url, cx))
            .child(self.link_line(1, "다운로드 출처", &data.download_url, cx))
            .child(fingerprint(t, "정규화한 행", &data.sha256));
        if let Some(hash) = &data.metadata_sha256 {
            panel = panel.child(fingerprint(t, "데이터 설명", hash));
        }
        if !data.download_sha256.is_empty() {
            panel = panel.child(fingerprint(t, "원본 CSV", &data.download_sha256));
        }
        panel = panel
            .child(hint(
                t,
                format!(
                    "앞 {}행 미리보기  ·  결측값은 —로 표시합니다. 가로로 스크롤해 열을 확인하세요.",
                    data.preview_rows().len()
                ),
            ))
            .child(preview(t, data));
        if !data.variables.is_empty() {
            panel = panel
                .child(div().font_weight(FontWeight::SEMIBOLD).child("변수 설명"))
                .child(
                    div()
                        .id("dataset-variables")
                        .max_h(px(136.))
                        .overflow_y_scroll()
                        .children(
                            data.variables
                                .iter()
                                .map(|fields| hint(t, properties(fields))),
                        ),
                );
        }
        panel
    }
}

fn fingerprint(t: Tokens, label: &'static str, hash: &str) -> gpui::Stateful<Div> {
    hint(t, format!("{label} SHA-256  ·  {hash}"))
        .id(label)
        .overflow_x_scroll()
}

fn cell_text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Null => "—".into(),
        _ => v.to_string(),
    }
}

fn properties(fields: &serde_json::Map<String, serde_json::Value>) -> String {
    fields
        .iter()
        .map(|(key, value)| format!("{key} {}", cell_text(value)))
        .collect::<Vec<_>>()
        .join("  ·  ")
}

fn preview(t: Tokens, data: &Dataset) -> gpui::Stateful<Div> {
    let row = |values: Option<&serde_json::Value>| {
        div()
            .flex()
            .text_xs()
            .border_b_1()
            .border_color(t.border)
            .when(values.is_none(), |v| {
                v.bg(t.field).font_weight(FontWeight::SEMIBOLD)
            })
            .children(data.columns.iter().map(|column| {
                let text =
                    values.map_or_else(|| column.clone(), |v| cell_text(&v[column.as_str()]));
                div()
                    .flex_none()
                    .w(px(140.))
                    .px_2()
                    .py_1()
                    .child(div().truncate().child(text))
                    .when(values.is_none(), |cell| {
                        cell.children(data.column_types.get(column).map(|ty| hint(t, ty.clone())))
                    })
            }))
    };
    div().id("data-preview").overflow_x_scroll().child(
        div()
            .w(px(140. * data.columns.len() as f32))
            .child(row(None))
            .children(data.preview_rows().iter().map(|values| row(Some(values)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn body_mode_distinguishes_complete_from_legacy_section_prefixes() -> anyhow::Result<()> {
        use crate::scholar::ReviewSources;
        let mut data = json!({"texts":[{
            "source_id":"S1","url":"","license":"CC0","format":"arXiv HTML","sha256":"test",
            "sections":[{"heading":"A","text":"가".repeat(80_000)},{"heading":"B","text":"xyz"}]
        }]});
        let old: ReviewSources = serde_json::from_value(data.clone())?;
        assert!(!old.complete_bodies());
        let body = &old.texts[0];
        assert_eq!(
            reading_extent(body, old.body_mode.as_deref(), None),
            "저장 80003자  ·  이전 방식 절별 발췌 35003자"
        );
        assert!(reading_extent(body, None, Some(0)).ends_with("처음 35000자"));
        assert!(reading_extent(body, None, Some(1)).ends_with("처음 3자"));
        assert_eq!(
            reading_extent(body, Some("batched"), None),
            "저장 80003자  ·  묶음별 읽기"
        );
        data["body_mode"] = json!("complete");
        let current: ReviewSources = serde_json::from_value(data)?;
        assert!(current.complete_bodies());
        assert_eq!(
            reading_extent(&current.texts[0], current.body_mode.as_deref(), None),
            "저장 80003자  ·  설계·검토 입력 전체"
        );
        Ok(())
    }

    #[test]
    fn paged_html_keeps_the_quote_and_limits_large_tables() -> anyhow::Result<()> {
        let quote = "측정값이 수렴했다";
        let mut text = "가".repeat(PAGE_BYTES / 3 - 1);
        text.push_str(quote);
        text.push_str(&"나".repeat(280_000 - text.chars().count()));
        let record: Record = serde_json::from_value(json!({
            "schema_version":2,"allow_data":true,"question":"q","status":"running","phase":"검토",
            "codex_requests":1,"max_requests":10,"steps":[],"conclusion":"",
            "sources":[{"id":"S1","title":"test","url":"https://example.org","abstract":""}],
            "review_sources":{"texts":[{"source_id":"S1","format":"arXiv HTML","license":"CC BY 4.0",
                "url":"https://example.org/test","sha256":"test","sections":[{"heading":"결과","text":text}]}]},
            "dataset":{"provider":"test","title":"fixture","url":"","download_url":"","doi":"","license":"CC0",
                "columns":["x"],"row_count":5000,"rows":vec![json!({"x":1}); 5000],
                "sha256":"test","description":"test","retrieved_at":"2026"}
        }))?;
        let (i, j, span) = record.passage("S1", quote).unwrap();
        let body = &record.review_sources.texts[i];
        assert_eq!(body.format, "arXiv HTML");
        let pages = body_pages(&body.sections[j].text, Some(&span));
        assert!(pages.len() > 1);
        assert!(pages.iter().all(|r| r.len() <= PAGE_BYTES && !r.is_empty()));
        assert_eq!(
            pages.iter().map(|r| &text[r.clone()]).collect::<String>(),
            text
        );
        let page = pages.iter().find(|r| r.contains(&span.start)).unwrap();
        let visible = &text[page.clone()];
        assert_eq!(
            &visible[span.start - page.start..span.end - page.start],
            quote
        );
        assert_eq!(record.dataset.unwrap().preview_rows().len(), 5);
        Ok(())
    }
}
