//! New, unsaved manuscripts from a checked snapshot. Do not copy local paths, commands
//! or untrusted Markdown from notes into an editable document.
use super::*;
use crate::workspace::Manuscript;
use anyhow::ensure;
use std::fmt::Write as _;

pub(super) fn heading(question: &str) -> String {
    format!(
        "---\npapersize: a4\ngeometry: margin=22mm\nfontsize: 11pt\n---\n\n# {}",
        prose(question)
    )
}

pub(super) fn prose(value: &str) -> String {
    let mut out = String::new();
    for ch in value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
    {
        if "\\[]`*_{}<>&$|^~!#%".contains(ch) {
            write!(out, "&#{};", ch as u32).unwrap();
        } else if !ch.is_control() {
            out.push(ch)
        }
    }
    out
}

pub(super) fn number(x: f64) -> String {
    if x != 0. && !(1e-4..1e8).contains(&x.abs()) {
        format!("{x:e}")
    } else {
        x.to_string()
    }
}

impl OpenStudy {
    fn manual_note(&self) -> Result<String> {
        let run = self
            .study
            .runs
            .get(self.selected)
            .context("실행 기록을 선택하세요")?;
        let check = self
            .verified
            .as_ref()
            .filter(|v| v.id == run.id)
            .context("먼저 이 실행을 검증하세요")?;
        ensure!(
            Study::open(&self.folder)?.revision == self.study.revision,
            "검증 뒤 연구 기록이 변경되었습니다. 새로고침하고 다시 확인하세요."
        );
        let n = run.points.len();
        let mut text = format!(
            "{}\n\n{}\n\n## 계산 조건\n\n",
            heading(&self.study.question),
            prose(&run.conclusion)
        );
        if !self.study.hypothesis.trim().is_empty() {
            writeln!(text, "**입력 가설**  {}\n", prose(&self.study.hypothesis)).unwrap();
        }
        let method = match run.kind {
            Kind::Demo => "내장 중점법 예제를 다시 계산해 해석값 1/3과의 차이를 점검했다.",
            Kind::Csv if check.csv_checked => {
                "선택한 CSV의 파일 해시와 저장된 입력이 일치했고 분석을 재현했다."
            }
            Kind::Csv => "저장된 수치로 분석을 재현했다. 원본 CSV 파일은 대조하지 않았다.",
        };
        writeln!(text, "{method} 관측점은 총 {n}개다.").unwrap();
        if let Some(atol) = run.conditions.as_ref().and_then(|c| c.atol) {
            writeln!(text, "절대 허용치는 {}이다.", number(atol)).unwrap();
        }
        text.push_str("\n## 계산 결과\n\n");
        if n > 10 {
            text.push_str("표에는 처음 2개와 마지막 8개 관측점을 표시했다.\n\n");
        }
        text.push_str("| 크기 | 계산값 |\n| ---: | ---: |\n");
        for (i, p) in run.points.iter().enumerate() {
            if i < 2 || i >= n.saturating_sub(8) {
                writeln!(text, "| {} | {} |", p.size, number(p.value)).unwrap();
            }
        }
        text.push_str("\n## 해석의 한계와 다음 실험\n\n");
        text.push_str(match run.kind {
            Kind::Demo => {
                "내장 수치 예제에서 얻은 결과이므로 다른 함수나 실측 자료에 일반화할 수 없다. "
            }
            Kind::Csv => "인접한 값의 변화만으로 참값에 대한 오차를 확정할 수 없다. ",
        });
        writeln!(
            text,
            "{}\n\n## 검산 기록\n\nresearch.json 실행 {} · 기록 식별값 {}",
            prose(&run.next_step),
            prose(&run.id),
            self.study.revision[..8]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        )
        .unwrap();
        Ok(text)
    }

    fn auto_note(&self) -> Result<String> {
        let state = self
            .auto
            .state()
            .filter(|s| self.auto.verified && !s.running() && s.report.is_some())
            .context("완료된 보고서를 먼저 재검산하세요")?;
        ensure!(
            Study::open(&self.folder)?.question == self.study.question
                && state.matches_saved(&self.folder)?,
            "검산 뒤 연구 질문이나 보고서가 변경되었습니다. 새로고침하고 다시 확인하세요."
        );
        let mut text = format!(
            "{}\n\n{}\n\n## 가설과 검증 방법\n\n",
            heading(&self.study.question),
            prose(&state.conclusion)
        );
        for (label, value) in [
            ("가설", &state.hypothesis),
            ("경쟁 가설", &state.alternative),
            ("검증 계획", &state.plan),
            ("중단 기준", &state.stop_when),
        ] {
            if !value.is_empty() {
                writeln!(text, "- **{label}**  {}", prose(value)).unwrap();
            }
        }
        writeln!(
            text,
            "\n절대 허용치 {}로 최대 {}단계 중 {}단계를 수행했다.\n\n## 관측과 판단",
            number(state.atol),
            state.max_steps,
            state.steps.len()
        )
        .unwrap();
        for step in &state.steps {
            writeln!(
                text,
                "\n### {}. {}\n\n{}\n\n{}\n\n다음 조치  {}",
                step.index,
                prose(&step.action),
                prose(&step.observation),
                prose(&step.reason),
                prose(&step.next_step)
            )
            .unwrap();
        }
        writeln!(
            text,
            "\n## 해석의 한계\n\n{}\n\n## 검산 기록\n\nautonomy.json에 기록된 계산과 research-report.md의 보고서를 대조했다.",
            prose(&state.limitations)
        )
        .unwrap();
        if state.agent().is_some() {
            text.push_str(
                "저장된 AI 판단을 사용해 수치를 재현했다. AI의 해석은 연구자의 검토가 필요하다.\n",
            );
        }
        Ok(text)
    }
}

