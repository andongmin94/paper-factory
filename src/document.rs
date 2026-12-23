//! A manuscript file on disk: reading, line endings, and safe saving.

use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result};
use sha2::{Digest as _, Sha256};

pub fn same_path(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y)
}

/// The file a manuscript was read from, and how to write it back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub path: Option<PathBuf>,
    /// Exact on-disk bytes, including line endings and BOM, at the last open or save.
    revision: Option<[u8; 32]>,
    /// Whether the file on disk uses CRLF. The editor works on LF text.
    crlf: bool,
    /// Whether the file on disk starts with a UTF-8 byte order mark.
    bom: bool,
    /// Scholar drafts are edited separately from the evidence on disk.
    scholar_draft: bool,
}

impl Document {
    pub fn scholar_draft() -> Self {
        Self {
            scholar_draft: true,
            ..Self::default()
        }
    }

    /// An existing edited copy may be saved again, but it must not be the
    /// study's own manuscript or report. Save As still requires a new path.
    pub fn edited_copy(path: &Path, study: &Path) -> Result<(Self, String)> {
        anyhow::ensure!(
            path.extension().is_some_and(|ext| ext == "md"),
            "편집한 Markdown 원고(.md)를 선택하세요."
        );
        anyhow::ensure!(
            !same_path(path, &study.join("scholar/paper.md"))
                && !same_path(path, &study.join("research-report.md")),
            "연구 원본입니다. 따로 저장한 편집본을 선택하세요."
        );
        let (mut document, text) = Self::open(path)?;
        document.scholar_draft = true;
        Ok((document, text))
    }

    /// Reads a UTF-8 file and returns its text with LF line endings.
    pub fn open(path: &Path) -> Result<(Self, String)> {
        let bytes =
            fs::read(path).with_context(|| format!("{}을(를) 읽지 못했습니다", path.display()))?;
        let revision = Sha256::digest(&bytes).into();
        let text = String::from_utf8(bytes)
            .with_context(|| format!("{}은(는) UTF-8 텍스트가 아닙니다", path.display()))?;
        let bom = text.starts_with('\u{feff}');
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let crlf = text.contains("\r\n");
        let document = Self {
            path: Some(path.to_path_buf()),
            revision: Some(revision),
            crlf,
            bom,
            scholar_draft: false,
        };
        Ok((document, text.replace("\r\n", "\n")))
    }

