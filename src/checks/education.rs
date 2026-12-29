//! Explicit local exports and the author-operated handoff. Never upload a manuscript.
use super::*;

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Output {
    Export {
        notice: String,
        output_dir: PathBuf,
        page_issues: Vec<String>,
    },
    Portal {
        title: String,
        #[serde(rename = "abstract")]
        abstract_text: String,
        keywords: String,
        upload_file: PathBuf,
    },
}

fn execute(root: &Path, paper: &Path, venue: &str, portal: bool) -> Result<Output> {
    let tools = toolchain::prepare()?;
    let mut command = tools.script("think_tank.py");
    if portal {
        command
            .arg("portal")
            .arg(bundle_dir(root))
            .arg("--source")
            .arg(paper)
            .arg("--open");
    } else {
        command.arg("export").arg(paper).arg("--json");
    }
    let output = command.args(["--venue", venue]).output()?;
    if !output.status.success() && (portal || output.status.code() != Some(1)) {
        bail!("{}", tail(&output.stderr));
    }
    serde_json::from_slice(&output.stdout).context("Think Tank의 내보내기 결과를 읽지 못했습니다.")
}

impl Checks {
    fn publication_action(
        &mut self,
        id: String,
        portal: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((root, paper)) = self.target.clone() else {
            return;
        };
        let generation = self.generation;
        self.running = true;
        self.publication = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { execute(&root, &paper, &id, portal) })
                .await;
            this.update(cx, |this, cx| {
                if generation != this.generation {
                    return;
                }
                this.running = false;
                this.publication = Some(result.map_err(|err| format!("{err:#}").into()));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn education_actions(&self, venue: &str, cx: &Context<Self>) -> Vec<AnyElement> {
        let (export, portal) = if venue == "kace" {
            ("심사용 Word · PDF", "JAMS 열기")
        } else {
            ("IEEE LaTeX · PDF", "TLT 투고처 열기")
        };
        let mut items = vec![self.note("저장한 영문 원고를 새 폴더에 내보냅니다. 투고처는 제출 묶음을 확인한 뒤 열립니다. 파일 전송과 최종 제출은 저자가 진행합니다.", false)];
        for (i, label) in [export, portal].into_iter().enumerate() {
            let venue = venue.to_owned();
            items.push(
                ButtonVariant::Secondary
                    .apply(Button::new(("publication", i)), self.palette())
                    .accessibility_label(label)
                    .disabled(self.running)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.publication_action(venue.clone(), i == 1, window, cx)
                    }))
                    .child(label)
                    .into_any_element(),
            );
        }
        let file = match &self.publication {
            Some(Ok(Output::Export {
                notice,
                output_dir,
                page_issues,
            })) => {
                items.push(self.note(notice.clone(), false));
                for issue in page_issues {
                    items.push(self.note(issue.clone(), true));
                }
                Some(output_dir.join("review.pdf"))
            }
            Some(Ok(Output::Portal {
                title,
                abstract_text,
                keywords,
                upload_file,
            })) => {
                for (i, (label, value)) in [
                    ("제목 복사", title),
                    ("초록 복사", abstract_text),
                    ("키워드 복사", keywords),
                ]
                .into_iter()
                .enumerate()
                {
                    let value = value.clone();
                    items.push(
                        ButtonVariant::Ghost
                            .apply(Button::new(("portal-copy", i)), self.palette())
                            .accessibility_label(label)
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                    value.clone(),
                                ))
                            }))
                            .child(label)
                            .into_any_element(),
                    );
                }
                Some(upload_file.clone())
            }
            Some(Err(err)) => {
                items.push(self.note(err.clone(), true));
                None
            }
            None => None,
        };
        if let Some(path) = file {
            items.push(
                ButtonVariant::Ghost
                    .apply(Button::new("reveal-publication"), self.palette())
                    .accessibility_label("파일 위치 보기")
                    .on_click(cx.listener(move |_, _, _, cx| cx.reveal_path(&path)))
                    .child("파일 위치 보기")
                    .into_any_element(),
            );
        }
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_review_exports_from_portal_fields() {
        let draft = r#"{"notice":"Check the form","output_dir":"export","page_issues":[]}"#;
        let portal = r#"{"title":"Title","abstract":"Text","keywords":"a, b","upload_file":"review.pdf","actual_submission_performed":false}"#;
        assert!(matches!(
            serde_json::from_str::<Output>(draft),
            Ok(Output::Export { .. })
        ));
        assert!(matches!(
            serde_json::from_str::<Output>(portal),
            Ok(Output::Portal { abstract_text, .. }) if abstract_text == "Text"
        ));
        assert!(serde_json::from_str::<Output>(r#"{"title":"Partial"}"#).is_err());
    }
}
