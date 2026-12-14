# Paper Factory

Rust + GPUI 기반의 로컬 중심 논문 작성 데스크톱 앱.

**현재 상태: 최신 Think Tank를 내장해 GitHub 저장소에서 논문 초안을 만들고(새 논문), LaTeX·Markdown 원고를 목차·문법 강조 편집기로 고치고, PDF로 컴파일해 미리 보고, 근거·형식·제출 묶음을 검사합니다. AI 작업은 이 PC의 Claude Code나 Codex가 하고, 수정안은 비교한 뒤 적용합니다.**

## 역할

- **Paper Factory**: 로컬 논문 프로젝트를 열고 편집·저장하고, 컴파일 결과와 AI 변경 내용을 검토하는 앱.
- **[GPUI Deck](https://github.com/andongmin94/gpui-deck)**: 앱에서 사용하는 헤드리스 GPUI UI 기반. 동작·상태·포커스·접근성은 GPUI Deck이, 화면 구성과 스타일은 앱이 맡습니다. 별도 저장소로 유지합니다.
- **[Think Tank](https://github.com/andongmin94/think-tank)**: 연구·집필 스킬. 기존 스킬 구현을 앱 저장소로 복제하지 않습니다.

Overleaf를 웹뷰로 감싸거나 포팅하지 않습니다. Rust와 GPUI로 독립적인 데스크톱 앱을 개발합니다.

## 구현 범위

로컬 LaTeX·Markdown 원고 폴더를 열고, 편집하고, 저장하고, 로컬에서 컴파일해 PDF를 미리 보는 네이티브 앱입니다. 초안 작성·검토·검사는 Think Tank가 정한 절차를 따릅니다.

편집기는 GPUI Deck의 `EditorState`(줄 번호·진단·LSP 연결 지점)를 기반으로 합니다. GPUI Deck에는 파서와 PDF 표시 기능이 없으므로 LaTeX 문법 강조는 이 앱의 하이라이터로, PDF 미리보기는 [hayro](https://github.com/LaurenzV/hayro)(순수 Rust PDF 렌더러)로 구현합니다.

AI 기능은 사용자가 이 PC에 설치하고 로그인한 Claude Code를 공식 헤드리스 모드(`claude -p`, [문서](https://code.claude.com/docs/en/headless.md))로 실행합니다. 앱은 인증 정보를 읽거나 저장하지 않으며, 이 저장소가 개인 구독을 API 이용권으로 바꾸는 것은 아닙니다. Anthropic은 제3자가 자기 앱에 Claude.ai 로그인을 제공하거나 사용자 대신 구독 자격으로 요청을 보내는 것을 허용하지 않으므로([약관](https://code.claude.com/docs/en/legal-and-compliance.md)), 이 앱을 다른 사람에게 배포할 때는 API 키 방식을 따로 검토해야 합니다. Claude Code가 `PATH`와 `~/.local/bin`에 없으면 Windows에서는 Claude 데스크톱 앱에 든 CLI(`%LOCALAPPDATA%\Claude-Data\claude_*\claude-code\*\*\claude.exe` 중 가장 최근 것)를 씁니다. Codex는 같은 방식으로 `codex exec`(읽기 전용 샌드박스, `--ephemeral`, 마지막 답을 `-o` 파일로)를 실행합니다. Codex 데스크톱 앱은 CLI를 `PATH`에 두지 않으므로, `PATH`에 없으면 Windows는 `%LOCALAPPDATA%\OpenAI\Codex\bin\*\codex.exe` 중 가장 최근 것을, macOS는 `/Applications/Codex.app/Contents/Resources/codex`를 씁니다.

Think Tank는 이 저장소에 복제하지 않습니다. 앱이 쓸 때마다 GitHub의 `main` 최신 커밋을 앱 데이터 폴더(Windows `%LOCALAPPDATA%\Paper Factory\think-tank`, macOS `~/Library/Application Support/Paper Factory/think-tank`, Linux `~/.local/share/paper-factory/think-tank`)로 받아 그 실행에만 불러옵니다. 사용자의 `~/.claude/skills`나 `~/.codex/skills`는 건드리지 않습니다. 최신 커밋을 받지 못하면 예전 사본으로 실행하지 않고 실패를 알립니다. Git이 필요합니다. Think Tank 스크립트와 Markdown 컴파일용 Pandoc은 앱 데이터 폴더의 `python` 가상 환경에 Think Tank `requirements.txt`(Pandoc은 `pypandoc_binary`)를 설치해 씁니다. 처음 만들 때만 이 PC의 Python 3이 필요하고, 사용자의 Python 패키지와 `PATH`는 바꾸지 않습니다. 요구 사항이 바뀐 커밋을 받으면 다시 설치합니다. 현재 스킬의 지원 범위를 넘는 전 학문 분야 지원을 선언하지 않습니다. 실시간 공동 편집·교내 인증·클라우드 서비스는 첫 구현에 포함하지 않습니다.

## 현재 기능

- 새 논문(Ctrl/Cmd+N): GitHub 저장소 주소, 투고처(비우면 세 곳을 비교해 고름), 만들 폴더(기본 `문서\Paper Factory\<저장소>-paper`), AI를 고르면 최신 Think Tank의 "저장소 → 초안" 절차를 실행합니다. AI는 그 폴더와 옆의 `<폴더>-bundle`에만 쓰고, 저장소 코드를 실행하거나 게시·제출하지 않습니다. 결과는 원고(`paper.md` 또는 `paper.tex`), `claims.json`, `evidence/`, 투고처 비교, 검토와 한 번의 수정 기록, 제출 묶음입니다. 도구 막대에 지금 단계(저장소 읽기·투고처 비교, 원고 작성, 검토 반영, 제출 묶음; 정해진 파일이 생겼는지로 판단)와 경과 시간이 표시되고 취소할 수 있으며, 끝나면 그 폴더를 열고 검사를 실행합니다. 시작하지 못하고 실패하면 빈 폴더는 지웁니다. 시간이 오래 걸리고 AI 사용량이 많습니다.
- 편집: GPUI Deck `EditorState`(줄 번호, 자동 줄바꿈)로 UTF-8 `.tex`·`.md`·`.bib` 파일을 엽니다. 실행 인자로 경로를 주거나 **열기**(Ctrl/Cmd+O), **폴더 열기**(Ctrl/Cmd+Shift+O)를 씁니다.
- 여러 파일 원고: 파일이 있는 폴더(또는 그 위 두 단계까지에서 이 파일을 `\input`하는 문서가 있는 폴더)를 프로젝트로 보고, `.tex`·`.md`·`.bib`·`.cls`·`.sty` 파일 목록을 보여 줍니다. 폴더를 열면 `paper.tex`·`paper.md`를 먼저 엽니다. Markdown 원고는 그 파일이 기본 문서입니다. 컴파일할 기본 문서는 `% !TEX root = ...` 주석, 현재 파일의 `\documentclass`, 현재 파일을 포함하는 문서, `main.tex` 순서로 고르고 목록에 **기본**으로 표시합니다. 목차에는 `\input`·`\include`·`\bibliography` 대상이 링크로 나오고, 다른 파일로 옮길 때 저장되지 않은 변경이 있으면 먼저 묻습니다.
- 저장: **저장**(Ctrl/Cmd+S), **다른 이름으로 저장**(Ctrl/Cmd+Shift+S). 원래 파일의 줄바꿈(CRLF/LF)과 UTF-8 BOM을 유지하고, 임시 파일에 먼저 쓴 뒤 교체해 저장 실패 시 기존 원고가 남습니다.
- 변경 보호: 창 제목에 `●`로 저장되지 않은 변경을 표시합니다. 변경이 있을 때 다른 파일을 열거나 창을 닫으면 GPUI Deck `AlertDialog`로 저장 / 저장 안 함 / 취소를 묻고, 답할 때까지 편집 입력을 막습니다.
- 화면: GPUI Deck Create의 Base 프리셋(`v1.base.zinc.blue.neutral.pretendard.pretendard.outline.default`)을 씁니다. 상단 도구 막대와 목차 | 원고 | PDF·검사(탭으로 전환) 세 카드로 구성되며, 카드 사이 경계를 끌거나 포커스한 뒤 방향키로 너비를 조절합니다. 목차는 접을 수 있습니다.
- 문법 강조: 명령어, 구조 명령(`\section`, `\begin` 등), 환경 이름, 수식(`$…$`, `\[…\]`), 주석을 색으로 구분합니다. Markdown은 제목, 코드, 수식, 인용(`[@key]`)·링크, 주석·YAML 머리말을 구분하고 `#` 제목으로 목차를 만듭니다.
- 목차: 왼쪽에 `\part`~`\subsubsection` 목록을 수준별로 보여 주고, 누르면 해당 줄로 이동합니다. 입력할 때마다 갱신되고, 커서가 있는 섹션을 강조합니다. 원고 카드 머리에는 커서의 줄·칸을 표시합니다.
- 컴파일: **컴파일**(Ctrl/Cmd+B)은 저장되지 않은 변경을 먼저 저장한 뒤 [Tectonic](https://tectonic-typesetting.github.io/)으로 기본 문서 옆에 PDF를 만듭니다. Tectonic은 `PATH` 또는 `~/.local/tectonic`에서 찾으며, 처음 컴파일할 때 필요한 TeX 패키지를 내려받습니다. Markdown 원고는 앱의 Pandoc이 `--citeproc`과 Tectonic으로 PDF를 만듭니다.
- PDF 미리보기: 화면에 보이는 쪽만 백그라운드에서 렌더링하고 최근 10쪽만 메모리에 둡니다. 쪽 수와 컴파일 시간을 표시하고, 파일을 열 때 옆에 PDF가 있으면 바로 보여 줍니다.
- 배율: 기본은 폭 맞춤이며 **−**/**+**(Ctrl/Cmd+-, Ctrl/Cmd+=)로 25~300% 사이를 조절하고 **폭 맞춤**(Ctrl/Cmd+0)으로 돌아갑니다. 페이지가 창보다 넓으면 가로로 스크롤합니다.
- 컴파일 오류: 마지막으로 성공한 PDF를 그대로 둔 채 위에 오류를 보여 줍니다. 위치가 있는 오류를 누르면 그 파일(다른 장 파일이면 그 파일을 열어)의 해당 줄로 이동합니다.
- AI 수정안(Ctrl/Cmd+K): 선택한 부분 또는 현재 파일 전체와 요청 내용을 Claude Code나 Codex에 보냅니다. 둘 다 설치되어 있으면 요청 창에서 고르고, 고른 쪽을 다음 요청에도 씁니다. Claude Code는 읽기 도구(`Read`, `Glob`, `Grep`)만, Codex는 읽기 전용 샌드박스로 프로젝트 폴더를 읽고 파일을 고치지 않습니다. 돌아온 수정안은 줄 단위 비교로 보여 주고, **원고에 적용**을 누를 때만 편집기에 들어갑니다(실행 취소 가능, 저장은 따로). 요청한 뒤 원고가 바뀌었거나 다른 파일로 옮겼으면 적용하지 않습니다. 작업 중에는 도구 막대에서 취소할 수 있습니다.
- Think Tank 검토: 같은 창에서 현재 파일 검토를 요청합니다. 먼저 최신 Think Tank를 받은 뒤, Claude Code는 그 폴더를 `--plugin-dir`로 이번 실행에만 불러와 `/think-tank:think-tank`로, Codex는 그 폴더의 `SKILL.md`를 읽고 따르도록 지시받아 검토합니다. 결과 첫 줄에 사용한 Think Tank 커밋과 AI가 표시되고, 파일은 만들거나 고치지 않습니다.
- 검사: 오른쪽 카드의 **검사** 탭에서 **검사 실행**을 누르면 최신 Think Tank 스크립트로 확인합니다. AI는 쓰지 않습니다.
  - 근거: `claims.json`이 있으면 각 주장의 원고 인용과 출처 위치·해시가 맞는지(`research_workspace.py evidence`)를 보여 줍니다. 주장이 참인지는 판단하지 않습니다. 주장을 누르면 원고의 그 줄로 이동합니다.
  - 형식: Markdown 원고를 `bundle-plan.json`의 투고처 규칙으로 검사해(`think_tank.py check`) 고칠 것과 사람이 확인할 항목을 보여 줍니다. Think Tank가 LaTeX 원고 검사를 지원하지 않아 LaTeX는 건너뜁니다.
  - 제출 묶음: `<폴더>-bundle/checklist.md`가 있으면 남은 항목을 보여 줍니다.

```sh
cargo run -- path/to/paper.tex
```

## 소스 구성

- `src/main.rs`: 앱 시작, 단축키, 창.
- `src/workspace.rs`: 화면(목차 | 편집기 | 미리보기), 열기·저장·컴파일 흐름, 변경 보호.
- `src/document.rs`: 파일 읽기, 줄바꿈 처리, 안전한 저장.
- `src/latex.rs`: LaTeX 토큰 분석과 목차 추출.
- `src/markdown.rs`: Markdown 토큰 분석과 목차 추출.
- `src/highlight.rs`: 토큰을 GPUI Deck 하이라이터와 색상에 연결.
- `src/compile.rs`: Tectonic 찾기와 실행, 오류 줄과 원고 줄 번호 추출.
- `src/pdf.rs`: PDF 읽기와 쪽 단위 렌더링.
- `src/ui/`: `gpui-deck-cli` 0.0.3으로 설치한 앱 소유 디자인 소스. `preset/`은 Base 프리셋 토큰·글꼴, `recipes/`는 Button·Kbd 레시피입니다. `gpui-deck diff --to src/ui`로 설치 원본과 비교합니다.
- `src/preview.rs`: 미리보기 화면(가상 스크롤, 배율, 오류 목록).
- `src/project.rs`: 프로젝트 폴더의 원고 파일, 기본 문서, `\input`·`\include` 대상 찾기.
- `src/agent.rs`: Claude Code·Codex 찾기와 헤드리스 실행(취소 가능), 수정본 추출, Think Tank 검토와 초안 작성 실행.
- `src/thinktank.rs`: 앱 소유 Think Tank 사본을 GitHub 최신 커밋으로 받기와 커밋 기록.
- `src/toolchain.rs`: 앱 전용 Python 환경, Think Tank 요구 패키지와 Pandoc 준비, 스크립트 실행.
- `src/drafting.rs`: 새 논문 창과 초안 작성 진행·취소.
- `src/checks.rs`: 검사 탭(근거·형식·제출 묶음 체크리스트).
- `src/assistant.rs`: AI 요청 창, 수정안 비교·적용, 검토 결과 창.
- `rust-toolchain.toml`, `Cargo.toml`: GPUI Deck과 같은 Rust 1.99.1, `gpui-pre`/`gpui-pre-platform` =0.3.12, `gpui-deck` =0.0.1.

## 검증 현황

- `cargo fmt`, `cargo clippy --all-targets -D warnings`, `cargo test`(파일 처리·LaTeX·Markdown 분석·오류 추출·프로젝트 탐색·수정본 추출·검사 결과 읽기 등 17건) 통과.
- Windows에서 실행해 확인: 한글이 포함된 CRLF 파일 열기, 편집, 저장(Ctrl+S), 열기·다른 이름으로 저장 파일 대화상자, 확인 창의 저장 / 저장 안 함 / 취소, 확인 창이 떠 있는 동안 편집 입력 차단.
- Windows에서 실행해 확인(Tectonic 0.17.0): 문법 강조, 목차 표시와 줄 이동, `kotex` 한글 원고 컴파일과 PDF 미리보기, 컴파일 실패 시 이전 PDF 유지와 오류 줄 이동, 배율 조절과 가로 스크롤, Base 프리셋 화면, 현재 섹션 강조, 카드 너비 조절(마우스 끌기·방향키), 한글 입력기(Microsoft 한국어 IME)로 "한글" 조합 입력.
- 긴 원고 측정(Windows, 52쪽·160KB `kotex` 원고): 컴파일 2.6초. 전체 쪽 렌더링은 0.2초(릴리스 빌드)지만 이미지가 403MB라 화면에 보이는 쪽만 렌더링하도록 바꿨고, 처음부터 끝까지 스크롤해도 앱 메모리가 약 115~185MB에 머뭅니다. 문법 강조·목차 분석은 1.6MB 원고에서 2ms(릴리스 빌드)입니다.
- Windows에서 실행해 확인(다중 파일): 장 파일을 열면 위 폴더의 `main.tex`를 기본 문서로 찾음, 장 파일에서 컴파일하면 전체 문서 컴파일, 파일 목록·포함 링크로 파일 이동, 장 파일 안 오류(`chapters/method:3`)를 누르면 그 파일의 3번째 줄로 이동.
- Windows에서 실행해 확인(Claude Code 2.1.326): 파일 전체 수정 요청 → 비교 창 → 적용(편집기만 바뀌고 디스크 파일은 그대로), 요청 중 원고를 고친 뒤 적용하면 거부되고 원고 유지, 저장 안 된 새 원고에서 요청하면 안내 메시지.
- Windows에서 실행해 확인(Codex 데스크톱 앱에 든 codex-cli 0.167): 요청 창에서 Codex를 고르면 Codex로 수정안을 받아 비교 창에 보여 줌, 시험 폴더의 파일은 바뀌지 않음. Codex는 한 번 실행에 약 7천 토큰을 썼다고 보고했습니다.
- Windows에서 실행해 확인(최신 Think Tank): 앱 데이터 폴더로 clone한 뒤 다시 받으면 같은 커밋이고 GitHub `main`과 일치(`cargo test -- --ignored latest`), Claude Code가 `--plugin-dir`로 앱 사본에서 스킬을 불러옴(스킬 기준 폴더가 앱 데이터 폴더로 보고됨), 앱에서 Think Tank 검토 결과 창이 커밋·AI 표시와 함께 열림.
- Think Tank 검토(이전 방식): 앱과 같은 명령(`claude -p ... --tools Read,Glob,Grep,Skill`)으로 시험 원고를 검토해 권한 거부 없이 한국어 결과가 오고 파일이 바뀌지 않음을 확인했습니다. 앱 창에서 검토 결과가 표시되는 모습은 확인하지 않았습니다. 시험 비용은 Claude Code가 보고한 기준으로 수정 요청 1회 약 $0.5, 검토 1회 약 $0.9였습니다.
- Windows에서 실행해 확인(앱 Python 환경): 앱 데이터 폴더에 가상 환경을 만들고 Think Tank 요구 패키지를 설치, `think_tank.py doctor`가 원고 검사·Word 내보내기 가능과 Pandoc 3.9를 보고(`cargo test -- --ignored prepare`). Markdown 원고 열기·문법 강조·목차, Pandoc+Tectonic 컴파일(10쪽 초안 9.8초).
- Windows에서 실행해 확인(새 논문, Claude Code, Think Tank `9e5fdf7`): 앱의 새 논문 창에서 공개 저장소 `andongmin94/min-toon`(88KB)으로 초안 작성을 시작해 24분 만에 끝났고, 결과 창이 뜬 뒤 그 폴더의 `paper.md`가 열렸습니다. 결과물은 IEEE Software 피처 원고 초안(미완성 표시, 사람 저자·일부 근거 없음), `claims.json`(주장 36개), 검토·한 번의 수정 기록, 제출 묶음입니다. 비용은 기록하지 않았습니다.
- Windows에서 실행해 확인(검사 탭): 위 초안에서 주장 36개 모두 위치·해시 일치, 형식 검사(ieee-software) 고칠 것 0개·사람 확인 5개·통과 13개, 제출 묶음 체크리스트 표시. SPE LaTeX 원고에서 주장 13개 일치, 형식 검사 건너뜀 안내, 주장을 눌러 원고 299번째 줄로 이동.
- Windows에서 실행해 확인(새 논문, 투고처 IEEE Software, Claude 데스크톱 앱에 든 Claude Code 2.1.337, Think Tank `9e5fdf7`): 공개 저장소 `andongmin94/frontron`으로 19분 만에 초안이 끝났습니다. IEEE Software 피처 원고(약 3,820단어, 미완성 표시), 주장 42개 모두 위치·해시 일치, 형식 검사 고칠 것 0개·사람 확인 5개·통과 13개, 제출 묶음 25개 항목, Think Tank가 만든 DOCX와 Word PDF(6쪽), 앱의 Markdown 컴파일 11쪽 8.6초. 하위 폴더 파일은 파일 목록에 폴더 이름과 함께 표시됩니다. 초안이 끝난 뒤 검사가 자동으로 실행되는 것과 단계 표시는 테스트로만 확인했고 앱 창에서는 보지 않았습니다.
- CI(`.github/workflows/verify.yml`): Linux·Windows·macOS에서 테스트와 빌드, Linux에서 포맷·Clippy. 커밋 `31b96ae`에서 세 운영체제 모두 통과했습니다.
- 확인하지 않음: macOS·Linux에서 창 실행, 다른 한글 입력기, 화면 낭독기, 선택 영역만 고치는 AI 요청, Codex 수정안 적용, Codex로 하는 Think Tank 검토, Codex로 하는 새 논문 초안, macOS의 Codex 앱 경로, Python이 없는 PC에서의 안내.
- 알려진 제약: 렌더링 해상도는 PDF 1pt당 2픽셀로 고정이라 고해상도 화면에서 200%를 넘게 확대하면 흐려질 수 있습니다.

라이선스는 아직 지정하지 않았습니다.

## 저장소

공개 저장소: https://github.com/andongmin94/paper-factory

기본 브랜치는 `main`입니다. 이 저장소는 Paper Factory 데스크톱 앱을 위한 별도 Git 이력으로 시작했으며, 기존 연구·집필 스킬과 이력은 [Think Tank](https://github.com/andongmin94/think-tank)에서 유지합니다.
