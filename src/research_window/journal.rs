//! Native author controls. A local check never implies consent to transmit a draft.
use super::*;
use crate::journal::{Action as Job, execute};

fn stage_name(stage: &str) -> &'static str {
    match stage {
        "sensor-run" => "고정된 관측망과 시작 시각별 오차 계산",
        "sensor-paper" => "측정 결과를 2단 원고와 연결",
        "sensor-pdf" => "익명 2단 PDF 조판",
        "register" => "검증 기준 고정 완료 · 측정 계획 등록",
        "plan-revision" => "비교 기준과 기존에 확인한 결과 기록",
        "reanalyze" => "새 비교와 민감도 분석",
        "references" => "논문과 자료의 출처 확인",
        "redraft" => "재분석 결과로 새 원고 작성",
        "scrutinize" => "새 원고 심사와 근거 대조",
        "amend" => "심사 지적을 반영해 수정",
        "referee" | "rereview" | "postcheck" | "evidence-review" => {
            "이전 판정과 지적을 가린 전체 재심"
        }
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

fn test_label(status: &str) -> &'static str {
    match status {
        "met" => "충족",
        "failed" => "미충족",
        "untested" => "판정 보류",
        _ => "해당 없음",
    }
}

fn verdict_label(verdict: &str) -> &'static str {
    match verdict {
        "accept" => "필수 수정 없음",
        "minor_revision" => "소폭 수정",
        "major_revision" => "대폭 수정",
        "reject" => "게재 부적합",
        _ => "기록 확인 필요",
    }
}

