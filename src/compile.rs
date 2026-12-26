//! Runs the Tectonic TeX engine on a saved manuscript.

use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, Result};

#[cfg(windows)]
const ENGINE: &str = "tectonic.exe";
#[cfg(not(windows))]
const ENGINE: &str = "tectonic";

/// Finds Tectonic on `PATH`, then in `~/.local/tectonic`.
pub fn find_engine() -> Option<PathBuf> {
    let on_path = env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| env::split_paths(&paths).collect::<Vec<_>>());
    let local = env::home_dir().map(|home| home.join(".local").join("tectonic"));
    on_path
        .chain(local)
        .map(|dir| dir.join(ENGINE))
        .find(|candidate| candidate.is_file())
}

/// The result of one engine run.
pub struct Outcome {
    /// The PDF beside the manuscript, when the engine produced one.
    pub pdf: Option<PathBuf>,
    /// The engine's combined output.
    pub log: String,
}

/// Compiles `tex` with `engine`, writing the PDF beside it. Blocks until done.
pub fn compile(engine: &Path, tex: &Path) -> Result<Outcome> {
    compile_tex(engine, tex, false)
}

pub(crate) fn compile_tex(engine: &Path, tex: &Path, untrusted: bool) -> Result<Outcome> {
    let directory = tex.parent().context("원고 파일의 폴더를 찾지 못했습니다")?;
    let mut command = Command::new(engine);
    command.args(["-X", "compile", "--keep-logs"]);
    if untrusted {
        command.arg("--untrusted");
    }
    command.arg(tex).current_dir(directory);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // Keep the engine's console window from flashing over the app.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = command
        .output()
        .with_context(|| format!("{}을(를) 실행하지 못했습니다", engine.display()))?;
    let mut log = String::from_utf8_lossy(&output.stdout).into_owned();
    log.push_str(&String::from_utf8_lossy(&output.stderr));
    let pdf = tex.with_extension("pdf");
    Ok(Outcome {
        pdf: (output.status.success() && pdf.is_file()).then_some(pdf),
        log,
    })
}

/// Converts a Markdown manuscript to PDF with Pandoc, citations resolved,
/// using `engine` (Tectonic) as Pandoc's PDF engine. Blocks.
pub fn compile_markdown(pandoc: &Path, engine: &Path, markdown: &Path) -> Result<Outcome> {
    compile_markdown_with(pandoc, engine, markdown, None, &[])
}

pub(crate) fn compile_markdown_with(
    pandoc: &Path,
    engine: &Path,
    markdown: &Path,
    typeset: Option<&str>,
    options: &[&str],
) -> Result<Outcome> {
    let directory = markdown
        .parent()
        .context("원고 파일의 폴더를 찾지 못했습니다")?;
    let pdf = markdown.with_extension("pdf");
    let mut command = Command::new(pandoc);
    #[cfg(windows)]
    {
        let source = std::fs::read_to_string(markdown)?;
        let fonts = PathBuf::from(env::var_os("WINDIR").unwrap_or_default()).join("Fonts");
        if use_korean_fonts(&source)
            && fonts.join("malgun.ttf").is_file()
            && fonts.join("cambria.ttc").is_file()
        {
            command.args(["-V", "CJKmainfont:Malgun Gothic", "-V", "mainfont:Cambria"]);
            // Inline reproduction commands otherwise require a separate TeX font download.
            if fonts.join("consola.ttf").is_file() && !sets_font(&source, "monofont") {
                command.args(["-V", "monofont:Consolas"]);
            }
            if !sets_font(&source, "CJKmonofont") {
                command.args(["-V", "CJKmonofont:Malgun Gothic"]);
            }
        }
    }
    if typeset.is_some() {
        command.args(["--from=markdown", "-"]);
    } else {
        command.arg(markdown);
    }
    command
        .args(options)
        .args(["--citeproc", "--standalone", "-o"])
        .arg(&pdf)
        .arg(format!("--pdf-engine={}", engine.display()))
        .arg(format!("--resource-path={}", directory.display()))
        .current_dir(directory);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = if let Some(rendered) = typeset {
        // Keep the reviewed Markdown intact. Only the rechecked print precision differs.
        use std::{io::Write as _, process::Stdio};
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let written = child
            .stdin
            .take()
            .context("Pandoc 입력을 열 수 없습니다.")?
            .write_all(rendered.as_bytes());
        let output = child.wait_with_output()?;
        written?;
        output
    } else {
        command
            .output()
            .with_context(|| format!("{}을(를) 실행하지 못했습니다", pandoc.display()))?
    };
    let mut log = String::from_utf8_lossy(&output.stdout).into_owned();
    log.push_str(&String::from_utf8_lossy(&output.stderr));
    Ok(Outcome {
        pdf: (output.status.success() && pdf.is_file()).then_some(pdf),
        log,
    })
}

#[cfg(any(windows, test))]
fn use_korean_fonts(markdown: &str) -> bool {
    if !markdown
        .chars()
        .any(|c| matches!(c, '가'..='힣' | 'ㄱ'..='ㆎ' | '\u{1100}'..='\u{11ff}'))
    {
        return false;
    }
    !sets_font(markdown, "mainfont")
        && !sets_font(markdown, "CJKmainfont")
        && !markdown.contains("{kotex}")
}

