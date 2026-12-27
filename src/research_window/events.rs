//! Measurement studies require an explicit local analysis and a separate decision for each model call.
use super::*;
use crate::events::{Action as EventAction, execute};

impl ResearchWindow {
    pub(super) fn run_events(
        &mut self,
        action: EventAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        let Some(tool) = active.tool.clone() else {
            return;
        };
        let folder = active.folder.clone();
        let general = folder.join("study/observations.json").is_file()
            || folder.join("study/linkage.json").is_file()
            || folder.join("study/registration.json").is_file()
            || !folder.join("events/counts.json").is_file();
        let label = match action {
            EventAction::Search(_) => "공개 문헌 대조 중",
            EventAction::Revise(_) => "추가 실험으로 재작성 중",
            EventAction::Reassess(_) => "이전 판정을 가리고 재심 중",
            EventAction::Prepare(_) => "관측 단위 집계 및 검산 중",
            EventAction::Run => "집계표 분석 중",
            EventAction::Verify => "저장한 근거와 원고 대조 중",
            EventAction::Influence => "관측 단위를 하나씩 제외해 영향 계산 중",
            EventAction::Counts(_) => "원본 자료 확인 및 검산표 작성 중",
            EventAction::Register(_) => "후속 검증 조건 고정 중",
            EventAction::Linkage(_) => "관측 대상을 고정하고 기록 연결 규칙 비교 중",
            EventAction::Validate(_) => "이전 기록과 겹치는 ID 확인 및 후속 자료 분석 중",
            EventAction::PoolKeys(_) => "진입 시각을 고정하고 같은 ID의 다른 키를 포함해 분석 중",
            EventAction::Evidence(_) => "논문 전문의 제목과 쪽별 근거 대조 중",
            EventAction::CheckTexts(_) => "전문 파일과 근거 위치 검산 중",
            EventAction::Correct(_) => "수정본과 교정 문장 대조 중",
            EventAction::Author(_) => "Codex 집필 중",
            EventAction::Review(_) => "Codex 독립 심사 중",
            EventAction::Pdf(_) => "저장한 원고를 검산하고 PDF 만드는 중",
        };
        active.events = None;
        self.run_stage(
            label,
            true,
            window,
            cx,
            move || {
                let general = if let EventAction::Prepare(plan) = &action {
                    let text = std::fs::read_to_string(plan)?;
                    serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}'))?
                        .get("design")
                        .is_some()
                } else {
                    general
                };
                execute(&tool, &folder, action, general)
            },
            |this, result, _, _, _| match result {
                Ok(study) => {
                    if let Some(active) = &mut this.active {
                        active.events = Some(study);
                    }
                }
                Err(error) => this.error = Some(format!("{error:#}")),
            },
        );
    }

    pub(super) fn event_controls(&self, active: &OpenStudy, cx: &Context<Self>) -> Div {
        if crate::journal::has_project(&active.folder)
            || active
                .journal
                .as_ref()
                .is_some_and(|state| state.kind == "venues")
        {
            return self.journal_controls(active, cx);
        }
        let t = self.tokens;
        let registered = active.folder.join("study/registration.json").is_file();
        let linkage = active.folder.join("study/linkage.json").is_file();
        let general =
            registered || linkage || active.folder.join("study/observations.json").is_file();
        let disabled = self.busy.is_some()
            || active.tool.as_ref().is_none_or(|t| {
                if general {
                    t.study_sha256.is_none()
                } else {
                    t.events_sha256.is_none()
                }
            });
        let dir = active.folder.join(if general { "study" } else { "events" });
        let prepared = general || dir.join("counts.json").is_file();
        let saved = registered || linkage || dir.join("analysis.json").is_file();
        let mut panel = t.panel().p_4().flex_none().flex().flex_col().gap_3()
            .child(self.tool_choice(cx))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("관측 단위와 연구 근거"))
            .child(hint(t, "독립 집단, 전후 대응 측정, 시간순 이벤트를 지원합니다. 계획 JSON 옆의 CSV 또는 CSV.gz를 로컬에서 읽습니다."));
        if !prepared {
            panel = panel
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("국제 학술지용 원고"),
                )
                .child(hint(
                    t,
                    "연구 질문과 계획을 고정한 뒤 측정, 문헌 대조, 집필과 독립 검토를 진행합니다.",
                ))
                .child(
                    self.picker(
                        "journal-register",
                        "학술지 연구 계획 등록",
                        Pick::Journal("register"),
                        ButtonVariant::Outline,
                        cx,
                    )
                    .disabled(
                        self.busy.is_some()
                            || active
                                .tool
                                .as_ref()
                                .is_none_or(|t| t.journal_sha256.is_none()),
                    ),
                );
            panel = panel.child(self.picker("journal-validation","새 자료 수집 전 외부 검증 기준 고정",Pick::Journal("plan-validation"),ButtonVariant::Outline,cx)
                    .disabled(self.busy.is_some() || active.tool.as_ref().is_none_or(|t| t.journal_sha256.is_none())))
                .child(self.picker("sensor-plan","센서별 표본과 48비트 비교 기준 고정", Pick::Journal("sensor-plan"), ButtonVariant::Outline, cx)
                    .disabled(self.busy.is_some() || active.tool.as_ref().is_none_or(|t| t.journal_sha256.is_none())))
                .child(self.picker("journal-venues","학술지 비용과 연구 분야 비교",Pick::Journal("venues"),ButtonVariant::Outline,cx)
                    .disabled(self.busy.is_some() || active.tool.as_ref().is_none_or(|t| t.journal_sha256.is_none())))
                .child(self.picker("journal-paired","두 방법의 손실과 가중치 비교",Pick::Journal("paired-check"),ButtonVariant::Outline,cx)
                    .disabled(self.busy.is_some() || active.tool.as_ref().is_none_or(|t| t.journal_sha256.is_none())))
                .child(hint(t,"이전 논문을 재분석할 때는 새 연구 폴더에서 원자료부터 대조합니다. 기존 원고와 판정은 그대로 남습니다."))
                .child(self.picker("journal-refine","심사본의 비교 범위와 예측 검산 후 수정본 시작",Pick::Journal("refine"),ButtonVariant::Outline,cx)
                    .disabled(self.busy.is_some() || active.tool.as_ref().is_none_or(|t| t.journal_sha256.is_none())))
                .child(self.picker("journal-baseline","이전 연구 재현 후 재분석 시작",Pick::Journal("baseline"),ButtonVariant::Outline,cx)
                    .disabled(self.busy.is_some() || active.tool.as_ref().is_none_or(|t| t.journal_sha256.is_none())));
            panel = panel.child(
                self.picker(
                    "study-linkage",
                    "기존 연구의 기록 연결 규칙 비교",
                    Pick::LinkageStudy,
                    ButtonVariant::Outline,
                    cx,
                )
                .disabled(
                    disabled
                        || active
                            .tool
                            .as_ref()
                            .is_none_or(|t| t.study_sha256.is_none()),
                ),
            );
            panel = panel.child(
                self.picker(
                    "study-register",
                    "후속 검증·연결 규칙 검증 계획 고정",
                    Pick::RegisterFollowup,
                    ButtonVariant::Outline,
                    cx,
                )
                .disabled(
                    disabled
                        || active
                            .tool
                            .as_ref()
                            .is_none_or(|t| t.study_sha256.is_none()),
                ),
            );
            panel = panel.child(
                self.picker(
                    "event-plan",
                    "계획 선택 후 분석",
                    Pick::EventPlan,
                    ButtonVariant::Primary,
                    cx,
                )
                .disabled(disabled),
            );
        } else {
            panel = panel.child(
                self.button(
                    "event-check",
                    if saved {
                        "집계표와 원고 검산"
                    } else {
                        "집계표에서 분석"
                    },
                    ButtonVariant::Primary,
                )
                .disabled(disabled)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.run_events(
                        if saved {
                            EventAction::Verify
                        } else {
                            EventAction::Run
                        },
                        window,
                        cx,
                    )
                })),
            );
        }
        if let Some(study) = &active.events {
            let mode = study
                .audit
                .as_ref()
                .and_then(|a| a.validation_mode.as_deref());
            let gaps = mode == Some("opportunities");
            let holdout = gaps || matches!(mode, Some("temporal" | "external"));
            let continuation = linkage
                || study
                    .audit
                    .as_ref()
                    .is_some_and(|a| a.validation_mode.is_some());
            if study.next_stage.as_deref() == Some("validate") {
                let note = if gaps {
                    "각 표본에서 공백을 경험한 키와 분류가 바뀐 키를 다시 셉니다. 새 출처에서 같은 키에 기준 이상 공백이 있어야 합니다."
                } else if holdout {
                    "기존 모든 파일보다 늦은 관측 기간과 ID 중복을 확인합니다. 변화 방향과 기여도 기준은 이미 고정했습니다."
                } else {
                    "기존 자료와 후속 자료를 컴퓨터에서 대조합니다. 원본 ID는 따로 저장하지 않습니다."
                };
                return panel.child(hint(t, note)).child(
                    self.picker(
                        "study-validate",
                        "고정한 계획으로 검증",
                        Pick::ValidateFollowup,
                        ButtonVariant::Primary,
                        cx,
                    )
                    .disabled(disabled),
                );
            }
            if dir.join("fulltext.json").is_file()
                || (continuation
                    && study
                        .audit
                        .as_ref()
                        .is_some_and(|a| a.prior.iter().any(|p| p.pages > 0)))
            {
                panel = panel.child(
                    self.picker(
                        "study-text-check",
                        "원본 전문 다시 대조",
                        Pick::CheckTexts,
                        ButtonVariant::Outline,
                        cx,
                    )
                    .disabled(disabled),
                );
            } else if study.next_stage.as_deref() == Some("author") {
                panel = panel
                    .child(hint(
                        t,
                        "공개 전문을 연결하면 집필과 심사에 쪽수와 검증된 발췌를 포함합니다.",
                    ))
                    .child(
                        self.picker(
                            "study-texts",
                            "선행연구 전문 연결",
                            Pick::ReadTexts,
                            ButtonVariant::Outline,
                            cx,
                        )
                        .disabled(disabled),
                    );
            }
            if holdout
                && !gaps
                && study.next_stage.as_deref() == Some("revise")
                && !dir.join("pooled.json").is_file()
            {
                panel = panel.child(hint(t, "사후 탐색은 같은 ID의 진입 시각부터 다른 키도 포함합니다. 사전 검증 판정은 유지됩니다."))
                    .child(self.picker("study-pool","같은 ID의 다른 키도 포함해 탐색",Pick::PoolKeys,ButtonVariant::Outline,cx).disabled(disabled));
            }
            if !linkage
                && !holdout
                && study.audit.as_ref().is_some_and(|a| {
                    a.adapter_current == Some(true)
                        && (a.history.is_some() || (registered && a.design == "events"))
                })
            {
                if dir.join("counts.md").is_file() {
                    panel = panel.child(hint(
                        t,
                        if registered {
                            "관측 기간과 집단별 전체 전이표를 study/counts.md에서 확인하세요."
                        } else {
                            "집단 이동, 제외율과 조건별 분자·분모를 study/counts.md에서 확인하세요."
                        },
                    ));
                } else {
                    panel = panel.child(
                        self.picker(
                            "event-counts",
                            if registered {
                                "후속 계획으로 전체 전이표 만들기"
                            } else {
                                "원본 계획으로 검산표 만들기"
                            },
                            Pick::EventCounts,
                            ButtonVariant::Outline,
                            cx,
                        )
                        .disabled(disabled),
                    );
                }
            }
            panel = panel.child(
                self.button(
                    "event-draft",
                    if study.authored {
                        "원고 열기"
                    } else {
                        "분석 초안 열기"
                    },
                    ButtonVariant::Outline,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(result) = this.active.as_ref().and_then(|a| a.events.as_ref()) {
                        this.open_checked_draft(Ok(result.article.clone()), cx);
                    }
                })),
            );
            if study.authored {
                if study.typeset.is_some() {
                    panel = panel.child(hint(t, "심사본에서 0으로 반올림된 양수 비율은 PDF에서 소수 자릿수를 늘려 표시합니다. 심사 원문은 유지됩니다."));
                }
                if study.pdf_path(&active.folder).is_file() {
                    panel = panel.child(hint(t, "이 원고의 PDF가 연구 폴더에 있습니다."));
                } else {
                    panel = panel.child(
                        self.button(
                            "event-pdf",
                            "검산한 원고로 PDF 만들기",
                            ButtonVariant::Outline,
                        )
                        .disabled(disabled)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.run_events(EventAction::Pdf(None), window, cx)
                        })),
                    );
                }
            }
            if let (Some(stage), Some(token)) = (study.next_stage.as_deref(), study.token.clone()) {
                if stage == "reassess"
                    && !dir.join("correction.json").exists()
                    && !study.pdf_path(&active.folder).is_file()
                {
                    panel = panel.child(
                        self.picker(
                            "study-correct",
                            "재심 전 본문 교정",
                            Pick::CorrectText,
                            ButtonVariant::Outline,
                            cx,
                        )
                        .disabled(disabled),
                    );
                }
                if dir.join("correction.json").is_file() {
                    panel = panel.child(hint(
                        t,
                        "교정이 반영됐습니다. 원고 열기에서 재심할 문장을 확인하세요.",
                    ));
                }
                if stage == "revise"
                    && !continuation
                    && study
                        .first_review
                        .as_ref()
                        .and_then(|r| r.experiment.as_deref())
                        != Some("influence")
                    && !active.folder.join("study/influence.json").exists()
                {
                    panel = panel.child(
                        self.button(
                            "study-influence",
                            "단위별 제외 실험 추가",
                            ButtonVariant::Outline,
                        )
                        .disabled(disabled)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.run_events(EventAction::Influence, window, cx)
                        })),
                    );
                }
                let (label, action): (_, fn(String) -> EventAction) = match stage {
                    "search" => ("공개 문헌 검색 승인", EventAction::Search),
                    "author" => ("Codex 집필 1회 승인", EventAction::Author),
                    "review" => ("Codex 독립 심사 1회 승인", EventAction::Review),
                    "revise" if holdout => ("후속 검증 반영·수정 1회 승인", EventAction::Revise),
                    "revise" if linkage => ("연결 규칙 연구 집필 1회 승인", EventAction::Revise),
                    "revise" => ("Codex 재작성 1회 승인", EventAction::Revise),
                    "reassess" => ("Codex 재심 1회 승인", EventAction::Reassess),
                    _ => return panel.child(hint(t, "지원하지 않는 단계입니다.")),
                };
                let scope = match stage {
                    "search" => "오른쪽의 공개 검색어만 OpenAlex와 Crossref에 전송합니다.",
                    "revise" if linkage || holdout => {
                        "새 질문과 계산 결과, 공개 문헌 근거, 이전 수정 지적이 있으면 그 내용도 전송합니다. 원본 행과 ID는 제외합니다."
                    }
                    "revise" if continuation => {
                        "기존 원고·수정 지적과 공개 근거, 추가 계산 결과를 Codex에 한 번 보냅니다. 원본 행과 ID는 제외합니다."
                    }
                    "revise" => {
                        "새 원고와 공개 문헌 근거, 이번 심사 및 추가 계산 결과를 로그인한 Codex에 한 번 보냅니다."
                    }
                    "reassess" => {
                        "수정 원고와 공개 문헌 근거만 별도 Codex 세션에 한 번 보냅니다. 이전 판정은 제외합니다."
                    }
                    _ => {
                        "초안을 먼저 확인하세요. 질문과 공개 문헌 근거, 분석 방법, 집계가 있는 현재 원고를 Codex에 한 번 보냅니다. 원본 행, ID와 미저장 편집은 제외합니다."
                    }
                };
                panel = panel.child(hint(t, scope)).child(
                    self.button("study-next", label, ButtonVariant::Outline)
                        .disabled(disabled)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.run_events(action(token.clone()), window, cx)
                        })),
                );
            }
        }
        if disabled && self.busy.is_none() {
            panel = panel.child(hint(t, "연구 모듈이 있는 로컬 Think Tank를 선택하세요."));
        }
        panel
    }

    pub(super) fn event_results(&self, active: &OpenStudy) -> Div {
        if crate::journal::has_project(&active.folder)
            || active
                .journal
                .as_ref()
                .is_some_and(|s| matches!(s.kind.as_str(), "paired" | "venues"))
        {
            return self.journal_results(active);
        }
        let t = self.tokens;
        let mut view = div()
            .flex()
            .flex_col()
            .gap_3()
            .flex_none()
            .child(self.study_header(active));
        let Some(study) = &active.events else {
            return view.child(t.panel().p_4().child("새 연구에서는 계획 파일을 선택하세요. 저장된 결과는 집계표와 원고를 다시 확인한 뒤 표시합니다. 이 단계에서는 AI를 호출하지 않습니다."));
        };
        if let Some(audit) = &study.audit {
            let design = match audit.design.as_str() {
                "events" => "시간순 이벤트 · 같은 관측 단위의 추적 기간 비교",
                "paired" => "대응 측정 · 같은 대상의 B − A",
                _ => "독립 집단 · 집단 평균 B − A",
            };
            view = view.child(div().font_weight(FontWeight::SEMIBOLD).child(design));
            if !audit.linkage.is_empty() {
                let mut card=t.panel().p_4().flex_none().flex().flex_col().gap_2()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("같은 관측 대상에서 기록 연결 규칙 비교"))
                    .child(hint(t, "D는 집단 간 차이입니다. 새 연구에서 J는 제한 후 C에서 계속 연결한 C를 뺀 값입니다. 절댓값의 변화와 방향이 다를 수 있습니다."));
                for line in &audit.linkage {
                    card = card.child(line.clone());
                }
                view=view.child(card.child(hint(t, "원표본의 정규구간은 자료 수를 보정합니다. ID를 다시 뽑은 범위는 비교별로 계산합니다. 같은 ID 안에서 키만 바꾼 분포는 선택 민감도입니다. 드문 사건의 절댓값 범위로 모집단 감소를 단정할 수 없습니다.")));
            }
            if let Some(stamp) = &audit.registered {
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
                            .child("후속 검증 · 로컬 계획"),
                    )
                    .child(hint(t, stamp.clone()))
                    .children(audit.prediction.clone());
                for summary in &audit.replication {
                    panel = panel.child(summary.clone());
                }
                if let Some(mode) = audit.validation_mode.as_deref() {
                    let scope = match mode {
                        "archive" => {
                            "기존 파일의 후속 진입 집단 · 분석 ID 분리, 관측 기간 일부 중복"
                        }
                        "external" => {
                            "다른 출처의 후속 검증 · 원래 출처의 시간 재현은 별도 확인이 필요합니다."
                        }
                        "temporal" => "같은 출처의 후속 검증 · 새 기간과 새 ID",
                        "opportunities" => "실제 공백이 있는 다른 출처 · 같은 키에 한정한 검증",
                        _ => "이전 관측 기간이 끝난 뒤 수집된 별도 자료",
                    };
                    panel = panel.child(div().font_weight(FontWeight::SEMIBOLD).child(scope))
                        .child(hint(t, "기간이 겹치는 재시작과 과거 활동 제외는 대상 집단이 바뀌는 탐색 분석입니다. 여러 공백의 비교로 최적 기준을 정할 수 없습니다."));
                    for p in &audit.predictions {
                        let status = match p.met {
                            Some(true) => "충족",
                            Some(false) => "미충족",
                            None if p.days.is_empty() => "계산 전",
                            None => "판정 불가",
                        };
                        let sample = match p.stage.as_str() {
                            "prior" => "이전",
                            "archive" => "내부",
                            "holdout" => "사전 고정",
                            "comparator" => "직전 외부",
                            _ => "추가",
                        };
                        let period = if let [x, y] = p.days.as_slice() {
                            format!(" {x}일·{y}일")
                        } else {
                            String::new()
                        };
                        panel = panel.child(format!(
                            "{sample} {}{period} · {} · {status}",
                            p.label, p.ko
                        ));
                    }
                }
                view = view.child(panel.child(hint(
                    t,
                    "ID 일치는 확인할 수 있지만 서로 다른 ID가 같은 사람인지는 알 수 없습니다.",
                )));
            }
            if audit.adapter_current == Some(false) {
                view = view.child(hint(t, "집계 코드가 달라 저장된 집계부터 검산했습니다. 새 단계에는 원래 버전의 Think Tank가 필요합니다."));
            }
            if let Some(target) = &audit.population {
                let mut panel = t.panel().p_4().flex_none().flex().flex_col().gap_2()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("관측 단위와 해석 범위"))
                    .child(target.clone())
                    .child(hint(t, "서로 다른 ID의 독립성은 가정입니다. 구간 보정은 자료별 주 분석에만 적용됩니다."));
                if let Some(note) = &audit.unit_note {
                    panel = panel.child(note.clone());
                }
                view = view.child(panel);
            }
            let value = |x: f64| {
                if x != 0.0 && x.abs() < 0.00005 {
                    format!("{x:+.3e}")
                } else {
                    format!("{x:+.4}")
                }
            };
            let interval = |range: Option<[f64; 2]>| {
                range
                    .map(|[a, b]| format!("{} ~ {}", value(a), value(b)))
                    .unwrap_or_else(|| "보류".into())
            };
            for d in &audit.checks {
                view = view.child(t.panel().p_4().flex_none().flex().flex_col().gap_2()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("{}   {} {}",d.label,value(d.estimate),d.unit)))
                    .child(format!("자료 {}행 · 관측 단위 {}개", d.rows,d.units))
                    .child(d.quality.clone())
                    .child(format!("보정 정규 구간 {} · 점별 재표집 범위 {}", interval(d.interval), interval(d.bootstrap)))
                    .child(hint(t, format!("단위별 재표집 {} / {}회 유효 · 희소 변화의 범위는 기술적 참고치입니다.",d.valid,d.draws))));
                if let (Some(plan), Some(h)) = (&audit.history, &d.history) {
                    let estimate =
                        |x: Option<f64>| x.map(value).unwrap_or_else(|| "계산 불가".into());
                    let [[aa, ab], [ba, bb]] = h.migration;
                    let mut panel = t.panel().p_4().flex_none().flex().flex_col().gap_2()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("{} · 사후 관측 조건 비교",d.label)))
                        .child(format!("첫 키에서 해시 기준 키로 바꾼 결과   A 유지 {aa} · A→B {ab} · B→A {ba} · B 유지 {bb}"))
                        .child(hint(t,"키 선택과 공백 기준은 기록을 묶는 규칙입니다. 이때의 결과 차이는 표본오차와 구별하세요."));
                    for link in &h.linkage {
                        let context = if link.known > 0 {
                            format!(
                                "{} 일치 {}/{}",
                                plan.context.as_deref().unwrap_or("맥락"),
                                link.same,
                                link.known
                            )
                        } else {
                            "맥락 비교 불가".into()
                        };
                        panel = panel.child(format!(
                            "{}→{} 전이 {}건 · 최대 공백 전후 {} · 도중 다른 키 {}건",
                            link.before, link.after, link.n, context, link.intervening
                        ));
                    }
                    panel = panel.child(hint(t,"시간순 사건의 분류 변화와 결과 발생 후 기준을 넘은 전이(1→4)를 A / B 순서로 표시합니다."));
                    for period in &h.periods {
                        let r = &period.result;
                        let [a, b] = r.changes;
                        let [x, y] = r.buyers;
                        panel = panel.child(format!(
                            "{}분 · 변화 {a} / {b} · 1→4 {x} / {y} · C {} %p",
                            period.minutes,
                            estimate(r.estimate)
                        ));
                    }
                    panel = panel.child(hint(t,format!("후속 집단 경계 {} · 직전 {}일에 활동이 없던 단위와 비교합니다. 기록 이전의 활동은 알 수 없습니다.", plan.boundaries.join(" / "),plan.lookback_days)));
                    for (name, row) in
                        [("후속 전체", &h.restarted), ("이전 활동 제외", &h.screened)]
                    {
                        let [a, b] = row.groups;
                        let [x, y] = row.changes;
                        panel = panel.child(format!(
                            "{name} · 단위 {a} / {b} · 변화 {x} / {y} · C {} %p",
                            estimate(row.estimate)
                        ));
                    }
                    view = view.child(panel);
                }
            }
            let bodies = audit.prior.iter().filter(|p| p.pages > 0).count();
            let mut prior = t
                .panel()
                .p_4()
                .flex_none()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(format!(
                    "선행연구 대조 · 검색 {}건 / 전문 {}건 / 초록만 {}건",
                    audit.records,
                    bodies,
                    audit.prior.len() - bodies
                )))
                .child(hint(t, format!("검색어  {}", audit.queries.join(" / "))));
            for p in &audit.prior {
                let scope = match p.scope.as_deref() {
                    Some("methodological") => "방법론 관련",
                    Some("same_target") => "동일 추정 대상",
                    Some("adjacent") => "인접 연구",
                    Some("insufficient") => "근거 부족",
                    Some("direct") => "이전 원고의 직접 근거 표기",
                    _ => "대조 전",
                };
                let extent = if p.pages == 0 {
                    "초록만".to_string()
                } else {
                    format!(
                        "전문 {}쪽 · 근거 {}쪽",
                        p.pages,
                        p.locations
                            .iter()
                            .map(usize::to_string)
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                };
                prior = prior
                    .child(format!("{} · {} · {}", p.id, scope, p.title))
                    .child(hint(t, extent))
                    .child(hint(t, p.signals.join(" · ")))
                    .child(hint(t, p.url.clone()));
            }
            if audit.records > 0 {
                for group in &audit.uncovered {
                    prior = prior.child(hint(
                        t,
                        format!("초록 대조에서 찾지 못한 주제   {}", group.join(" / ")),
                    ));
                }
            }
            view = view.child(prior.child(hint(
                t,
                "관측 단위와 기간, 결과의 정의를 대조합니다. 확인한 자료만으로 연구 우선권을 보장할 수 없습니다.",
            )));
            if let Some(first) = &study.first_review {
                view = view.child(
                    t.panel()
                        .p_4()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(format!(
                            "첫 심사 · {} · 선택란에 기록된 실험 {}",
                            first.verdict,
                            first.experiment.as_deref().unwrap_or_default()
                        )))
                        .children(first.concern.clone())
                        .children(first.adverse.clone())
                        .children(audit.followup.clone()),
                );
            }
        } else {
            view = view.child(hint(t, "C는 관찰 기간을 늘렸을 때 구매 전 조회만 세는 규칙이 두 집단의 구매율 격차 비교에 미치는 영향의 변화입니다. 단위는 %p입니다. 검산은 저장한 집계표를 기준으로 합니다."));
            for s in &study.sources {
                let mut card = t
                    .panel()
                    .p_4()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{}   C = {:+.4} %p", s.label, s.c)),
                    )
                    .child(format!(
                        "로그 {}건 · 사용자 {}명 · 상태 변화 A {}명 / B {}명",
                        s.rows, s.users, s.changed[0], s.changed[1]
                    ))
                    .child(hint(
                        t,
                        format!("관측된 변화 건수로 계산한 절댓값 상한 {:.4} %p", s.cap),
                    ));
                if let Some(change) = &s.leading {
                    card = card.child(format!("가장 큰 변화는 상태 {} → {} ({}명)입니다. 이 유형만 이전 상태로 고정하면 C = {:+.4} %p입니다.",
                    change.before, change.after, change.n[0] + change.n[1], change.held));
                }
                view = view.child(card);
            }
            view = view.child(hint(t, "0 저조회 미구매 · 1 저조회 구매 · 2 고조회 미구매 · 3 구매 전에도 고조회 · 4 구매 전에는 저조회인 고조회 구매자"));
        }
        if let Some(review) = &study.review {
            view = view.child(
                t.panel()
                    .p_4()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(format!(
                        "{} · {}",
                        if study.manuscript.as_deref() == Some("paper.md")
                            && study.next_stage.is_none()
                        {
                            "독립 AI 재심"
                        } else {
                            "독립 AI 심사"
                        },
                        review.verdict
                    )))
                    .child(review.assessment.clone())
                    .child(review.evidence.clone())
                    .child(review.revisions.clone()),
            );
        }
        view
    }
}