// Hide an inline numbered list only if the structured issues are available too.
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
            Job::Plan("venues", _) => "학술지별 비용과 분야별 지표를 대조하는 중",
            Job::Plan("sensor-run" | "sensor-check", _) => "센서별 기록 재계산과 독립 검산 중",
            Job::Plan("sensor-prepare", _) => "저자 확인용 단일 PDF와 학술지 입력표 준비 중",
            Job::Plan("target", _) => "검색 결과와 문헌의 추가 근거를 대조하는 중",
            Job::Plan("prepare", _) => "저자 확인용 원고와 그래픽 초록, 커버레터를 조판하는 중",
            Job::Plan("paired-check", _) => "같은 표본에서 가중치와 손실을 대조하는 중",
            Job::Plan("plan-validation", _) => "자료원과 관측 기간, 지표와 비교 기준을 고정하는 중",
            Job::Plan("refine", _) => {
                "비교 대상별 순위와 조건별 예측 방향을 사례에서 다시 계산하는 중"
            }
            Job::Plan("baseline", _) => "이전 원고의 보충자료를 원자료에서 다시 계산하는 중",
            Job::Plan(
                "run" | "replay" | "followup" | "replay-followup" | "reanalyze" | "replay-revision",
                _,
            ) => "등록한 자료와 분석 방법으로 계산 중",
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
            .child(pick(
                "journal-venues",
                "학술지 비용과 연구 분야 비교",
                "venues",
            ))
            .child(pick(
                "journal-paired",
                "로컬 CSV에서 두 방법 비교",
                "paired-check",
            ))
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
                "원고 대조 또는 CSV 비교 설정 JSON을 선택하세요. 두 검사 모두 로컬에서 실행합니다.",
            ));
        };
        if state.kind == "venues" {
            if state.details.get("selected").and_then(|v| v.as_str()) == Some("") {
                panel = panel.child(hint(
                    t,
                    "비교한 뒤 설정 파일의 selected에 ISSN, query에 공개 검색어를 입력하세요.",
                ));
            }
            panel = panel.child(pick(
                "journal-query-destination",
                "학술지 공개 검색어 확인",
                "queries",
            ));
            if let (Some(plan), Some(token), Some(url)) =
                (&state.search_plan, &state.token, &state.preview)
            {
                panel = panel.child(hint(t, url.clone())).child(job(
                    "journal-search-venue",
                    "이 ISSN과 검색어로 Crossref 검색",
                    Job::Search(plan.clone(), token.clone()),
                ));
            }
            if !crate::journal::has_project(&active.folder) {
                panel = panel
                    .child(pick(
                        "journal-venue-refine",
                        "기존 심사본에서 수정 시작",
                        "refine",
                    ))
                    .child(pick("journal-venue-register", "연구 계획 등록", "register"));
            }
            return panel.child(hint(t,"검색은 학술지 식별자와 공개 주제어만 보냅니다. 연구 기록 대조로 원고에 돌아갑니다."));
        }
        if state.kind == "paired" {
            return panel.child(hint(
                t,
                "계정 사용 없이 로컬 집계만 표시했습니다. 기록 대조로 원고에 돌아갈 수 있습니다.",
            ));
        }
        let dir = active.folder.join("journal");
        let next = state.next_stage.as_deref().unwrap_or_default();
        if state.kind == "sensors" {
            if next == "sensor-run" {
                if !dir.join("sensor-reserve.json").is_file() {
                    panel = panel.child(pick(
                        "sensor-reserve",
                        "별도 기간의 추가 비교 기준 고정",
                        "sensor-reserve",
                    ));
                }
                return panel.child(pick(
                    "sensor-run",
                    "관측값 목록으로 분석과 독립 검산",
                    "sensor-run",
                ));
            }
            panel = panel.child(pick(
                "sensor-check",
                "같은 자료에서 오차와 기록 바이트 대조",
                "sensor-check",
            ));
            if !state.current_code {
                return panel.child(hint(t, "분석 코드가 달라졌습니다. 결과를 다시 확인하세요."));
            }
            if next == "sensor-paper" {
                return panel.child(pick(
                    "sensor-paper",
                    "근거와 표를 연결해 2단 원고 만들기",
                    "sensor-paper",
                ));
            }
            if !state.pdf_verified {
                return panel.child(job(
                    "sensor-pdf",
                    "2단 원고 조판과 쪽수 확인",
                    Job::local("pdf"),
                ));
            }
            let folder = dir.clone();
            panel = panel.child(
                self.button(
                    "sensor-show",
                    "검증한 원고 폴더 열기",
                    ButtonVariant::Outline,
                )
                .on_click(
                    cx.listener(move |_, _, _, cx| cx.reveal_path(&folder.join("paper.pdf"))),
                ),
            );
            if let Some(token) = state.token.clone() {
                if state.preview.is_none() {
                    panel = panel.child(job(
                        "sensor-preview",
                        "심사 전 전송할 원고와 근거 확인",
                        Job::Preview,
                    ));
                } else {
                    panel = panel
                        .child(
                            self.button("sensor-packet", "전체 내용 열기", ButtonVariant::Outline)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(text) = this
                                        .active
                                        .as_ref()
                                        .and_then(|a| a.journal.as_ref())
                                        .and_then(|s| s.preview.as_ref())
                                    {
                                        this.open_checked_draft(Ok(text.clone()), cx);
                                    }
                                })),
                        )
                        .child(job(
                            "sensor-send",
                            "확인한 익명 원고로 Codex 심사 1회",
                            Job::Request("review".into(), token),
                        ));
                }
            }
            if state.review.is_some() && !dir.join("preparation").exists() {
                panel = panel.child(pick(
                    "sensor-prepare",
                    "저자 확인용 PDF와 투고 입력표 준비",
                    "sensor-prepare",
                ));
            }
            return panel.child(hint(t,"자료와 저자 정보는 로컬에서 관리합니다. 학술지에 제출하거나 비용을 결제하지 않습니다."));
        }
        if next == "register" {
            return panel
                .child(hint(
                    t,
                    "처음 고정한 기준 파일 옆에 측정 계획과 사례별 예측값을 두세요.",
                ))
                .child(pick(
                    "journal-locked-register",
                    "고정한 기준으로 측정 계획 등록",
                    "register",
                ));
        }
        if state.revision {
            match next {
                "plan-revision" => return panel
                    .child(hint(t,"이미 본 결과, 새로운 비교 대상과 실패 조건, 자료의 범위와 윤리상 주의점을 기록합니다."))
                    .child(pick("journal-design", "재분석 계획 고정", "plan-revision")),
                "reanalyze" => return panel
                    .child(hint(t,"파일 경로는 이 PC에서만 사용합니다. 계산이 끝난 뒤 가설과 결과를 따로 표시합니다."))
                    .child(pick("journal-reanalyze","원자료로 재분석","reanalyze")),
                "references" => return panel.child(pick("journal-references","출판 정보와 자료 출처 기록","references")),
                _ => {}
            }
            if state
                .details
                .get("can_check_grid")
                .and_then(|v| v.as_bool())
                == Some(true)
            {
                panel = panel.child(pick(
                    "journal-grid",
                    "같은 대상에서 선택 기간과 기준 재검산",
                    "additional-analysis",
                ));
            }
            if state.editable {
                if state
                    .details
                    .get("needs_new_evidence")
                    .and_then(|v| v.as_bool())
                    == Some(true)
                {
                    panel = panel.child(hint(t, "남은 지적에 새 계산이나 독립 재현 부록을 추가할 때만 교정하고 전체 원고를 다시 심사합니다. 이전 기록은 유지합니다."));
                }
                panel = panel.child(pick(
                    "journal-edit",
                    "지정 구절 교정 후 전체 심사 준비",
                    "correct",
                ));
            }
            if next == "amend" && !dir.join("additional-analysis.json").exists() {
                panel = panel.child(pick(
                    "journal-extra",
                    "지적 사항에 따른 보충 계산",
                    "additional-analysis",
                ));
            }
        }
        if next == "followup" {
            return panel
                .child(hint(
                    t,
                    "결과를 보기 전에 저장한 후속 연구 계획을 선택하세요.",
                ))
                .child(pick("journal-followup", "후속 자료로 검증", "followup"));
        }
        if next == "review"
            && state.report_view.is_none()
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
            if !state.revision
                && matches!(next, "correct" | "review")
                && !dir.join("correction.json").exists()
            {
                if state.validation.is_some()
                    && state.report_view.is_none()
                    && !dir.join("followup-plan.json").exists()
                {
                    panel = panel.child(pick(
                        "journal-reporting",
                        "비교 대상과 방향 예측 검산",
                        "refine",
                    ));
                }
                if state.report_view.is_some() {
                    panel=panel.child(hint(t,"초록 해석과 결론에 {{scope}}를 한 번씩 넣으면 자료에 맞게 비교 대상과 결과를 채웁니다."));
                }
                if !state.details.contains_key("target")
                    && active.folder.join("venue-search.json").is_file()
                {
                    panel = panel.child(pick(
                        "journal-destination",
                        "투고지와 관련 문헌 연결",
                        "target",
                    ));
                }
                panel = panel.child(pick("journal-correct", "검토 전 지정 구절 교정", "correct"));
            }
            if state.archives > 0 {
                panel = panel.child(pick(
                    "journal-check-archives",
                    "원본 파일별 해시 대조",
                    "check-archives",
                ));
            } else if next == "respond" {
                if state.validation.is_some() && state.current_code && state.errors.is_empty() {
                    panel=panel.child(hint(t,"필수 수정 사항이 남아 있습니다. 심사본을 그대로 보존하면 다음 수정은 새 연구에서 진행합니다."))
                        .child(job("journal-preserve","지적 사항과 심사 원문 보존",Job::local("export")));
                }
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
                    panel=panel.child(hint(t,if matches!(next,"review"|"scrutinize"|"referee"|"rereview"|"postcheck"|"evidence-review"){"검토에는 현재 원고와 근거를 보냅니다. 이전 평가와 수정 의견은 제외합니다."}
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
                        if state.revision {
                            panel=panel.child(hint(t,"S2_Code.zip은 표를 다시 계산합니다. 입력 명세와 파일 지문은 관측값이 없는 S3_Inputs.json에서 확인하세요."))
                                .child(hint(t,"드문 조합이 담긴 S1 집계표 및 S2 프로그램의 외부 공유 조건을 따로 확인하세요."));
                        }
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
                            if state.details.contains_key("target") {
                                if dir.join("preparation").is_dir() {
                                    panel = panel.child(hint(
                                        t,
                                        "preparation 폴더의 초안과 미확인 목록을 검토하세요.",
                                    ));
                                } else {
                                    panel = panel.child(pick(
                                        "journal-prepare",
                                        "저자 초안과 그래픽 초록 만들기",
                                        "prepare",
                                    ));
                                }
                            }
                            if state.files.contains_key("S2_Code.zip") {
                                panel = panel.child(hint(t, "S2_Code.zip의 LICENSE를 확인하세요. 심사자와 독자에게 코드를 제공하고 실행하게 할 권한이 필요합니다."));
                            }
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
        if state.refined {
            panel
        } else if state.revision {
            panel.child(pick(
                "journal-replay-revision",
                "재분석 결과 재현",
                "replay-revision",
            ))
        } else {
            panel.child(pick("journal-replay", "등록한 입력으로 재현", "replay"))
        }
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
        for line in crate::journal::venue_lines(state) {
            view = view.child(hint(t, line));
        }
        if state.kind == "venues" {
            return view;
        }
        if state.kind == "paired" {
            let mut result = t.panel().p_4().flex().flex_col().gap_2()
                .child("같은 표본에서 손실과 가중치 비교")
                .child(hint(t,"양수는 비교 방법이 기준보다 좋은 경우입니다. CSV 행이나 식별자는 저장하거나 전송하지 않습니다."));
            for note in &state.notes {
                result = result.child(note.clone());
            }
            return view.child(result);
        }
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
                    "기본 검색 {}건 · 대조 문헌 {}편 · Codex 요청 {}회",
                    state.records, state.references, state.requests
                ),
            ));
        if let Some(checks) = &state.validation {
            panel = panel
                .child(div().font_weight(FontWeight::SEMIBOLD).child("사례별 검증"))
                .child(hint(
                    t,
                    format!(
                        "방법 간 순위 역전 {}건 · 대조할 선행연구 {}편",
                        checks.reversals,
                        checks.prior_work.len()
                    ),
                ));
            if let Some(report) = &state.report_view {
                panel = panel
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("비교 범위와 구간 기준"),
                    )
                    .child(hint(t, report.scope.clone()))
                    .child(hint(t, report.levels.clone()))
                    .child(hint(
                        t,
                        "예상 부호와 실제 차이를 비교합니다. 짝이 없는 경우는 판정을 보류합니다.",
                    ));
            }
            for sample in &checks.samples {
                let role = match sample.role.as_str() {
                    "external" => "외부 자료원",
                    "temporal" => "다른 기간",
                    _ => "기존 자료",
                };
                let source = match sample.interval_source.as_str() {
                    "observed" => "공식 구간 입력",
                    "derived" => "재구성한 구간 입력",
                    _ => "구간 비교 없음",
                };
                panel = panel
                    .child(hint(
                        t,
                        format!(
                            "{} · {} · {role} · {}단위 {}건 중 대상 {}건",
                            sample.sample,
                            sample.network,
                            sample.units,
                            sample.cases,
                            sample.events
                        ),
                    ))
                    .child(hint(
                        t,
                        format!(
                            "고정 조건 역전 {} · 비용 {} · {source} {}",
                            test_label(&sample.reversal),
                            test_label(&sample.budget),
                            test_label(&sample.interval)
                        ),
                    ));
                if let Some(detail) = &state.validation_detail
                    && let Ok(lines) = detail.lines(sample)
                {
                    for line in lines {
                        panel = panel.child(hint(t, line));
                    }
                }
                if let Some(report) = &state.report_view
                    && let Ok(lines) = report.lines(&state.report_tables, sample)
                {
                    for line in lines {
                        panel = panel.child(hint(t, line));
                    }
                }
            }
            if let Some(tables) = state
                .details
                .get("exploratory")
                .and_then(|x| x["tables"].as_object())
            {
                panel = panel.child(hint(
                    t,
                    format!(
                        "사후 분석표 {}개 · 처음 정한 판정에는 포함하지 않습니다.",
                        tables.len()
                    ),
                ));
            }
            if let Some(items) = state.details.get("comparisons").and_then(|v| v.as_array()) {
                for row in items {
                    if let (Some(doi), Some(diff)) =
                        (row["doi"].as_str(), row["difference"].as_str())
                    {
                        panel = panel.child(hint(
                            t,
                            format!("{} · PDF {}쪽 · {}", doi, row["pages"], diff),
                        ));
                    }
                }
            }
        }
        if state.revision {
            if let Some(notes) = state
                .details
                .get("reuse")
                .and_then(|v| v["notes"].as_array())
            {
                for note in notes.iter().filter_map(|v| v.as_str()) {
                    panel = panel.child(hint(t, note.to_owned()));
                }
            }
            if let Some(links) = state.details.get("claim_links").and_then(|v| v.as_array()) {
                panel = panel.child(hint(
                    t,
                    "본문에 사용한 수치와 출처 · 값이 맞더라도 비교 대상과 단위를 확인하세요.",
                ));
                for link in links {
                    let table = link["table"].as_u64().unwrap_or_default();
                    let cells = link["cells"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|v| {
                            format!(
                                "{}행 {} {}",
                                v["row"],
                                v["field"].as_str().unwrap_or(""),
                                v["value"].as_str().unwrap_or("")
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(" · ");
                    panel = panel.child(hint(t, format!("표 {table} · {cells}")));
                }
                if state.pdf_verified {
                    panel=panel.child(hint(t,"검산한 표와 그림을 PDF에 연결했습니다. 투고 전 저자 책임, 자료 사용과 코드 공개 범위를 확인하세요."));
                }
            }
            if let Some(met) = state.criterion_met {
                panel = panel.child(hint(
                    t,
                    if met {
                        "계획에 기록한 관찰 조건을 충족했습니다. 원고 심사는 별도로 진행합니다."
                    } else {
                        "계획한 조건을 충족하지 않았습니다. 반례와 한계도 원고에 포함합니다."
                    },
                ));
            }
            for (key, label) in [
                ("prior_knowledge", "이미 확인한 결과"),
                ("alternative", "다른 설명"),
                ("comparison", "비교 대상"),
                ("design", "판단 기준"),
                ("limits", "해석 범위"),
                ("data_risks", "자료 이용과 연구윤리"),
            ] {
                if let Some(line) = state.details.get(key).and_then(|v| v.as_str()) {
                    panel = panel.child(hint(t, format!("{label} · {line}")));
                }
            }
            if state
                .details
                .get("baseline")
                .and_then(|v| v["identical_recorded_code"].as_bool())
                == Some(false)
            {
                panel = panel.child(hint(t,"기존 관측값은 일치했습니다. 재현에 사용한 코드와 당시 기록된 코드의 버전은 다릅니다."));
            }
        }
        if let Some(summary) = state.details.get("grid_summary").and_then(|v| v.as_str()) {
            panel = panel.child(hint(t, summary.to_string()));
            if state.exported {
                panel = panel.child(hint(t, "상세 집계 공개가 어려우면 S3 입력 명세와 원자료로 본문 표를 검산할 수 있습니다. 자료 이용 조건은 따로 확인하세요."));
            }
        }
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
            let verdict = verdict_label(review["verdict"].as_str().unwrap_or_default());
            let count = state.required.len();
            let (assessment, numbered) = review_text(review, count);
            let status = if state.revision {
                let pass = state.assessments.len();
                let changed =
                    state.details.get("article_hash") != state.details.get("reviewed_hash");
                let scope = if changed {
                    "교정 전 원고"
                } else {
                    "현재 원고"
                };
                format!("내부 심사 {pass}회 · {scope} · {verdict}")
            } else if state.accepted_as_written {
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
            if state.assessments.len() > 1 {
                for (i, prior) in state.assessments.iter().enumerate() {
                    block = block.child(hint(
                        t,
                        format!(
                            "{}차 · {} · 필수 수정 {}건",
                            i + 1,
                            verdict_label(&prior.verdict),
                            prior.required
                        ),
                    ));
                }
            }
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
                        .child(format!("검토 의견과 수정 요청 {count}건")),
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
