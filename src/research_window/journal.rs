//! Native author controls. A local check never implies consent to transmit a draft.
use super::*;
use crate::journal::{Action as Job, execute};

fn stage_name(stage: &str) -> &'static str {
    match stage {
        "write" => "영문 초안 작성",
        "audit" => "계산·근거 점검과 추가 분석 선택",
        "revise" => "추가 분석을 반영한 수정",
        "check" => "수정본 근거 대조",
        "polish" => "남은 지적 교정",
        "followup" => "등록한 후속 분석 실행",
        "integrate" => "후속 결과를 포함해 원고 작성",
        "review" => "이전 의견을 가린 내부 검토",
        "respond" => "검토 의견 반영",
        "resolve" => "고친 부분 대조",
        "run" => "등록한 계획으로 계산",
        "search" => "공개 문헌 검색",
        "evidence" => "논문 전문 연결",
        "correct" => "직접 교정 필요",
        "interrupted" => "중단된 요청 확인 필요",
        "inconsistent" => "검토 판정과 필수 수정 목록이 달라 확인 필요",
        _ => "완료된 기록 확인",
    }
}

// A reviewer can put the numbered list in the assessment instead of the structured field.
// Hide that suffix only when Think Tank has returned the separate items as well.
fn review_text(review: &serde_json::Value, count: usize) -> (String, bool) {
    let text = review["assessment"].as_str().unwrap_or_default();
    if count != 0 && review["required"].as_array().is_some_and(Vec::is_empty) {
        let mut summary = Vec::new();
        for line in text.lines() {
            if line
                .trim()
                .trim_end_matches(':')
                .trim()
                .eq_ignore_ascii_case("required")
            {
                return (summary.join("\n").trim_end().to_owned(), true);
            }
            summary.push(line);
        }
    }
    (text.to_owned(), false)
}

impl ResearchWindow {
    pub(super) fn run_journal(&mut self, action: Job, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let Some(active) = self.active.as_mut() else {
            return;
        };
        let Some(tool) = active.tool.clone() else {
            return;
        };
        let folder = active.folder.clone();
        active.journal = None;
        let label = match &action {
            Job::Request(..) => "확인한 내용으로 Codex를 한 번 실행하는 중",
            Job::Search(..) => "승인한 검색어로 공개 문헌을 찾는 중",
            Job::Plan("run" | "replay" | "followup" | "replay-followup", _) => {
                "등록한 자료와 분석 방법으로 계산 중"
            }
            Job::Local(s) if s == "pdf" => "검증한 원고를 조판하는 중",
            Job::Local(s) if s == "reproduce" => "보충자료의 조건으로 처음부터 계산하는 중",
            Job::Plan("reproduce", _) => "원자료에서 다시 계산해 보충자료와 대조하는 중",
            Job::Plan("author", _) => "저자용 원고와 커버레터를 로컬에서 조판하는 중",
            Job::Plan("provenance" | "check-archives", _) => {
                "공개 경로와 로컬 원본 파일의 해시를 대조하는 중"
            }
            _ => "학술지 연구 기록과 원고를 대조하는 중",
        };
        self.run_stage(
            label,
            true,
            window,
            cx,
            move || execute(&tool, &folder, action),
            |this, result, _, _, _| match result {
                Ok(record) => {
                    if let Some(active) = &mut this.active {
                        active.journal = Some(record);
                    }
                }
                Err(err) => this.error = Some(format!("{err:#}")),
            },
        );
    }

