//! The paper track shares the research window's stage and close controls.
//! Reading a record or switching pages never grants permission to run it.
use std::{path::Path, sync::Arc};

use super::*;
use crate::{
    autonomy::Status,
    scholar::{Job, Snapshot},
    workspace::{EDITOR_FONT, Manuscript},
};

#[derive(Clone, Copy, Default, PartialEq)]
enum Page {
    #[default]
    Progress,
    Literature,
    Evidence,
    Experiments,
    Paper,
}

#[derive(Default)]
pub(super) struct PaperStudy {
    saved: Option<Arc<Snapshot>>,
    error: Option<String>,
    page: Page,
    pub(super) verified: bool,
}

impl PaperStudy {
    pub(super) fn open(folder: &Path, question: &str) -> Self {
        match Snapshot::open(folder, question) {
            Ok(saved) => Self {
                saved: saved.map(Arc::new),
                ..Self::default()
            },
            Err(error) => Self {
                error: Some(format!("{error:#}")),
                ..Self::default()
            },
        }
    }

    pub(super) fn has_record(&self) -> bool {
        self.saved.is_some() || self.error.is_some()
    }

    pub(super) fn page_id(&self) -> &'static str {
        match self.page {
            Page::Progress => "paper-progress",
            Page::Literature => "paper-literature",
            Page::Evidence => "paper-evidence",
            Page::Experiments => "paper-experiments",
            Page::Paper => "paper-manuscript",
        }
    }
}

impl ResearchWindow {
    fn paper_job(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() || self.track != Track::Scholar {
            return;
        }
        let Some(active) = &mut self.active else {
            return;
        };
        let Some(tool) = active.tool.clone() else {
            return;
        };
        let folder = active.folder.clone();
        let question = active.study.question.clone();
        let previous = active.paper.saved.clone();
        active.paper.verified = false;
        let label = match job {
            Job::Start => "논문 연구 시작 중…",
            Job::Step => "논문 연구 진행 중…",
            Job::Verify => "오프라인 재검산 중…",
        };
        self.run_stage(
            label,
            job == Job::Verify,
            window,
            cx,
            move || {
                match job.execute(&tool, &folder, &question, previous.as_deref()) {
                    Ok(saved) => Ok(saved),
                    // A failed request can still consume budget. Never retry it automatically.
                    Err(error) => Err((format!("{error:#}"), PaperStudy::open(&folder, &question))),
                }
            },
            move |this, result, advancing, window, cx| {
                let Some(active) = &mut this.active else {
                    return;
                };
                match result {
                    Ok(saved) => {
                        let next = job.next(saved.record.status);
                        active.paper.saved = Some(Arc::new(saved));
                        active.paper.verified = job == Job::Verify;
                        if advancing && let Some(next) = next {
                            this.paper_job(next, window, cx);
                        }
                    }
                    Err((message, saved)) => {
                        active.paper = saved;
                        this.error = Some(message);
                    }
                }
            },
        );
    }

    fn edit_paper(&mut self, cx: &mut Context<Self>) {
        let Some(active) = &self.active else { return };
        let Some(text) = active
            .paper
            .saved
            .as_ref()
            .and_then(|saved| saved.editable_paper(active.paper.verified))
        else {
            return;
        };
        // Use precisely the text that passed verification, without rereading a
        // potentially changed file or touching any open editor.
        let manuscript = Manuscript::ScholarDraft(text.replace("\r\n", "\n"));
        if let Err(error) = crate::open_manuscript(manuscript, self.tokens, cx) {
            self.error = Some(format!("편집 창을 열지 못했습니다. {error:#}"));
            cx.notify();
        }
    }