#[cfg(any(windows, test))]
fn sets_font(markdown: &str, name: &str) -> bool {
    // A manuscript may also set fonts in a raw TeX header.
    let command = format!("\\set{name}");
    markdown.lines().any(|line| {
        let key = line
            .split_once(':')
            .map(|(key, _)| key.trim().trim_matches(['"', '\'']));
        key == Some(name) || line.contains(&command)
    })
}

/// Tectonic may exit successfully even if a character in a number is missing.
pub fn missing_glyphs(log: &str) -> Option<String> {
    let mut examples = Vec::new();
    let mut missing = false;
    for line in log.lines() {
        if line.contains("Missing character:") || line.contains("could not represent character") {
            missing = true;
            if let Some((_, rest)) = line.split_once("(U+")
                && let Some((hex, _)) = rest.split_once(')')
                && let Ok(code) = u32::from_str_radix(hex, 16)
                && char::from_u32(code).is_some()
                && !examples.contains(&code)
            {
                examples.push(code);
                if examples.len() == 4 {
                    break;
                }
            }
        }
    }
    if !missing {
        return None;
    }
    let mut text = String::from("PDF에서 일부 문자가 빠졌습니다. 글꼴이나 수식 표기를 확인하세요.");
    for code in examples {
        text.push_str(&format!("  U+{code:04X}"));
    }
    Some(text)
}

/// One line of compiler output worth showing, with its manuscript line when known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub text: String,
    /// The source file and 0-based line, relative to the compiled document's folder.
    pub location: Option<(PathBuf, usize)>,
}

/// The engine's error lines, or the end of the log when it reported none.
pub fn problems(log: &str) -> Vec<Problem> {
    let errors: Vec<&str> = log
        .lines()
        .filter(|line| line.starts_with("error:") || line.starts_with('!'))
        .collect();
    let lines = if errors.is_empty() {
        let all: Vec<&str> = log.lines().collect();
        all[all.len().saturating_sub(20)..].to_vec()
    } else {
        errors
    };
    lines
        .into_iter()
        .map(|text| Problem {
            text: text.to_owned(),
            location: source_location(text),
        })
        .collect()
}

/// Reads `chapters/intro.tex:22:` from an engine message as that file's 0-based line 21.
/// Tectonic may omit the extension, as in `chapters/intro:22:`.
fn source_location(text: &str) -> Option<(PathBuf, usize)> {
    let message = text.strip_prefix("error:").unwrap_or(text).trim_start();
    let (path, rest) = message.split_once(':')?;
    if path.is_empty() || path.contains(char::is_whitespace) {
        return None;
    }
    let digits = rest.split(':').next()?;
    let line = digits.trim().parse::<usize>().ok()?.checked_sub(1)?;
    let mut path = PathBuf::from(path);
    if path.extension().is_none() {
        path.set_extension("tex");
    }
    Some((path, line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn korean_font_defaults_respect_authored_typography() {
        assert!(sets_font("'monofont' : Courier New", "monofont"));
        assert!(sets_font("\\setCJKmonofont{GulimChe}", "CJKmonofont"));
        assert!(!sets_font("CJKmonofont: GulimChe", "monofont"));
        assert!(use_korean_fonts("## 연구 결과\n\n3.6 × 10⁻⁷"));
        assert!(!use_korean_fonts("No Korean characters or overrides"));
        for spec in [
            "mainfont: Batang",
            "'CJKmainfont' : Batang",
            "\\setmainfont{Batang}",
            "\\usepackage{kotex}",
        ] {
            assert!(!use_korean_fonts(&format!("---\n{spec}\n---\n표본")));
        }
    }

    #[test]
    fn successful_pdf_can_still_drop_part_of_a_number() {
        let line = "warning: texput.tex:81: Missing character: There is no � (U+2077) in font";
        let alert = missing_glyphs(&format!("{line}\n{line}\nnote: Writing a.pdf")).unwrap();
        assert_eq!(alert.matches("U+2077").count(), 1);
        assert!(missing_glyphs("warning: could not represent character \"⁻\"").is_some());
        assert!(
            missing_glyphs("warning: accessing absolute path\nnote: Writing texput.pdf").is_none()
        );
    }

    #[test]
    fn picks_error_lines_and_their_source_lines() {
        let log = "note: Running TeX ...\nerror: paper.tex:5: Undefined control sequence\nnote: done\nerror: halted";
        assert_eq!(
            problems(log),
            vec![
                Problem {
                    text: "error: paper.tex:5: Undefined control sequence".into(),
                    location: Some(("paper.tex".into(), 4)),
                },
                Problem {
                    text: "error: halted".into(),
                    location: None,
                },
            ]
        );
        assert_eq!(problems("a\nb").len(), 2);
        assert_eq!(
            problems("error: chapters/intro.tex:12: Missing $ inserted")[0].location,
            Some(("chapters/intro.tex".into(), 11))
        );
        assert_eq!(
            problems("error: chapters/method:3: Undefined control sequence")[0].location,
            Some(("chapters/method.tex".into(), 2))
        );
        assert_eq!(
            problems("error: something bad happened inside XeTeX")[0].location,
            None
        );
    }
}