    /// The file name shown in the window title.
    pub fn display_name(&self) -> String {
        self.path
            .as_deref()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| {
                if self.scholar_draft {
                    "논문 초안.md"
                } else {
                    "제목 없음.tex"
                }
                .to_owned()
            })
    }

    /// Writes `text` to `path` in the file's original line endings.
    ///
    /// The text goes to a temporary file beside the target first, so a failed
    /// write leaves the previous manuscript intact.
    pub fn save_to(&mut self, path: &Path, text: &str) -> Result<()> {
        if self.scholar_draft && self.path.as_deref() != Some(path) {
            anyhow::ensure!(
                !path.try_exists()?,
                "연구 원본과 기존 원고를 보호하려면 새 파일 이름을 선택하세요"
            );
        }
        let mut contents = if self.bom {
            "\u{feff}".to_owned()
        } else {
            String::new()
        };
        if self.crlf {
            contents.push_str(&text.replace('\n', "\r\n"));
        } else {
            contents.push_str(text);
        }
        let file_name = path
            .file_name()
            .with_context(|| format!("{}은(는) 파일 경로가 아닙니다", path.display()))?;
        let temp = path.with_file_name(format!(
            ".{}.{}.paper-factory-tmp",
            file_name.to_string_lossy(),
            std::process::id()
        ));
        let mut file = fs::File::create_new(&temp).with_context(|| {
            format!("{}에 저장할 임시 파일을 만들지 못했습니다", path.display())
        })?;
        let write = || -> Result<()> {
            file.write_all(contents.as_bytes())?;
            file.sync_all()?;
            drop(file);
            if let (Some(original), Some(revision)) = (&self.path, self.revision)
                && same_path(original, path)
            {
                let current = fs::read(path).context(
                    "기존 원고를 확인할 수 없습니다. 편집한 내용을 다른 이름으로 저장하세요.",
                )?;
                let actual: [u8; 32] = Sha256::digest(current).into();
                anyhow::ensure!(
                    actual == revision,
                    "다른 창이나 프로그램에서 원고를 변경했습니다. 편집한 내용을 다른 이름으로 저장한 뒤 두 원고를 비교하세요."
                );
            }
            fs::rename(&temp, path)?;
            Ok(())
        };
        if let Err(error) = write() {
            let _ = fs::remove_file(&temp);
            return Err(error).with_context(|| format!("{}에 저장하지 못했습니다", path.display()));
        }
        self.path = Some(path.to_path_buf());
        self.revision = Some(Sha256::digest(contents.as_bytes()).into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("paper-factory-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn keeps_crlf_line_endings_on_save() {
        let dir = temp_dir("crlf");
        let path = dir.join("paper.tex");
        fs::write(&path, "\u{feff}\\section{서론}\r\n본문\r\n").unwrap();

        let (mut document, text) = Document::open(&path).unwrap();
        assert_eq!(text, "\\section{서론}\n본문\n");

        document.save_to(&path, &format!("{text}추가\n")).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "\u{feff}\\section{서론}\r\n본문\r\n추가\r\n"
        );
        assert!(!dir.join(".paper.tex.paper-factory-tmp").exists());
    }

    #[test]
    fn saves_untitled_text_to_a_new_path() {
        let dir = temp_dir("new");
        let path = dir.join("new.tex");
        let mut document = Document::default();

        document.save_to(&path, "\\begin{document}\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "\\begin{document}\n");
        assert_eq!(document.display_name(), "new.tex");
    }

    #[test]
    fn resuming_a_draft_protects_the_verified_record_and_other_copies() -> Result<()> {
        let dir = temp_dir("resume-draft");
        fs::create_dir(dir.join("scholar"))?;
        let paper = dir.join("scholar/paper.md");
        let report = dir.join("research-report.md");
        let copy = dir.join("편집본.md");
        for path in [&paper, &report] {
            fs::write(path, "검산본")?;
            assert!(Document::edited_copy(path, &dir).is_err());
        }
        assert!(Document::edited_copy(&dir.join("research.json"), &dir).is_err());
        fs::write(&copy, "\u{feff}편집본\r\n")?;
        let (mut doc, text) = Document::edited_copy(&copy, &dir)?;
        assert_eq!(text, "편집본\n");
        doc.save_to(&copy, "새 문장\n")?;
        assert_eq!(fs::read_to_string(&copy)?, "\u{feff}새 문장\r\n");
        assert!(doc.save_to(&paper, "수정").is_err());
        assert_eq!(fs::read_to_string(&paper)?, "검산본");
        fs::write(&copy, "외부 수정")?;
        assert!(doc.save_to(&copy, "덮어쓰기").is_err());
        assert_eq!(fs::read_to_string(copy)?, "외부 수정");
        Ok(())
    }

    #[test]
    fn scholar_editor_only_saves_to_a_new_manuscript() {
        let dir = temp_dir("scholar");
        let paper = dir.join("paper.md");
        fs::write(&paper, "original").unwrap();
        let mut draft = Document::scholar_draft();
        assert_eq!(draft.path, None);
        assert_eq!(draft.display_name(), "논문 초안.md");
        assert!(draft.save_to(&paper, "edit").is_err());
        let copy = dir.join("편집 원고.md");
        draft.save_to(&copy, "edit").unwrap();
        draft.save_to(&copy, "revision").unwrap();
        assert!(draft.save_to(&paper, "replace").is_err());
        assert_eq!(fs::read_to_string(&paper).unwrap(), "original");
        assert_eq!(fs::read_to_string(&copy).unwrap(), "revision");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_second_editor_must_not_replace_a_newer_save() {
        let dir = temp_dir("two-editors");
        let path = dir.join("원고.md");
        fs::write(&path, "첫 문단").unwrap();
        let (mut first, _) = Document::open(&path).unwrap();
        let (mut second, _) = Document::open(&path).unwrap();
        first.save_to(&path, "첫 수정").unwrap();
        first.save_to(&path, "새 수정").unwrap();
        assert!(second.save_to(&path, "다른 문단").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "새 수정");
        let draft = dir.join("다른 원고.md");
        second.save_to(&draft, "다른 문단").unwrap();
        assert_eq!(fs::read_to_string(&draft).unwrap(), "다른 문단");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_does_not_truncate_a_preexisting_temporary_file() {
        let dir = temp_dir("other-temp");
        let path = dir.join("paper.md");
        let unrelated = dir.join(".paper.md.paper-factory-tmp");
        fs::write(&unrelated, "별도 작업").unwrap();
        let mut draft = Document::default();
        draft.save_to(&path, "원고").unwrap();
        assert_eq!(fs::read_to_string(&unrelated).unwrap(), "별도 작업");
        let occupied = dir.join(format!(
            ".paper.md.{}.paper-factory-tmp",
            std::process::id()
        ));
        fs::write(&occupied, "다른 창").unwrap();
        assert!(draft.save_to(&path, "덮어쓰기").is_err());
        assert_eq!(fs::read_to_string(&occupied).unwrap(), "다른 창");
        assert_eq!(fs::read_to_string(&path).unwrap(), "원고");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_or_reencoded_manuscript_is_left_alone() {
        let dir = temp_dir("changed-on-disk");
        let path = dir.join("paper.tex");
        fs::write(&path, "문단\r\n").unwrap();
        let (mut doc, _) = Document::open(&path).unwrap();
        fs::write(&path, "문단\n").unwrap();
        assert!(doc.save_to(&path, "새 원고").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "문단\n");
        fs::remove_file(&path).unwrap();
        assert!(doc.save_to(&path, "사본").is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_non_utf8_files() {
        let dir = temp_dir("binary");
        let path = dir.join("paper.tex");
        fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
        assert!(Document::open(&path).is_err());
    }
}