    pub(super) fn paper_controls(&self, active: &OpenStudy, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        let view = &active.paper;
        let record = view.saved.as_ref().map(|s| &s.record);
        let disabled = self.busy.is_some()
            || active
                .tool
                .as_ref()
                .is_none_or(|t| t.scholar_sha256.is_none());
        let advancing = matches!(
            self.execution,
            Some(Execution::Advancing | Execution::Pausing | Execution::Closing)
        );
        let mut controls = t.panel().flex_none().p_4().flex().flex_col().gap_3();
        if let Some(record) = record {
            let status = match record.status {
                Status::Running if advancing => "진행 중",
                Status::Running => "일시정지",
                Status::Completed => "완료",
                Status::Inconclusive => "판단 유보",
                Status::BudgetExhausted => "예산 소진",
            };
            controls = controls
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(status))
                        .child(hint(
                            t,
                            format!(
                                "Codex  {} / {}회",
                                record.codex_requests, record.max_requests
                            ),
                        )),
                )
                .child(div().w_full().h(px(6.)).rounded_full().bg(t.field).child(
                    div().h_full().rounded_full().bg(t.accent).w(gpui::relative(
                        record.codex_requests as f32 / record.max_requests as f32,
                    )),
                ))
                .children(
                    record
                        .search_requests
                        .map(|n| hint(t, format!("공개 문헌 검색 시도  ·  {n} / 2회"))),
                )
                .child(div().text_color(t.accent).child(record.phase.clone()))
                .child(hint(
                    t,
                    format!(
                        "저장된 단계 {}개  ·  공개 문헌 {}건",
                        record.steps.len(),
                        record.sources.len()
                    ),
                ));
        }
        if view.error.is_some() {
            controls = controls.child(
                "논문 연구 기록을 확인하고 새로고침하세요. 다른 탭의 분석은 계속 볼 수 있습니다.",
            );
        } else if advancing {
            controls = controls.child(self.pause_button(cx))
                .child(hint(t, "현재 단계를 마치고 저장한 뒤 멈춥니다. 이미 시작한 요청은 사용량에 포함될 수 있습니다."));
        } else if record.is_none_or(|r| r.status == Status::Running) {
            let (label, job) = if record.is_some() {
                ("Codex·검색 허용 후 재개", Job::Step)
            } else {
                ("Codex·검색 허용 후 시작", Job::Start)
            };
            controls = controls
                .child(div().font_weight(FontWeight::SEMIBOLD).child("이번 실행의 전송 범위"))
                .child(hint(t, "OpenAlex와 Crossref에는 도출한 검색어만 보냅니다. 로그인한 Codex에는 질문, 수집한 공개 문헌과 이번 연구의 설계·코드·결과·초안·검토 의견을 보냅니다."))
                .child(hint(t, "Codex는 최대 10회까지 계정 사용량을 씁니다. 문헌 검색은 최대 2번 시도하며 매번 검색어 1~3개를 두 곳에 보냅니다. 기존 원고와 CSV는 첨부하지 않습니다. 민감한 질문은 보내지 마세요."))
                .child(self.button("allow-scholar",label,ButtonVariant::Primary).disabled(disabled)
                    .on_click(cx.listener(move |this,_,window,cx| this.paper_job(job,window,cx))));
        } else {
            controls = controls
                .child(
                    self.button("replay-scholar", "오프라인 재검산", ButtonVariant::Outline)
                        .disabled(disabled)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.paper_job(Job::Verify, window, cx)
                        })),
                )
                .child(
                    hint(
                        t,
                        if view.verified {
                            "기록과 재검산 일치"
                        } else {
                            "모델 호출이나 문헌 검색 없이 확인합니다."
                        },
                    )
                    .when(view.verified, |h| h.text_color(t.accent)),
                );
        }
        if view
            .saved
            .as_ref()
            .is_some_and(|s| s.editable_paper(view.verified).is_some())
        {
            controls = controls
                .child(
                    self.button("edit-paper", "새 편집 창에서 열기", ButtonVariant::Primary)
                        .on_click(cx.listener(|this, _, _, cx| this.edit_paper(cx))),
                )
                .child(hint(
                    t,
                    "검산된 초안을 새 Markdown 원고로 엽니다. 편집본은 새 이름으로 저장하세요.",
                ));
        }
        if record.is_some() {
            controls = controls.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .pt_2()
                    .border_t_1()
                    .border_color(t.border)
                    .children(
                        [
                            ("stage-log", "진행 기록", Page::Progress),
                            ("sources", "선행 문헌", Page::Literature),
                            ("design", "근거와 검토", Page::Evidence),
                            ("programs", "실험 코드와 결과", Page::Experiments),
                            ("article", "논문과 참고문헌", Page::Paper),
                        ]
                        .into_iter()
                        .map(|(id, label, page)| {
                            let selected = view.page == page;
                            self.button(id, label, ButtonVariant::Ghost)
                                .disabled(false)
                                .current(selected)
                                .justify_start()
                                .when(selected, |b| {
                                    b.bg(self.palette().highlight).text_color(t.accent)
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(active) = &mut this.active {
                                        active.paper.page = page;
                                        cx.notify();
                                    }
                                }))
                        }),
                    ),
            );
        }
        controls.child(
            div()
                .pt_3()
                .border_t_1()
                .border_color(t.border)
                .child(self.tool_choice(cx)),
        )
    }
}