    pub(super) fn journal_controls(&self, active: &OpenStudy, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        let unavailable = active
            .tool
            .as_ref()
            .is_none_or(|t| t.journal_sha256.is_none());
        let disabled = self.busy.is_some() || unavailable;
        let job = |id: &'static str, label: &'static str, action: Job| {
            self.button(id, label, ButtonVariant::Outline)
                .disabled(disabled)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.run_journal(action.clone(), window, cx)
                }))
        };
        let pick = |id, label, stage| {
            self.picker(id, label, Pick::Journal(stage), ButtonVariant::Outline, cx)
                .disabled(disabled)
        };
        let mut panel = t
            .panel()
            .p_4()
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.tool_choice(cx))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("국제 학술지용 원고"),
            )
            .child(job(
                "journal-verify",
                "연구 기록과 원고 대조",
                Job::local("verify"),
            ));
        if unavailable {
            return panel.child(hint(
                t,
                "학술지 모듈이 포함된 로컬 Think Tank를 선택하세요.",
            ));
        }
        let Some(state) = &active.journal else {
            return panel.child(hint(
                t,
                "현재 자료와 저장한 기록을 로컬에서 확인합니다. 계정은 사용하지 않습니다.",
            ));
        };
        let dir = active.folder.join("journal");
        let next = state.next_stage.as_deref().unwrap_or_default();
        if next == "followup" {
            return panel
                .child(hint(
                    t,
                    "결과를 보기 전에 저장한 후속 연구 계획을 선택하세요.",
                ))
                .child(pick("journal-followup", "후속 자료로 검증", "followup"));
        }
        if next == "review"
            && !dir.join("followup-plan.json").exists()
            && !dir.join("correction.json").exists()
        {
            panel = panel
                .child(hint(
                    t,
                    "별도 검증이 필요하면 독립 검토 전에 가설과 실패 조건을 먼저 등록하세요.",
                ))
                .child(pick(
                    "journal-plan-followup",
                    "후속 검증 계획 등록",
                    "plan-followup",
                ));
        }
        if dir.join("followup.json").is_file() {
            panel = panel.child(pick(
                "journal-replay-followup",
                "후속 분석 다시 계산",
                "replay-followup",
            ));
        }
        if next == "run" {
            return panel
                .child(hint(
                    t,
                    "등록에 쓴 계획과 같은 JSON을 선택하세요. 원자료는 로컬에서만 읽습니다.",
                ))
                .child(pick("journal-run", "등록한 분석 실행", "run"));
        }
        if matches!(next, "evidence" | "search") {
            if !dir.join("literature.json").exists() {
                panel = panel.child(pick("journal-query", "공개 검색어 미리 보기", "queries"));
            }
            if let (Some(plan), Some(token), Some(preview)) =
                (&state.search_plan, &state.token, &state.preview)
            {
                panel = panel.child(hint(t, preview.clone())).child(job(
                    "journal-search",
                    "이 검색어로 공개 문헌 찾기",
                    Job::Search(plan.clone(), token.clone()),
                ));
            }
            panel = panel
                .child(hint(t, "확인할 PDF와 문헌 정보가 담긴 목록을 선택하세요."))
                .child(pick("journal-evidence", "논문 전문 대조", "evidence"));
        } else {
            if state.article.starts_with("# ") {
                panel = panel.child(
                    self.button(
                        "journal-open",
                        "새 편집 창에서 원고 열기",
                        ButtonVariant::Outline,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(result) = this.active.as_ref().and_then(|a| a.journal.as_ref())
                        {
                            this.open_checked_draft(Ok(result.article.clone()), cx);
                        }
                    })),
                );
            }
            if next == "revise" && !dir.join("context.json").exists() {
                panel = panel.child(pick(
                    "journal-context",
                    "자료별 열과 전처리 설명 추가",
                    "context",
                ));
            }
            if next == "check" && !dir.join("references.json").exists() {
                panel = panel.child(pick(
                    "journal-bib",
                    "권호·쪽수와 데이터 출처 보완",
                    "references",
                ));
            }
            if matches!(next, "correct" | "review") && !dir.join("correction.json").exists() {
                panel = panel.child(pick("journal-correct", "검토 전 지정 구절 교정", "correct"));
            }
            if state.archives > 0 {
                panel = panel.child(pick(
                    "journal-check-archives",
                    "원본 파일별 해시 대조",
                    "check-archives",
                ));
            } else if next == "respond" {
                panel = panel.child(pick(
                    "journal-provenance",
                    "원자료 파일별 출처 보완",
                    "provenance",
                ));
            }
            if !state.current_code {
                panel = panel.child(hint(
                    t,
                    "분석 코드가 바뀌어 새 요청과 내보내기를 중지했습니다.",
                ));
            } else if let Some(token) = state.token.clone() {
                panel = panel.child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(stage_name(next)),
                );
                if state.preview.is_some() {
                    panel=panel.child(hint(t,if next=="review"{"검토에는 현재 원고와 근거를 보냅니다. 이전 평가와 수정 의견은 제외합니다."}
                        else{"연구 질문과 공개 근거, 분석 방법과 집계, 해당 단계의 원고와 의견이 포함될 수 있습니다."}))
                        .child(self.button("journal-input","전송할 내용 전체 열기",ButtonVariant::Outline)
                            .on_click(cx.listener(|this,_,_,cx|{
                                if let Some(text)=this.active.as_ref().and_then(|a|a.journal.as_ref()).and_then(|s|s.preview.as_ref()){
                                    this.open_checked_draft(Ok(text.clone()),cx);
                                }
                            })))
                        .child(job("journal-send","확인한 내용으로 Codex 1회 사용",Job::Request(next.to_owned(),token)));
                } else {
                    panel = panel.child(job("journal-preview", "전송 내용 확인", Job::Preview));
                }
            } else if state.next_stage.is_none() {
                if state.exported {
                    if state.kind == "oscillators" {
                        panel = panel.child(job(
                            "journal-reproduce",
                            "보충자료의 조건으로 다시 계산",
                            Job::local("reproduce"),
                        ));
                    } else {
                        panel = panel.child(pick(
                            "journal-reproduce",
                            "원자료에서 보충자료 재현",
                            "reproduce",
                        ));
                    }
                    if state.pdf_verified {
                        panel=panel.child(hint(t,"원고와 PDF 검증을 마쳤습니다. journal 폴더의 paper.pdf와 S1_File.json을 확인하세요."));
                        let folder = dir.clone();
                        panel = panel.child(
                            self.button("journal-show", "결과 폴더 열기", ButtonVariant::Outline)
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.reveal_path(&folder.join("paper.pdf"))
                                })),
                        );
                        if state.author_files_created || dir.join("submission").is_dir() {
                            panel=panel.child(hint(t,"submission 폴더의 원고와 커버레터, 원본 S1_File.json을 직접 확인하세요. 외부로 제출하지 않았습니다."));
                        } else if state.accepted_as_written || state.corrections_verified {
                            panel=panel.child(hint(t,"저자 정보는 이 PC에서만 처리합니다. author.json을 작성하고 확인한 뒤 선택하면 원고와 커버레터가 만들어집니다."))
                                .child(pick("journal-author","저자 정보로 제출본 만들기","author"));
                        }
                    } else {
                        panel = panel.child(job(
                            "journal-pdf",
                            "검증한 TeX로 PDF 만들기",
                            Job::local("pdf"),
                        ));
                    }
                } else if state.errors.is_empty() {
                    panel = panel
                        .child(hint(
                            t,
                            "결과는 저자 검토용입니다. report.md는 내부 점검 기록입니다.",
                        ))
                        .child(job(
                            "journal-export",
                            "원고와 보충 자료 내보내기",
                            Job::local("export"),
                        ));
                }
            }
            panel = panel.child(pick(
                "journal-check-texts",
                "인용한 PDF 다시 대조",
                "check-texts",
            ));
        }
        panel.child(pick("journal-replay", "등록한 입력으로 재현", "replay"))
    }

    pub(super) fn journal_results(&self, active: &OpenStudy) -> Div {
        let t = self.tokens;
        let mut view = div()
            .flex()
            .flex_col()
            .gap_3()
            .flex_none()
            .child(self.study_header(active));
        let Some(state) = &active.journal else {
            return view.child(
                t.panel()
                    .p_4()
                    .child("연구 계획을 불러왔습니다. 기록을 대조하면 분석과 원고가 표시됩니다."),
            );
        };
        let mut panel = t
            .panel()
            .p_4()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(stage_name(state.next_stage.as_deref().unwrap_or_default())),
            )
            .child(hint(
                t,
                format!(
                    "공개 검색 {}건 · 전문 대조 {}편 · Codex 요청 {}회",
                    state.records, state.references, state.requests
                ),
            ));
        for note in state.notes.iter().chain(&state.errors) {
            panel = panel.child(note.clone());
        }
        if let Some(preview) = &state.preview {
            let head: String = preview.chars().take(860).collect();
            panel = panel.child(hint(
                t,
                format!(
                    "전송 전 확인 · 전체 {}자\n{}",
                    preview.chars().count(),
                    head
                ),
            ));
        }
        view = view.child(panel);
        if let Some(review) = &state.review {
            let verdict = match review["verdict"].as_str() {
                Some("accept") => "필수 수정 없음",
                Some("minor_revision") => "소폭 수정",
                Some("major_revision") => "대폭 수정",
                Some("reject") => "게재 부적합",
                _ => "기록 확인 필요",
            };
            let count = state.required.len();
            let (assessment, numbered) = review_text(review, count);
            let status = if state.accepted_as_written {
                format!("첫 내부 검토 · {verdict}")
            } else if state.corrections_verified {
                format!("수정 {count}건 반영 확인 · 첫 내부 검토는 {verdict}")
            } else {
                format!("첫 내부 검토 · {verdict} · 추가 확인 필요")
            };
            let mut block = t
                .panel()
                .p_4()
                .flex_none()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(status));
            if state.corrections_verified {
                block = block.child(hint(
                    t,
                    "지적된 부분만 대조했습니다. 원고 전체를 다시 판정하지 않았습니다.",
                ));
            }
            if let Some(res) = &state.resolution {
                block = block.child(res["changes"].as_str().unwrap_or_default().to_owned());
                for issue in res["remaining"].as_array().into_iter().flatten() {
                    block = block.child(hint(
                        t,
                        format!(
                            "미해결 · {} · {}",
                            issue["location"].as_str().unwrap_or_default(),
                            issue["change"].as_str().unwrap_or_default()
                        ),
                    ));
                }
            }
            if count > 0 {
                block = block.child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("첫 검토 의견과 수정 요청 {count}건")),
                );
            }
            if !assessment.is_empty() {
                block = block.child(assessment);
            }
            for (i, issue) in state.required.iter().enumerate() {
                let problem = issue["problem"].as_str().unwrap_or_default();
                let detail = if numbered {
                    format!("{}. {problem}", i + 1)
                } else {
                    format!(
                        "{} · {problem}\n{}",
                        issue["location"].as_str().unwrap_or_default(),
                        issue["change"].as_str().unwrap_or_default()
                    )
                };
                block = block.child(hint(t, detail));
            }
            view = view.child(block);
        }
        if !state.author_checks.is_empty() {
            let mut checks = t.panel().p_4().flex_none().flex().flex_col().gap_2().child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("투고 전 저자 확인"),
            );
            for line in &state.author_checks {
                checks = checks.child(hint(t, line.clone()));
            }
            checks = checks.child(hint(
                t,
                "PLOS ONE은 출판 시 결과의 근거가 된 분석 코드를 제한 없이 제공하는 것을 원칙으로 합니다. 저작권자의 허락과 실제 제공 방법을 확인하세요.",
            ));
            view = view.child(checks);
        }
        let mut summary = t.panel().p_4().flex_none().flex().flex_col().gap_2();
        if let Some((_, body)) = state.article.split_once("\n\n## Abstract\n\n") {
            let title = state
                .article
                .lines()
                .next()
                .unwrap_or_default()
                .trim_start_matches("# ");
            summary = summary
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.to_owned()),
                )
                .child(body.split("\n\n").next().unwrap_or_default().to_owned());
        } else {
            summary = summary.child(state.article.clone());
        }
        view.child(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::review_text;
    use serde_json::json;

    #[test]
    fn numbered_feedback_is_shown_once_without_dropping_unparsed_reviews() {
        let raw = "Limit the inference.\n\nRequired:\n1. Clarify the sample.";
        let mut review = json!({"assessment":raw,"required":[]});
        assert_eq!(
            review_text(&review, 1),
            ("Limit the inference.".to_owned(), true)
        );
        assert_eq!(review_text(&review, 0), (raw.to_owned(), false));
        review["required"] = json!([{"problem":"Different issue."}]);
        assert_eq!(review_text(&review, 1), (raw.to_owned(), false));
    }
}