impl ResearchWindow {
    pub(super) fn open_checked_draft(&mut self, result: Result<String>, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let draft = result.and_then(|text| {
            let active = self
                .active
                .as_ref()
                .context("연구 폴더를 먼저 열어 주세요")?;
            Ok(Manuscript::ResearchDraft {
                text,
                folder: active.folder.clone(),
                tool: active.tool.clone().map(Box::new),
            })
        });
        match draft {
            Ok(draft) => {
                let opening = crate::open_manuscript(draft, self.tokens, cx);
                cx.spawn(async move |this, cx| {
                    if let Err(error) = opening.await.context("편집 창을 열지 못했습니다")
                    {
                        this.update(cx, |this, cx| {
                            this.error = Some(format!("{error:#}"));
                            cx.notify();
                        })
                        .ok();
                    }
                })
                .detach();
            }
            Err(error) => {
                self.error = Some(format!("{error:#}"));
                cx.notify();
            }
        }
    }

    pub(super) fn edit_manual(&mut self, cx: &mut Context<Self>) {
        if let Some(active) = &self.active {
            self.open_checked_draft(active.manual_note(), cx);
        }
    }

    pub(super) fn edit_auto(&mut self, cx: &mut Context<Self>) {
        if let Some(active) = &self.active {
            self.open_checked_draft(active.auto_note(), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::research::tests::test_folder;
    use serde_json::json;
    use std::fs;

    #[test]
    fn manual_drafts_record_verification_scope_without_paths_or_active_markup() -> Result<()> {
        let dir = test_folder("manual-notes");
        let path = dir.join("research.json");
        let study = json!({"schema_version":1,"question":"오차?\n![link](out) <b> \\input{x}","hypothesis":"",
            "status":"completed","runs":[{"id":"r1","kind":"csv","input":{"path":"PRIVATE/raw.csv","sha256":"0"},
            "points":[{"size":1,"value":0.000001},{"size":2,"value":0.25}],"conclusion":"변화량 0.249999","next_step":"새 계산"}]});
        fs::write(&path, study.to_string())?;
        let mut opened = OpenStudy::new(dir.clone(), Study::open(&dir)?, None, None);
        assert!(opened.manual_note().is_err());
        opened.verified = Some(VerifiedRun {
            id: "r1".into(),
            csv_checked: false,
        });
        let text = opened.manual_note()?;
        assert!(text.contains("원본 CSV 파일은 대조하지 않았다") && text.contains("| 1 | 1e-6 |"));
        for term in ["PRIVATE", "![link]", "<b>", "\\input"] {
            assert!(!text.contains(term));
        }
        opened.verified.as_mut().unwrap().csv_checked = true;
        assert!(
            opened
                .manual_note()?
                .contains("파일 해시와 저장된 입력이 일치")
        );
        fs::write(&path, serde_json::to_vec_pretty(&study)?)?;
        assert!(opened.manual_note().is_err());
        opened.forget_checks();
        assert!(opened.verified.is_none());
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn automatic_note_uses_only_the_verified_finished_measurements() -> Result<()> {
        let dir = test_folder("auto-notes");
        fs::write(dir.join("research.json"),json!({"schema_version":1,"question":"면적","hypothesis":"","status":"ready","runs":[]}).to_string())?;
        let meta = json!({"schema_version":1,"question":"면적","mode":"integral","status":"inconclusive","hypothesis":"수렴 여부","alternative":"","plan":"분할",
            "stop_when":"한도","max_steps":3,"atol":1e-6,"conclusion":"판단 보류","limitations":"추가 관측 필요",
            "steps":[{"index":1,"action":"분할","observation":"값 0.5","reason":"변화량","next_step":"확인","points":[]}]});
        fs::write(dir.join("autonomy.json"), meta.to_string())?;
        let path = dir.join("research-report.md");
        fs::write(&path, "PRIVATE/local.csv")?;
        let mut opened = OpenStudy::new(dir.clone(), Study::open(&dir)?, None, None);
        assert!(opened.auto_note().is_err());
        opened.auto.verified = true;
        let note = opened.auto_note()?;
        assert!(note.contains("값 0.5") && note.contains("판단 보류") && !note.contains("PRIVATE"));
        fs::write(path, "changed")?;
        assert!(opened.auto_note().is_err());
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