impl ResearchWindow {
    pub(super) fn paper_results(&self, active: &OpenStudy, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        let view = &active.paper;
        let mut content = div()
            .flex()
            .flex_col()
            .gap_3()
            .flex_none()
            .child(self.study_header(active));
        if let Some(error) = &view.error {
            return content.child(
                card(t, "기록을 읽을 수 없습니다")
                    .child(div().text_color(self.palette().error).child(error.clone())),
            );
        }
        let Some(saved) = &view.saved else {
            return content
                .child(card(t,"질문에서 논문 초안까지")
                    .child("기존 연구 폴더에서 문헌 조사와 실험을 별도로 진행합니다. 수치 연구와 수동 분석 기록은 유지합니다.")
                    .child(hint(t,"현재 연구 질문만 출발점으로 사용합니다. 첫 허용 이후에는 단계마다 버튼을 누를 필요가 없습니다.")))
                .child(card(t,"공개 문헌 조사")
                    .child("질문에서 검색어를 만들고 OpenAlex와 Crossref에서 출처를 찾습니다. 제목과 초록에서 확인한 근거를 검토합니다."))
                .child(card(t,"실험과 독립 검산")
                    .child("문헌 표본 분석, 수학 계산과 합성 실험을 지원합니다. 가설과 판정 기준에 맞춰 실험 코드와 독립 검산 코드를 작성합니다. Think Tank가 허용한 연산만 로컬에서 평가하고 두 결과를 대조합니다."))
                .child(card(t,"검토와 집필")
                    .child("근거와 한계를 반영해 탐색적 초안을 작성하고 검토합니다. 근거 부족이나 지원하지 않는 실험은 사유를 표시합니다. 외부 투고는 하지 않습니다."));
        };
        let record = &saved.record;
        if !record.conclusion.is_empty() {
            content = content.child(card(t, "결론과 종료 판단").child(record.conclusion.clone()));
        }
        match view.page {
            Page::Progress => {
                content =
                    content.child(card(t, "진행 기록").child(record.phase.clone()).child(hint(
                        t,
                        "최근 단계부터 표시합니다. 왼쪽에서 문헌, 근거, 코드와 원고를 확인하세요.",
                    )));
                for step in record.steps.iter().rev() {
                    content = content.child(
                        card(t, format!("#{}  ·  {}", step.index, step.stage))
                            .child(step.summary.clone()),
                    );
                }
            }
            Page::Literature => {
                let mut intro =
                    card(t, format!("선행 문헌  ·  {}건", record.sources.len())).child(hint(
                        t,
                        "공개 서지 정보와 초록에 근거합니다. 전문 확인은 출처의 링크를 이용하세요.",
                    ));
                if let Some(queries) = record.latest("query")["queries"].as_array() {
                    let terms = queries
                        .iter()
                        .filter_map(|v| v.as_str())
                        .collect::<Vec<_>>();
                    intro = intro.child(format!("검색어  ·  {}", terms.join("  /  ")));
                }
                content = content.child(intro);
                for (i, source) in record.sources.iter().enumerate() {
                    let year = source
                        .year
                        .map(|y| y.to_string())
                        .unwrap_or_else(|| "연도 미상".to_owned());
                    let link = source.url.clone();
                    let details = [
                        source.authors.join(", "),
                        source.venue.clone(),
                        source.provider.clone(),
                    ]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("  ·  ");
                    let copy = ButtonVariant::Outline
                        .apply(Button::new(("copy-source", i)), self.palette())
                        .accessibility_label(format!("{} 문헌 링크 복사", source.id))
                        .flex_none()
                        .child("링크 복사")
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(link.clone()))
                        }));
                    content = content.child(
                        card(t, format!("{}  ·  {year}  ·  {}", source.id, source.title))
                            .when(!details.is_empty(), |c| c.child(hint(t, details)))
                            .child(if source.abstract_text.is_empty() {
                                "초록 미제공".to_owned()
                            } else {
                                source.abstract_text.clone()
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id(("source-url", i))
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_x_scroll()
                                            .text_xs()
                                            .text_color(t.accent)
                                            .child(source.url.clone()),
                                    )
                                    .child(copy),
                            ),
                    );
                }
            }
            Page::Evidence => {
                let design = record.latest("design");
                let mut plan = card(t, "가설과 실험 설계");
                if !design.is_object() {
                    plan = plan.child(hint(
                        t,
                        "저장된 실험 설계가 없습니다. 진행 기록에서 조사 상태를 확인하세요.",
                    ));
                }
                for (key, label) in [
                    ("kind", "실험 유형"),
                    ("hypothesis", "가설"),
                    ("alternative", "경쟁 가설"),
                    ("method", "방법"),
                    ("decision_rule", "판정 기준"),
                    ("limitations", "한계"),
                ] {
                    if let Some(text) = design[key].as_str() {
                        plan = plan.child(hint(t, label)).child(text.to_owned());
                    }
                }
                content = content.child(plan);
                if let Some(items) = design["evidence"].as_array() {
                    for item in items {
                        let id = item["source_id"].as_str().unwrap_or_default();
                        let field = match item["field"].as_str() {
                            Some("title") => "제목",
                            Some("abstract") => "초록",
                            _ => "출처",
                        };
                        content = content.child(
                            card(t, format!("{id}  ·  {field} 근거"))
                                .child(item["quote"].as_str().unwrap_or_default().to_owned())
                                .child(hint(
                                    t,
                                    item["relevance"].as_str().unwrap_or_default().to_owned(),
                                )),
                        );
                    }
                }
                let mut review = card(t, "검토와 교정");
                let assessment = record.latest("review");
                if !assessment.is_object() {
                    review = review.child(hint(t, "저장된 검토가 없습니다."));
                }
                for (key, label) in [
                    ("verdict", "판정"),
                    ("critique", "검토 의견"),
                    ("changes", "수정 사항"),
                ] {
                    if let Some(value) = assessment[key].as_str() {
                        review = review.child(hint(t, label)).child(value.to_owned());
                    }
                }
                content = content.child(review);
            }
            Page::Experiments => {
                content = content.child(hint(t,"평가는 Think Tank의 제한된 환경에서 이루어집니다. 앱은 코드를 읽기 전용으로 표시합니다."));
                for step in record
                    .steps
                    .iter()
                    .filter(|s| s.key.as_deref() == Some("check"))
                    .rev()
                {
                    let check = &step.response;
                    let verdict = if check["passed"] == true {
                        "대조 일치"
                    } else {
                        "대조 실패"
                    };
                    let mut panel = card(t, format!("#{}  ·  {verdict}", step.index))
                        .child(step.summary.clone());
                    if let Some(metrics) = record.latest("design")["metrics"].as_array() {
                        for metric in metrics {
                            if let Some(key) = metric["key"].as_str() {
                                let label = metric["label"].as_str().unwrap_or(key);
                                let unit = metric["unit"].as_str().unwrap_or_default();
                                let observed = |method: &str| {
                                    check["values"][method][key]
                                        .as_number()
                                        .map(|v| v.to_string())
                                        .unwrap_or_else(|| "—".into())
                                };
                                panel = panel.child(
                                    div().border_t_1().border_color(t.border).pt_2().child(
                                        format!(
                                            "{label}  {unit}  ·  실험 {}  /  독립 검산 {}",
                                            observed("experiment"),
                                            observed("replicate")
                                        ),
                                    ),
                                );
                            }
                        }
                    }
                    content = content.child(panel);
                }
                for (key, name, title, file) in [
                    (
                        "experiment",
                        "experiment.py",
                        "실험 코드",
                        &saved.experiment,
                    ),
                    (
                        "replicate",
                        "replicate.py",
                        "독립 검산 코드",
                        &saved.replicate,
                    ),
                ] {
                    let latest = record.latest(key);
                    let text = file.as_deref().or_else(|| latest["code"].as_str());
                    let mut panel = artifact(t, name, title, text);
                    if file.is_none() && text.is_some() {
                        panel = panel.child(hint(t, "단계 기록에서 읽은 미확정 코드입니다."));
                    }
                    content = content.child(panel);
                }
                content = content.child(artifact(
                    t,
                    "results.json",
                    "대조 기록",
                    saved.results.as_deref(),
                ));
            }
            Page::Paper => {
                let ready = saved.editable_paper(view.verified).is_some();
                let notice = if ready {
                    "오프라인 재검산을 통과한 탐색적 초안입니다. 새 편집 창에서 수정하세요. 원본을 바꾸면 검산에 실패할 수 있습니다."
                } else if record.status == Status::Completed {
                    "미검산 초안입니다. 오프라인 재검산이 일치해야 별도 원고로 열 수 있습니다."
                } else {
                    "완료된 논문 연구가 아닙니다. 중간 자료는 검토용으로만 표시합니다."
                };
                let mut paper = card(t, "논문 초안  ·  paper.md").child(hint(t, notice));
                if let Some(text) = &saved.paper {
                    paper = paper.child(
                        div()
                            .id("draft-text")
                            .overflow_x_scroll()
                            .child(text.clone()),
                    );
                } else if let Some(draft) = record.latest("draft").as_object() {
                    paper = paper.child(hint(
                        t,
                        "검토 전 원고의 일부입니다. 지표와 인용은 교정 후 확정됩니다.",
                    ));
                    for section in [
                        "title",
                        "abstract",
                        "introduction",
                        "methods",
                        "results",
                        "discussion",
                        "limitations",
                        "conclusion",
                    ] {
                        if let Some(value) = draft.get(section).and_then(|v| v.as_str()) {
                            paper = paper.child(hint(t, section)).child(value.to_owned());
                        }
                    }
                } else {
                    paper = paper.child("저장된 초안이 없습니다.");
                }
                content = content.child(paper).child(artifact(
                    t,
                    "references.bib",
                    "참고문헌",
                    saved.references.as_deref(),
                ));
            }
        }
        content
    }
}

fn card(tokens: Tokens, title: impl Into<gpui::SharedString>) -> Div {
    tokens
        .panel()
        .p_4()
        .flex_none()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.accent)
                .child(title.into()),
        )
}

fn artifact(t: Tokens, name: &'static str, title: &str, text: Option<&str>) -> Div {
    let panel = card(t, format!("{title}  ·  {name}"));
    match text {
        Some(text) => panel.child(
            div()
                .id(name)
                .font_family(EDITOR_FONT)
                .text_xs()
                .whitespace_nowrap()
                .overflow_x_scroll()
                .child(text.to_owned()),
        ),
        None => panel.child(hint(t, "저장된 파일이 없습니다.")),
    }
}
