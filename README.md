# Paper Factory

연구 질문을 입력해 문헌을 찾고 실험을 검산한 뒤, 근거와 한계가 담긴 논문 초안을 편집하는 Windows 데스크톱 앱입니다. 원고나 투고처가 없어도 시작할 수 있습니다.

| 하고 싶은 일 | 시작할 곳 |
| --- | --- |
| 선행 연구와 인용을 조사하고 실험·검토·초안 작성까지 진행 | [논문 연구](#논문-연구)에서 본문 수와 공개 데이터 허용 여부를 선택합니다. |
| 생성한 Python 코드로 실험하거나 여러 GPU로 장시간 학습 | **논문 연구 → 대규모 연구 → 실험 방식**에서 [Python 또는 CUDA](#python-실험과-cuda-학습)를 선택합니다. |
| 직접 만든 PyTorch 모델 학습, 로컬 LLM의 LoRA·전체 파인튜닝 | **논문 연구 → 대규모 연구 → 실험 방식**에서 [DDP 분산 학습](#ddp-분산-학습)을 선택합니다. 한 PC와 여러 서버를 지원합니다. |
| 구간 적분, 2체·3체 수렴 검증, CSV 분석 | [수치 연구](#수치-연구)에서 조건을 자동 조정하거나 [수동 분석](#수동-분석)에서 실행별 결과를 비교합니다. |
| 기존 LaTeX·Markdown 원고 편집 | [원고 편집기](#논문-작성-기능)에서 PDF 미리보기, 수정안 비교, 근거와 형식 검사를 사용합니다. |

## Windows에서 시작하기

**실행 파일이 있으면 Git·uv·Python·py·pip와 Codex CLI·Claude Code를 미리 설치할 필요가 없습니다.** `paper-factory.exe --research`로 연구 창을 열거나 원고 편집기에서 **연구**를 누르세요. 미저장 원고는 그대로 유지됩니다.

- **AI 교정·검토·초안**은 Codex와 Claude Code 중 고른 도구만 준비합니다. **AI 자율 연구·논문 연구**도 Codex와 Claude Code 중 하나를 고르며, 전송에 동의하고 시작하거나 재개할 때 고른 도구만 준비합니다. Node.js와 npm은 필요 없습니다. [첫 로그인 방법](#ai-도구와-첫-로그인)을 확인하세요.
- **로컬 연구**는 [Think Tank ZIP](https://github.com/andongmin94/think-tank/archive/refs/heads/main.zip)을 풀어 그 폴더를 선택해도 됩니다. 수동·수치 연구는 Git을 설치하지 않습니다.
- **원고 검사·초안·검토**를 시작하면 Git을 확인하고 앱 전용 Think Tank를 받습니다. 기존 Git이 없으면 [Git for Windows의 MinGit](https://github.com/git-for-windows/git/releases/latest) 또는 [macOS·Linux의 dugite-native](https://github.com/desktop/dugite-native/releases/latest) 최신 안정판을 앱 데이터의 `tools/.git-bin`에 설치합니다. 검토만 할 때는 Python을 설치하지 않습니다.
- **Python이 필요한 작업**은 기존 환경을 확인하고 필요하면 [uv 최신 안정판](https://github.com/astral-sh/uv/releases/latest) → Python 3.15.3 → 가상환경 → 작업에 필요한 패키지 순서로 준비합니다. 원고 도구는 앱 데이터의 `tools`, 연구 도구는 직접 선택한 Think Tank 폴더에 둡니다.

처음 내려받을 때는 인터넷과 도구 폴더 쓰기 권한이 필요합니다. 앱은 Windows의 System32 또는 macOS·Linux의 `/usr/bin`에 있는 curl과 tar를 사용합니다. Git·uv와 AI 도구는 공식 SHA-256과 대조한 뒤 설치합니다. 설치된 도구와 사용자 PATH·셸 설정·레지스트리는 변경하지 않습니다.

Git의 최신판 정보는 로그인 없이 GitHub API에서 읽습니다. 이 요청은 [인터넷 주소당 시간당 60회](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api)로 제한되어 회사나 학교에서는 거부될 수 있습니다. 요청에 실패하면 GitHub Desktop이 사용하는 Git 목록([Windows](https://github.com/desktop/dugite-native/blob/main/dependencies.json), [macOS·Linux](https://github.com/desktop/dugite/blob/main/script/embedded-git.json))에서 배포 주소와 SHA-256을 읽습니다. 배포 주소, 파일 이름과 해시는 똑같이 확인하며 하나라도 다르면 설치를 중단합니다. 이 목록의 Git은 최신판보다 조금 늦을 수 있습니다. 그래도 받지 못하면 인터넷 끊김, 횟수 제한, 그 밖의 거부를 구분해 다시 시도할 시점이나 직접 설치하는 방법을 안내합니다.

`UV_OFFLINE=1`로 실행하면 도구를 새로 받지 않고 준비된 환경을 재사용합니다. 외부 AI와 문헌 검색은 별도의 연결과 동의가 필요합니다.

### AI 도구와 첫 로그인

1. 저장한 원고에서 **AI 요청**(Ctrl/Cmd+K)이나 **새 논문**(Ctrl/Cmd+N)을 열면 설치 전에도 두 엔진을 고를 수 있습니다. 하나만 설치돼 있으면 그 엔진을 먼저 보여 주고, 창을 다시 열면 선택을 유지합니다. 창 열기·로컬 계산·원고 검사·기록 조회·재검산은 AI 도구를 설치하지 않습니다.
2. AI 작업을 실행하면 PATH·공식 설치 위치·데스크톱 앱 번들·전용 설치 폴더를 확인합니다. 쓸 수 있는 CLI가 없으면 [OpenAI Codex](https://developers.openai.com/codex/cli) 또는 [Anthropic Claude Code](https://code.claude.com/docs/en/setup)의 최신 정식 배포판을 앱 데이터의 `tools/.agent-bin`에 설치합니다. 버전을 확인하고 그 경로를 바로 사용하므로 셸을 다시 열 필요가 없습니다.
3. 로그인 안내가 나오면 표시된 경로의 명령을 터미널에서 직접 실행한 뒤 작업을 다시 시작하세요. Windows에서 앱이 설치한 경우 아래 두 명령 중 사용할 도구의 명령만 PowerShell에서 실행하세요.

```powershell
& "$env:LOCALAPPDATA\Paper Factory\tools\.agent-bin\codex\bin\codex.exe" login
& "$env:LOCALAPPDATA\Paper Factory\tools\.agent-bin\claude\bin\claude.exe" auth login
```

앱은 CLI의 로그인 상태를 확인합니다. 계정 정보나 키를 저장하지 않고 자동 로그인, 유료 API 전환, 다른 엔진으로 재시도를 하지 않습니다. 실제 AI 요청에는 계정 사용량이 차감될 수 있습니다.

### 소스에서 빌드하기

직접 빌드하려면 Rust 도구 체인을 준비합니다. Git이 없다면 [Paper Factory ZIP](https://github.com/andongmin94/paper-factory/archive/refs/heads/main.zip)을 새 폴더에 풀고 `paper-factory-main`에서 `cargo run --locked -- --research`를 실행하세요. 로컬 연구용으로는 위의 Think Tank ZIP을 따로 풀어 선택합니다.

Git이 있다면 두 저장소의 `main`을 같은 상위 폴더에 받을 수 있습니다.

```sh
git clone --branch main https://github.com/andongmin94/paper-factory.git
git clone --branch main https://github.com/andongmin94/think-tank.git
cd paper-factory
cargo run --locked -- --research
```

Git으로 복제했다면 각 저장소의 `main`에서 `git pull --ff-only`로 업데이트한 뒤 Paper Factory에서 위 실행 명령을 사용합니다. 기존 연구는 `cargo run --locked -- --research "../격자 연구"`처럼 폴더 경로를 붙여 열 수 있습니다.

### 배포용 실행 파일 만들기

Python 3.11 이상에서 `python packaging/release.py`를 실행하면 현재 운영체제용 릴리스 빌드를 만들고, 실행 파일과 라이선스, 외부 구성 요소의 고지를 `target/package`의 ZIP 하나로 묶습니다. 옆의 `.sha256` 파일로 내려받은 ZIP을 확인할 수 있습니다. 실행 파일에는 코드 서명이 없어 Windows가 처음 실행할 때 경고할 수 있습니다.

## 연구 작업공간

1. **새 연구**에서 질문과 가설(선택)을 입력하고 새 폴더의 전체 경로를 적거나 **찾기**로 빈 폴더를 고릅니다.
2. **로컬 Think Tank → 폴더 선택**에서 신뢰하는 [Think Tank](https://github.com/andongmin94/think-tank) 저장소의 루트(`scripts/research.py`가 있는 폴더)를 지정한 뒤 **연구 만들기**를 누릅니다.
3. **논문 연구**에는 로그인한 Codex 또는 Claude Code와 문헌 검색이 필요합니다. **작업할 AI**를 고르고 전송 범위와 한도를 확인한 뒤 허용하면 단계별로 진행합니다. 로컬 계산만 원하면 **수치 연구 → 자동 판별** 또는 **수동 분석**을 선택하세요.

   **작업할 AI**는 Codex가 기본값이며 새 연구 양식과 시작 전 화면에서 바꿀 수 있습니다. 논문 연구와 AI 자율 연구에 함께 적용됩니다. AI를 바꾸면 DDP 통신과 모듈 실행에 대한 동의를 해제합니다. 시작한 연구는 기록에 남은 AI로만 재개하며 도중에 바꿀 수 없습니다. AI 이름이 없는 이전 연구는 Codex로 열리고, 앱이 모르는 AI를 사용한 연구는 열지 않습니다. Claude Code를 지원하지 않는 이전 Think Tank에서는 새 연구를 만들거나 시작하지 않고 업데이트를 안내합니다. Codex로 바꿔 실행하지 않습니다.

연구용 Python은 선택한 Think Tank의 가상환경과 PATH에서 실제 버전을 확인합니다. 3.15.3이 없으면 Think Tank의 `.uv-python`에 Python을 설치하고 `.venv`를 만듭니다. 이때 uv도 없으면 `.uv-bin`에 준비합니다. 기존 폴더가 있으면 `.venv-3.15`, `.venv-3.15.3` 중 비어 있는 이름을 사용합니다. 수동·수치 연구는 표준 라이브러리만 사용합니다.

**열기·재개·재검산**은 설치를 시작하지 않습니다. 기존 연구를 새 PC로 옮겼다면 먼저 **로컬 Think Tank → 연구용 Python 준비**를 누르세요. 기본 환경을 준비한 뒤에는 uv가 PATH에 없어도 수동·수치 연구와 오프라인 재검산을 할 수 있습니다. 연구 데이터 폴더에는 실행 도구를 설치하지 않습니다.

기존 기록은 **연구 열기**에서 `research.json`이 있는 폴더를 고릅니다. **열기만 하면 Python 실행이나 외부 요청이 없습니다.** 연구 창은 지정한 로컬 도구를 사용하며 앱 데이터의 `research` 폴더에 연구별 도구 경로와 스크립트의 SHA-256을 저장합니다. 도구가 바뀌면 내용을 확인한 뒤 **변경**에서 다시 선택하세요. 수치 연구에는 `scripts/autoresearch.py`와 계산 모듈이 필요합니다.

### 논문 연구

1. 새 연구나 기존 연구에서 **논문 연구**를 선택합니다. 수치 연구가 끝난 폴더에도 추가할 수 있습니다. 한 폴더에 논문 연구 한 건을 보관하며 기존 분석과 원고는 유지합니다. 신뢰하는 로컬 Think Tank의 `scripts/scholar.py`, `scripts/_scholar_*.py`와 공통 모듈이 필요합니다. 도구가 바뀌면 코드를 확인하고 **변경**으로 다시 선택하세요. 논문 연구의 지문은 수치 연구와 별도로 확인합니다.
2. **본문 수 상한**은 기본 2편(v2)입니다. 대규모 연구(v3)는 **1편·10편·30편·50편** 중 하나를 고르고 한 편씩 조절합니다. 선택만으로는 실행하지 않습니다. 대규모 연구에는 `scripts/_scholar_large.py`도 필요합니다.

   | 연구 | 저장 본문과 AI 입력 | AI 요청 상한 | 공개 데이터 허용 시 |
   | --- | --- | --- | --- |
   | 기본(v2) | 최대 2편, 합계 28만 자. 설계와 검토에는 전체, 초안과 교정에는 채택한 인용과 주변 문맥을 보냅니다. arXiv는 1편까지입니다. | 10회 | 최대 5천 행을 `scholar.json`에 저장하고 제한된 Python으로 계산합니다. |
   | 대규모(v3) | 1~50편, 편당 28만 자, 총 1,400만 자 이내. 한 번에 5편·합계 28만 자 이내로 본문 전체를 나누어 보내고, 이후 문헌별 요약과 인용을 종합합니다. | 선택 편수 + 10회, 최대 60회 | UTF-8 CSV 한 개, 최대 2 GiB·256열. 별도 행 수 상한은 없습니다. 기본 분석은 로컬 읽기 전용 SQLite입니다. |

   - **대규모 조사 허용 후 시작**은 선택한 상한을 `--paper-limit N`으로 전달합니다. 기본 조사는 고른 AI의 이름이 붙은 **Codex·전문 조사 허용 후 시작** 또는 **Claude Code·전문 조사 허용 후 시작**을 사용합니다. OpenAlex·Crossref에서 문헌·인용을 조사하고 Europe PMC, PMC 공개 클라우드의 JATS XML과 arXiv HTML에서 식별자·판본과 CC BY·CC0 조건을 확인한 본문을 확보합니다. arXiv에는 OpenAlex DOI에서 확인한 공개 ID만 보냅니다. 수집 가능한 본문은 상한보다 적을 수 있습니다.
   - 공개 자료가 필요하면 **대규모·데이터 허용 후 시작** 또는 기본의 **데이터까지 허용 후 시작**을 선택합니다. Python 실험과 DDP의 기본 다층 신경망에서는 이름에 **데이터**가 포함된 버튼을 선택합니다. 사용자 모듈과 로컬 LLM은 공개 CSV 검색과 함께 쓸 수 없습니다. 데이터까지 허용한 경우에만 `--allow-data`로 UCI·Zenodo에서 재사용 가능한 CSV를 찾습니다. 동의나 적합한 자료가 없으면 해당 데이터 실험은 판단을 유보합니다.
   - 공개 서비스에는 검색어와 공개 식별자만 보냅니다. 고른 AI에는 질문, 공개 서지·초록과 본문, 이번 연구의 설계·생성 코드·결과·초안·검토 의견, 공개 데이터 허용 시 설명과 표본 최대 3행을 보냅니다. 기존 원고와 개인 CSV는 첨부하지 않습니다. 민감한 정보는 질문에서 빼세요. 중단된 시도도 사용량에 포함될 수 있습니다. 검색 단계는 연구당 최대 2회이며 한 단계에서 여러 자료를 조회합니다.
3. **진행 기록**에서 확보한 본문 수와 읽은 편수, 요청 수와 종료 사유를 확인합니다. **문헌과 인용**에서 대규모 목록을 5건씩 탐색하고, 인용 방향(인용한 문헌 → 인용된 문헌), 원논문 후보와 근거, 누락 사유, 문헌별 요약과 직접 인용을 봅니다. **인용한 절 읽기**는 해당 구절이 있는 쪽을 열어 강조합니다. **근거와 검토**에서 설계에 채택한 출처와 판단을 확인합니다. 색인과 접근 범위에 따라 원논문을 놓칠 수 있으므로 최초 발표 여부는 별도로 확인하세요. 이전 v2 발췌 연구는 편당 7만 자를 넘을 때 각 절 앞부분만 사용한 당시 범위를 표시합니다.
4. **데이터와 실험**에서 출처·이용 조건, 결측값, 앞 5행과 해시, 두 계산의 지표를 봅니다. 대규모 CSV 원본은 `scholar/dataset.csv` 한 곳에 저장합니다. 앱은 `scholar.json`의 미리보기와 열 유형만 표로 표시하고 CSV를 읽거나 SQL을 실행하지 않습니다. 기본 방식에서는 Think Tank가 전체 행에 대해 `experiment.sql`과 `replicate.sql`을 독립 계산합니다. 임시 SQLite 표를 만들 디스크 여유가 필요합니다. DDP는 `experiment.json`과 `replicate.json`을, 그 밖의 실험은 `experiment.py`와 `replicate.py`를 사용합니다. 대조 결과는 `scholar/results.json`, **논문과 참고문헌**의 탐색적 초안과 서지는 `scholar/paper.md`와 `scholar/references.bib`에 있습니다. 외부 투고는 하지 않습니다.
5. **일시정지**와 창 닫기는 현재 단계 저장 후 적용됩니다. 다시 열면 외부 요청 없이 저장된 기록만 표시합니다. **재개**는 저장된 편수, 데이터 사용 범위와 실험 방식에 다시 동의해야 합니다. 기존 v1 연구는 호환 도구에서 서지·초록 조사 권한만으로 재개합니다. 기본 방식은 완료 직후 또는 **오프라인 재검산**을 누르면 AI 호출과 문헌 검색 없이 로컬 기록과 계산을 대조합니다. 격리 Python과 DDP는 재실행에 별도 동의가 필요합니다. 재검산을 통과한 완료 초안은 **새 편집 창에서 열기**로 독립된 Markdown 원고로 엽니다. 처음 저장할 때는 새 파일 이름을 선택하세요. 연구 원본을 직접 수정하면 재검산에 실패합니다.

#### Python 실험과 CUDA 학습

Windows x64에서 새 CPU·CUDA 실험 또는 DDP 학습을 선택하고 실행을 허용하면, 앱이 필요한 경우 uv를 먼저 설치하고 로컬 Think Tank의 `scripts/bootstrap.py`로 주 서버의 환경을 준비합니다. 장치에 맞는 PyTorch와 의존성을 받으므로 수 GB가 필요할 수 있습니다. Git이 필요한 설치 도구는 기존 Git과 앱 전용 Git을 재사용하며, 둘 다 없으면 Think Tank의 `.git-bin`에 준비합니다. 설치용 `scripts/_git_runtime.py`가 바뀌면 내용을 확인하고 로컬 도구를 다시 선택하세요. 로컬 LLM을 선택한 경우에만 `--llm`을 추가합니다. 도구 선택이나 재개·재검산만으로는 설치하지 않습니다.

직접 준비하거나 다른 서버에서 참여하려면 **Think Tank 루트**에서 장치에 맞춰 다음 명령을 실행하세요.

```powershell
$py = (& .\scripts\bootstrap.ps1 --device cuda | ConvertFrom-Json).python
& $py scripts/setup_experiments.py --device cuda --check --python-version 3.15.3
```

CPU 전용이면 두 명령의 `cuda`를 `cpu`로 바꾸세요. CUDA 환경에서도 CPU 실험이 가능합니다. `--check`는 설치 없이 실험용 Python과 가상환경을 보여 줍니다. GPU 두 장을 점검할 때는 `--training-hours 24 --gpu-ids 0,1`을 추가하세요.

연구를 시작하는 Python과 학습 실행기의 Python은 각각 선택합니다. 재개와 재검산에는 연구에 기록된 실험용 패치 버전까지 맞춰야 합니다. 기존 3.15.2 연구는 실험용 Python 3.15.2를 유지하세요. 이전 3.12 연구는 `setup_experiments.py`에 `--python-version 3.12`를 지정합니다.

**논문 연구 → 본문 수 상한**에서 대규모 연구의 편수를 고르면 **실험 방식**이 나타납니다. **CPU Python 실험** 또는 다음 CUDA 방식 중 하나를 선택합니다. 별도로 선택하지 않으면 기존 제한 계산과 SQL을 사용합니다.

| CUDA 방식 | 실험·독립 검산 각각의 한도 | GPU별 PyTorch 할당기 한도 | RAM 한도 | 최종 가중치 한도 |
| --- | --- | --- | --- | --- |
| CUDA 학습 · 10분 | 600초 | GPU 0 한 장, 40% | 12 GiB | 512 MiB |
| 장시간 CUDA · 단일 / 여러 GPU | 정수 1~168시간 | 선택한 각 GPU에 1~100%, 기본 85% | 64 GiB | 32 GiB |

- GPU 번호는 0~31에서 중복 없이 쉼표로 구분합니다. 빈칸은 `0`입니다. `1,0`을 입력하면 GPU 1이 첫 장치가 됩니다. 선택한 장치가 하나라도 없으면 중단합니다. 메모리 비율은 PyTorch 할당기의 상한이며 실제 사용량과 다를 수 있습니다.
- 예를 들어 `24`, `85`, `0,1`을 입력하면 한 번의 대조에 실험과 독립 검산이 각각 최대 24시간, 합계 최대 48시간 걸릴 수 있습니다. 재시도와 재검산에는 별도의 시간이 듭니다. 체크포인트와 가중치를 보관할 디스크 공간도 필요합니다.
- **장시간 CUDA 허용 후 실행** 또는 **데이터·장시간 CUDA 허용 후 실행**으로 시작합니다. Think Tank는 생성된 두 프로그램을 각각 네트워크 권한이 없는 Windows AppContainer와 Job Object 안에서 실행합니다. 단일 PC의 한 격리 프로세스에서 `TRAINING.parallelize(model)`로 PyTorch DataParallel을 쓰거나 `TRAINING.devices`에 모델을 직접 나눕니다. 여러 서버를 사용하려면 아래 DDP 방식을 선택합니다.
- 고른 AI에는 실험 장치 유형과 지표, 장시간 학습의 시간·메모리 한도와 GPU 개수를 보냅니다. 실제 GPU 번호와 이름, 오류 로그, 가중치는 로컬에 남습니다. 앱은 `_scholar_python.py`, `_scholar_sandbox.py`, 장시간 학습용 `_scholar_training.py` 등 로컬 도구의 변경을 확인합니다.

##### 중지와 재개

일반 **일시정지**와 창 닫기는 현재 단계가 끝날 때까지 기다립니다. 장시간 학습 단계에서는 실행기가 준비되면 **학습 일시정지**로 도중에 중지를 요청할 수 있습니다. 앱은 활성 학습 폴더에 빈 `pause.request` 파일만 새로 만들고 Think Tank가 실행기를 중지합니다. 학습 코드가 `TRAINING.save(step, model, optimizer)`로 저장했다면 일시정지나 시간 초과 후 같은 설정으로 재개할 때 `TRAINING.restore(model, optimizer)`로 마지막 저장분부터 이어갑니다. 저장분이 없으면 해당 코드를 처음부터 실행합니다.

##### 결과와 재검산

**실험 코드와 결과** 또는 **데이터와 실험**에서 두 프로그램의 코드와 시도별 지표, 장치 이름과 순서, 시드, 학습 단계와 파라미터 수를 확인합니다. 대조를 통과한 CUDA 가중치는 `scholar/model.safetensors`에 저장됩니다. 앱은 파일을 열지 않고 경로와 SHA-256만 표시합니다.

**장시간 CUDA 재학습·검산 허용**은 모델 호출과 검색 없이 저장된 각 시도를 **처음부터 다시 학습**합니다. 검산 중에는 학습 일시정지가 지원되지 않습니다. 시작·재개·검산에는 모두 같은 설정을 명시적으로 허용해야 합니다. 예시 설정은 `--python-experiment cuda --training-hours 24 --gpu-memory-percent 85 --gpu-ids 0,1`로 전달됩니다. 짧은 CUDA와 CPU도 별도로 재실행을 허용해야 합니다. 생성된 코드를 직접 실행하지 마세요.

#### DDP 분산 학습

**논문 연구 → 대규모 연구 → 실험 방식 → DDP 분산 학습**을 선택합니다. 한 PC에서 먼저 확인하려면 기본값인 **CPU · Gloo**, 서버 1대, 프로세스 2개, 구현당 1시간으로 시작하세요. 한 대에서는 주소·포트 입력과 서버 간 통신 동의가 표시되지 않습니다.

**학습할 모델**을 고르고 각 서버의 장치와 프로세스 수를 설정합니다. DDP는 프로세스마다 모델 한 벌을 두고 기울기를 동기화합니다. 각 장치에 모델과 학습 상태가 들어가야 합니다. 로컬 LLM은 LoRA와 전체 학습 모두 기본 모델을 FP32로 불러옵니다. 고른 AI가 학습 조건과 평가 방법을 JSON으로 설계하고 Think Tank가 프로젝트 전용 가상환경에서 학습합니다.

| 학습할 모델 | 준비할 입력 | 검증 지표 |
| --- | --- | --- |
| 기본 다층 신경망 | 합성 자료 또는 별도로 허용한 공개 수치형 CSV | 분류 정확도(`accuracy`) 또는 회귀 평균제곱오차(`mse`) |
| 사용자 PyTorch 모듈 | 직접 검토한 `.py` 파일과 필요시 데이터 파일 1개 | 모듈이 정의한 검증 손실의 가중 평균(`loss`) |
| 로컬 LLM · LoRA / 전체 파인튜닝 | Transformers 베이스 모델 폴더와 UTF-8 학습 문서 파일 | 검증 대상 토큰당 평균 음의 로그우도(`loss`) |

**사용자 모듈은 AppContainer 밖에서 서버 사용자 권한으로 실행됩니다.** 파일과 네트워크에 접근할 수 있습니다. 연구 폴더 밖에서 코드를 검토하고 **이번 실행만 모듈 신뢰·허용**을 눌러야 합니다. 앱은 모델이 생성한 코드를 참여 서버에 배포하지 않습니다.

- **사용자 모듈**은 [CNN 예제](https://github.com/andongmin94/think-tank/blob/main/examples/ddp_cnn.py)처럼 한 파일에 `build_model()`과 `build_datasets(data_path)`, `loss(model, batch)`를 정의합니다. 각각 `torch.nn.Module`, 인덱싱 가능한 훈련·검증 데이터셋 쌍, 평균 손실 텐서 또는 `(손실 합계 텐서, 유효 항목 수)`를 반환합니다. 훈련 중에는 전달받은 DDP 래퍼로 순전파합니다. 데이터 파일을 생략하면 `data_path`는 `None`입니다. 배치 구성이 필요하면 `collate_fn(samples)`도 정의합니다.
- **로컬 LLM**은 주 서버에서 새 연구를 시작할 때 학습 라이브러리까지 준비합니다. 추가 서버는 [Think Tank 설치 절차](https://github.com/andongmin94/think-tank#로컬-llm-파인튜닝)에 따라 `--device cpu --llm` 또는 `--device cuda --llm`을 지정하세요. 각 서버에 `config.json`, `tokenizer.json`과 단일 또는 분할 safetensors를 갖춘 비양자화 causal LM이 필요합니다. 베이스 모델 자동 다운로드·원격 코드·pickle은 사용하지 않습니다.
- **LLM 학습 문서**는 한 줄에 하나씩 넣습니다. [JSONL 예제](https://github.com/andongmin94/think-tank/blob/main/examples/ddp_sft.jsonl)처럼 `{"text":"문서"}` 또는 `{"prompt":"질문","completion":"답변"}`도 받습니다. `.jsonl` 확장자는 JSONL로, 나머지는 일반 텍스트로 읽습니다. 문답은 질문과 패딩을 손실 계산에서 제외합니다. 빈 줄을 제외한 1번째, 6번째, 11번째 등 매 다섯 번째 문서를 검증에 사용합니다. 남은 훈련 문서 수는 전체 프로세스 수 이상이어야 합니다. LoRA는 선형층에 rank 8, alpha 16을 적용합니다.

**DDP 학습 허용 후 실행**으로 시작합니다. 로컬 모델에서도 문헌 조사와 설계에는 고른 AI를 사용하며 장치 유형, 백엔드, 서버·프로세스 수, 시간 한도, 학습 방식과 지표를 공유합니다. 경로나 개인 정보는 질문에서 빼세요. Think Tank는 모듈 소스·모델 파일·학습 데이터와 그 경로를 AI나 참여 서버에 보내지 않습니다. 연구 기록에는 입력의 SHA-256과 학습 방식, LLM 문서 형식을 남깁니다. 시작·재개·재검산마다 각 서버에서 내용과 형식이 같은 입력을 다시 선택합니다. 사용자 모듈에는 매번 별도 실행 동의가 필요합니다. 앱은 `_scholar_workload.py`, `_scholar_finetune.py`를 포함한 학습 도구의 변경을 확인합니다.

| 설정 | 선택 기준 |
| --- | --- |
| 장치와 통신 | CPU는 Gloo를 사용합니다. Windows CUDA는 Gloo로 CPU를 거쳐 통신하고 Linux CUDA는 NCCL로 GPU끼리 직접 통신합니다. Windows에서는 NCCL을 선택할 수 없습니다. |
| 규모 | 주 서버 포함 1~32대, 서버당 프로세스 1~32개, 총 2~256개입니다. |
| CUDA | 서버마다 프로세스당 GPU 1장입니다. 0~31의 중복 없는 GPU 번호를 순서대로 지정하거나 비워서 0부터 배정합니다. 각 GPU의 PyTorch 할당기 한도는 1~100%, 기본 85%입니다. |
| 시간 | 실험과 독립 검산 각각 1~168시간입니다. 재시도와 재검산에도 학습 시간이 듭니다. |

##### 서버 여러 대 연결하기

**신뢰하는 격리 사설망에서만 사용하세요.** PyTorch 통신에는 자체 인증과 암호화가 없습니다. 서버 간에 학습 설계와 가중치·체크포인트·기울기 등이 오갑니다. 기본 다층 신경망은 검증된 수치 표도 전송합니다. 앱이 다른 서버에 자동 접속하거나 방화벽을 열지 않습니다.

1. 각 서버에 같은 Think Tank 판본과 동일한 Python·PyTorch·NumPy 버전을 준비합니다. Windows에서는 위의 `bootstrap.ps1`을, Linux에서는 Think Tank 루트에서 `sh scripts/bootstrap.sh --device cpu`를 실행합니다. GPU 학습은 `cpu`를 `cuda`로 바꾸고, 로컬 언어 모델을 쓰려면 `--llm`을 추가합니다. 주 서버의 지정 포트 외에 서버 간 직접 통신도 가능해야 합니다.
2. 주 서버에서 서버 수를 2 이상으로 지정하고 주 서버의 사설 IPv4 주소와 포트(1024~65535)를 입력합니다. `127.0.0.1`은 같은 PC에서 참여 절차를 시험할 때 사용합니다. **이번 실행만 서버 간 통신 허용**을 누른 뒤 **DDP 학습 허용 후 실행**을 선택합니다. 기본 다층 신경망에 공개 CSV가 필요하면 **데이터·DDP 학습 허용 후 실행**을 선택합니다.
3. **DDP 학습과 검산** 단계에 들어가면 각 추가 서버에서 Think Tank 루트를 열고 앱의 **참여 명령**을 실행합니다. 대기 한도는 300초입니다. 주 서버 번호는 0입니다. 추가 서버마다 `--node-rank`를 1부터 서로 다르게 지정합니다. 실험용 Python이 3.12인 연구는 참여 명령에도 `--python-version 3.12`를 붙이세요. 시스템 Python이 없다면 참여 명령의 `python`을 PowerShell에서는 `& $py`로, Linux에서는 설치 결과에 나온 실행 파일 경로(새 환경은 `./.venv/bin/python`)로 바꾸세요. 아래 예시는 CPU 서버 2대에서 각 1개 프로세스를 실행할 때 두 번째 서버에서 쓰는 명령입니다. 주소와 포트는 주 서버 설정에 맞추세요.

```sh
python scripts/ddp_train.py join --node-rank 1 --ddp-device cpu --ddp-backend gloo --ddp-nodes 2 --ddp-workers 1 --training-hours 1 --master-addr 10.0.0.10 --master-port 29500 --allow-ddp-network
```

로컬 모델은 앱이 만든 참여 명령의 꺾쇠 부분을 **각 서버의 로컬 경로**로 바꾸세요. 모듈은 `--ddp-module`과 필요시 `--ddp-data`를 사용합니다. 해당 서버에서도 코드를 검토하고 동의한 경우에만 `--trust-ddp-module`을 직접 추가합니다. LLM은 `--ddp-model`, `--ddp-data`, `--ddp-finetune lora` 또는 `--ddp-finetune full`을 사용합니다.

주소와 포트는 연구 기록과 앱 설정에 저장하지 않으며 모델에도 보내지 않습니다. **참여 명령 복사**를 누르면 둘 다 클립보드에 들어갑니다. 한 번의 참여는 실험과 검산 한 쌍을 처리합니다. 학습 재개·재시도·재검산마다 추가 서버도 다시 참여합니다.

##### 결과 확인과 재학습

- **학습 일시정지**를 누르면 실행기에 중지를 요청합니다. 같은 설정으로 재개하면 마지막 체크포인트부터, 저장분이 없으면 처음부터 학습합니다. 일반 **일시정지**와 창 닫기는 현재 단계가 끝날 때까지 기다립니다.
- **DDP 설계와 결과**에서 `experiment.json`의 직접 평가와 `replicate.json`의 집계 평가를 대조합니다. 실행별 지표·장치·학습 단계, 로컬 입력 해시, 전체 및 학습 가능한 파라미터 수를 확인합니다. 대조를 통과한 가중치는 `scholar/model.safetensors`에 저장되고 앱에는 해시가 표시됩니다. LoRA는 학습한 어댑터만 저장합니다.
- **DDP 재학습·검산 허용**은 저장한 각 시도를 처음부터 다시 실행합니다. AI와 문헌 검색은 호출하지 않습니다. 여러 서버를 사용할 때는 다시 주소와 포트를 입력하고 통신을 허용해야 합니다. 재검산 중에는 학습 일시정지를 지원하지 않습니다.

검증을 마친 LLM은 Think Tank 루트에서 다음 명령으로 새 폴더에 내보낼 수 있습니다. 원래 베이스 모델을 지정하면 LoRA는 PEFT 어댑터, 전체 파인튜닝은 Transformers 모델 폴더를 만듭니다.

```sh
python scripts/ddp_train.py export "../내 연구/scholar" "../내보낸 모델" --ddp-model "../베이스 모델"
```

### 수치 연구

1. **수치 연구 → 자동 판별**에서 **자율 연구 시작**을 누릅니다. 기본 한도는 16회(1~64회), 절대 허용치는 `1e-5`입니다. 지원하는 수치 질문을 판별할 수 없으면 설명을 표시하고 멈춥니다.
   - **두 준위 혼합각** 예시로 “두 준위 혼합각의 격자 오차와 적분 상한 편향을 구분할 수 있을까?”를 입력합니다. 합성 모형에서 관측한 오차에 따라 분할 수 또는 적분 상한을 바꿉니다.
   - **수치 적분**은 `0부터 1까지 exp(-x*x) 적분` 또는 `integrate sin(x) from 0 to pi`처럼 질문에 식과 구간을 씁니다.
   - **CSV 분석**은 파일을 직접 선택합니다. 아래 수동 분석과 같은 형식으로 서로 다른 크기의 관측값을 4개 이상 준비합니다. 마지막 두 점을 예측 검증에 사용합니다. 재개·검산을 위해 입력 파일을 그대로 보관하세요.
2. 앱은 계획을 만든 뒤 한 번에 한 실험씩 실행합니다. **실행 기록**에서 관측과 다음 조건을 고른 이유를 확인하고 다른 단계의 **비교**를 누릅니다. **일시정지**나 창 닫기를 선택하면 현재 단계가 끝나고 멈춥니다. 다시 열면 `autonomy.json`을 읽고 대기합니다. **자율 연구 재개**로 이어갑니다.
3. 완료·판단 유보·한도 도달 시 **최종 보고서 읽기**로 `research-report.md`를 확인합니다. **실험과 결론 재검산**은 기록된 실험을 다시 계산합니다. 한 폴더에 수치 연구 한 건을 보관합니다. 조건을 바꿔 새로 시작하려면 **새 연구**로 별도 폴더를 지정하세요.

#### 2체 수렴 검증

두 입자의 S파 상태를 가우스 기저로 계산하고 에너지와 반지름이 수렴했는지 따로 판정합니다. 퍼텐셜은 `V(r) = a/r + b·r + c·r²`입니다. 외부 AI와 네트워크를 쓰지 않습니다. 필요한 Python이 없으면 시작할 때만 다른 연구와 같은 방식으로 내려받습니다.

**`scripts/convergence.py`가 있는 로컬 Think Tank가 필요합니다.** 2026-12-22부터 공개 `main`에 있습니다. 연구 창은 선택한 폴더를 자동으로 업데이트하지 않으므로, 파일이 없으면 [최신 ZIP](https://github.com/andongmin94/think-tank/archive/refs/heads/main.zip)을 받거나 Git으로 업데이트하세요. 입력칸 위의 **폴더 선택**에서 먼저 고르세요. 고르지 않았거나 파일이 없으면 시작 버튼을 막고 각각 할 일을 표시합니다. 이전에 도구를 선택한 연구는 **변경**에서 다시 선택하세요.

1. **수치 연구 → 2체 수렴 검증**을 선택하고 환산질량, 계수, 처음 폭 범위, 허용치를 입력합니다. ħ = 1인 같은 단위계를 쓰세요. 질량과 에너지가 GeV이면 길이는 GeV⁻¹, 1/r 계수는 단위 없음, r 계수는 GeV², r² 계수는 GeV³입니다. 단위 이름은 표시만 하며 변환하지 않습니다. 비운 계수는 0, 준위는 0(바닥상태), 최대 기저는 24로 계산합니다. 질량, 폭, 허용치는 기본값이 없습니다.
2. **2체 수렴 검증 시작**을 누르면 결과를 `convergence.json`에 저장하고 유보, 미수렴, 수렴 순서로 보여 줍니다. 처음 폭 범위에서 얻은 값이 보고한 값과 허용치보다 크게 다르면 카드에 두 값을 표시합니다. 처음 값은 기저를 끝까지 늘리기 전의 값일 수 있으므로, 이 표시만으로 처음에 수렴해 보였다고 판단하지 마세요. **근거 보기**에서 비교한 계산의 조건과 값을 확인합니다.
3. **같은 조건으로 재검산**은 파일을 바꾸지 않고 다시 계산합니다. 모두 같을 때만 **재검산 일치**로 표시합니다. 이는 물리적으로 옳다는 증명이 아닙니다. 저장할 때와 계산 코드의 버전이 다르면 재검산하지 않고 이유를 알립니다. 저장된 값이 틀렸다는 뜻은 아닙니다.
4. 기존 결과는 덮어쓰지 않습니다. **조건을 바꿔 새 연구**를 누르면 질문과 조건을 새 연구로 옮깁니다. 새 폴더를 정해 연구를 만든 뒤 조건을 고치고 시작하세요.

- 계산 중에는 다른 작업을 시작할 수 없습니다. 창을 닫으면 현재 계산을 저장한 뒤 닫힙니다. 단계가 하나라 일시정지는 없습니다.
- **변분 상한**은 에너지의 위쪽에만 붙습니다. **추정**은 계산 조건을 바꿔 얻은 값이며 참값이 그 범위에 있다고 보장하지 않습니다.
- 파일이 손상되었거나 연구 질문이 다르면 오류를 표시하고 덮어쓰지 않습니다. 같은 폴더의 기존 수치 연구 기록은 계속 볼 수 있습니다. 논문 연구 기록도 있는 폴더는 논문 연구 탭이 먼저 열립니다.

#### 3체 수렴 검증

세 입자의 바닥상태(L = 0)를 계산하고 에너지와 세 쌍의 거리가 수렴했는지 네 가지를 따로 판정합니다. 쌍마다 퍼텐셜 `V(r) = a/r + b·r + c·r²`를 정합니다. 외부 AI와 네트워크를 쓰지 않으며, Python 준비, 저장, 새 연구로 옮기기, 창 닫기는 [2체 수렴 검증](#2체-수렴-검증)과 같습니다.

**`scripts/three_body_convergence.py`가 있는 로컬 Think Tank가 필요합니다.** 2026-12-22부터 공개 `main`에 있습니다. 이전에 받은 폴더에 파일이 없으면 [최신 ZIP](https://github.com/andongmin94/think-tank/archive/refs/heads/main.zip)을 받거나 Git으로 업데이트한 뒤 다시 선택하세요. 이 파일이 없는 Think Tank를 고르면 3체 시작과 재검산만 막고 이유를 표시합니다. 2체 수렴 검증은 그대로 쓸 수 있습니다.

1. **수치 연구 → 3체 수렴 검증**을 선택하고 세 질량, 쌍별 계수, 처음 폭 범위, 허용치를 입력합니다. 원자핵처럼 움직이지 않는다고 볼 입자는 질량 옆의 **무한대**를 누르세요. 한 입자만 고를 수 있습니다. 비운 계수는 0, 최대 기저는 120, 난수 시드는 1로 계산합니다. 거리 허용치는 세 거리에 똑같이 적용합니다.
2. 세 입자의 질량과 퍼텐셜이 모두 같으면 대칭인 공간 상태가 맞는지 묻습니다. 스핀이 없는 같은 보손 셋에는 맞지만 스핀 1/2인 같은 입자 셋에는 맞지 않습니다. 미리 선택해 두지 않으며, 질량이나 계수를 바꾸거나 새 연구로 옮기면 다시 확인해야 합니다. 두 입자만 같으면 서로 바꿔도 그대로인 상태로 가정하고 결과에 표시합니다.
3. **3체 수렴 검증 시작**을 누르면 결과를 `three-body-convergence.json`에 저장합니다. 보통 몇 초 걸리고, 최대 기저를 크게 하면 1분쯤 걸릴 수 있습니다. 앱은 계산 시간을 제한하지 않습니다.
4. **같은 조건으로 재검산**의 결과는 다음과 같이 구분합니다.

| 표시 | 뜻 |
| --- | --- |
| 재검산 일치 | 모든 값이 같습니다. |
| 반올림 범위에서 일치 | 계산 환경이 달라 일부 값의 끝자리만 다를 수 있습니다. 판정과 조건은 같습니다. |
| 확인하지 못했습니다 | 환경이 달라 다른 계산 경로를 따랐습니다. 저장된 결과가 틀렸다는 뜻은 아닙니다. 표시된 저장 환경에서 다시 재검산하세요. |
| 오류 | 내용이 다르거나 파일을 읽지 못했습니다. |

- **에너지가 수렴해도 세 입자가 묶인 상태라는 뜻은 아닙니다.** 한 입자가 떠난 뒤 남는 쌍의 에너지보다 낮은지 따로 비교하세요. 떠나는 입자까지의 거리는 폭을 넓힐수록 커져 미수렴으로 남습니다.
- 한 폴더에 2체와 3체 결과가 모두 있으면 둘 다 보여 주고 재검산도 따로 합니다. 앱에서는 수렴 결과가 있는 폴더에 다른 수렴 검증을 새로 시작할 수 없으므로 새 연구를 만드세요.

#### 추가 검산과 원고 작성

이미 계산한 2체·3체 연구에서 **추가 검산과 원고 작성**을 엽니다. `scripts/refinement.py`가 있는 로컬 Think Tank가 필요합니다. 스크립트가 바뀐 경우 **변경**에서 도구 폴더를 다시 선택하세요.

1. **로컬 1회** 또는 **로컬 최대 2회**로 기존 계산을 재현하고 미해결 항목이 남으면 기저 폭을 조정합니다. 물리량별로 다른 계산의 좋은 값만 모으지 않습니다. 기존 수렴 항목을 모두 유지하면서 새 항목을 더 해결한 단계만 채택하며, 서로 모순되는 항목은 보류합니다. 새 기록은 원본 옆의 `two-body-refinement.json` 또는 `three-body-refinement.json`에 한 번 저장합니다.
2. **조건부 Codex 허용 · 최대 1회**도 두 번까지 추가 계산합니다. 첫 추가 계산이 8초 이상 걸리고 다음 후보가 여럿일 때만 로그인한 Codex로 수치 조건, 관측 변화와 후보를 보냅니다. 질문과 원고는 제외합니다. 로컬 버튼을 누르면 모델 요청이 없습니다.
3. **추가 검산 기록 확인**으로 계산과 채택 단계를 다시 검증합니다. 추가 기록이 없으면 **같은 조건으로 재검산**을 사용합니다. 별도로 아래의 **조건 비교 재검산**도 마치면 해석해가 있는 모형의 계산값과 해석값을 대조해 원고에 싣습니다. 재검산은 저장된 선택을 사용하고 모델을 호출하지 않습니다.
4. **검산 결과로 원고 열기**를 누르면 결과표와 판정 근거, 해석의 한계, 기록 식별값을 새 Markdown 창에서 편집할 수 있습니다. 원고는 새 이름으로 저장하세요. **채택한 폭으로 새 연구**에서 그 범위를 이어받아 다른 조건을 시험할 수도 있습니다.

#### 2체·3체의 다음 계산 비교

저장한 수렴 결과의 **다음 계산 비교**에서 처음 두 번의 계산을 보고 기저 폭을 고르는 방식을 시험할 수 있습니다. `scripts/basis_selection.py`가 있는 로컬 Think Tank를 지정하세요. 이미 설정한 폴더에 새 스크립트를 추가했다면 **변경**에서 다시 선택합니다.

- **고정 규칙으로 비교**는 기존 검산과 관측 거리를 이용한 규칙을 로컬에서 실행합니다.
- **Codex 1회 전송 후 비교**는 두 방식에 Codex의 선택을 더합니다. 로그인한 Codex에 수치 조건, 예비 계산값과 후보를 한 번 보냅니다. 원고나 연구 질문은 보내지 않습니다. 수렴 판정은 세 방식 모두 Think Tank의 계산기가 맡습니다.
- **행렬 원소**와 **전체 시간**을 바꿔 보고, 해석해가 있으면 허용치 대비 **최대 오차**도 확인하세요. 전체 시간은 각 방식에 걸린 시간이며 Codex 대기를 포함합니다. **과정 보기**에서 계산 순서를 확인하고, 폭을 변경한 경우 **이 폭으로 새 연구**에서 해당 범위를 복사해 수정할 수 있습니다. 새 연구를 만드는 것만으로 계산을 실행하거나 AI 사용에 동의하지 않습니다.
- 비교는 문제당 한 번만 `two-body-selection.json` 또는 `three-body-selection.json`에 저장합니다. 원래 결과를 유지하며 다른 방식을 시도하려면 새 연구가 필요합니다. **조건 비교 재검산**은 저장한 선택으로 수치를 다시 계산합니다. 외부 요청이 없으며 소요 시간과 사유는 당시의 기록입니다.

#### AI 자율 연구 선택

**자동 판별**은 로컬 계산만 사용합니다. **AI 자율 연구**를 직접 선택하면 **작업할 AI**와 전송 범위, 한도를 표시합니다. ChatGPT로 로그인한 Codex 또는 Claude 계정으로 로그인한 Claude Code를 사용합니다. 앱은 연구에 선택한 Think Tank의 `.agent-bin`도 확인하며, 허용한 연구 명령에만 고른 AI의 실행 폴더를 우선 전달합니다. `scripts/_codex_study.py`나 `scripts/_agent_cli.py` 등이 바뀌면 변경을 확인하고 Think Tank를 다시 선택하세요. 사용자나 시스템의 `PATH`는 변경하지 않습니다. 예시 질문은 “0≤x≤1에서 x³+x가 1에 도달하는 지점을 수치적으로 추정하고 다른 방식으로 검증해 줘.”입니다.

- 고른 AI의 이름이 붙은 **사용 허용 및 시작** 또는 **사용 허용 및 재개**를 누른 경우에만 연구 질문과 이번 설계·계산 요약을 그 AI에 보냅니다. 원고·CSV·개인 파일을 첨부하지 않습니다. 질문에 민감한 정보를 넣지 마세요.
- 계획 1회와 로컬 실험 최대 3건의 증거 검토에 계정 요청을 총 4회까지 사용합니다. 중단된 요청도 예산에 포함될 수 있습니다. 유료 API나 다른 제공자로 자동 전환하지 않습니다.
- **오프라인 재검산**은 저장된 모델 판단을 사용해 로컬 실험을 다시 계산합니다. 추가 모델 호출이 없으며 가설과 해석의 타당성은 별도로 검토해야 합니다.

### 수동 분석

1. **수치 예제 실행**은 중점법으로 0부터 1까지 x²을 적분하고 1/3과 비교합니다. **CSV 선택 후 분석**은 `size,value` 헤더가 있는 UTF-8 파일을 받습니다. `size`는 중복 없는 양의 정수(`u64`), `value`는 유한한 실수입니다. 절대 허용치를 입력하면 예제에서는 기준값과의 오차에, CSV에서는 인접 값의 변화에 적용합니다. CSV의 변화량만으로 참오차를 확정할 수 없습니다.
2. **실행 기록**에서 한 실행을 선택하고 다른 실행의 **비교**를 누릅니다. 같은 축의 그래프, 크기별 값, 결론, 다음 실험을 비교합니다. 표의 `—`는 해당 크기의 값이 없다는 뜻입니다. **새로고침**은 CLI에서 추가한 실행도 읽습니다.
3. 코드 해시가 기록된 실행은 **저장된 실행 검증**으로 다시 계산합니다. CSV는 이때 저장된 수치만 확인합니다. **원본 CSV 대조**에서 원래 파일을 선택하면 해시와 입력값도 대조합니다.
4. 검증 후 **검산 결과로 원고 열기**를 누릅니다. 원고에 원본까지 대조했는지 명시합니다. 자동 연구도 보고서를 완성하고 오프라인 재검산을 마치면 새 원고에서 관측과 판단 근거를 편집할 수 있습니다. 기록이 바뀌면 다시 확인해야 합니다.

Think Tank의 `python scripts/mixing_angle.py "../혼합각 예제"`가 만든 연구도 열 수 있습니다. 두 CSV는 서로 다른 적분 상한을 사용한 합성 계산입니다. CSV 표시는 입력 형식만 나타냅니다. 내장 예제와 합성 계산은 실제 측정이나 기게재 논문의 결과 재현을 입증하지 않습니다.

## 논문 작성 기능

한글이 포함된 Markdown을 Windows에서 PDF로 만들면 설치된 맑은 고딕과 Cambria를 함께 사용합니다. 원고에서 주 글꼴을 직접 설정한 경우 그 설정을 유지합니다. Tectonic이 누락 문자를 보고하면 PDF 위에 경고를 표시합니다. 첫 변환에는 TeX 패키지 다운로드가 필요할 수 있습니다.

- 새 논문(Ctrl/Cmd+N): GitHub 저장소 주소, 투고처(비우면 세 곳을 비교해 고름), 만들 폴더(기본 `문서\Paper Factory\<저장소>-paper`), AI를 고르면 최신 Think Tank의 "저장소 → 초안" 절차를 실행합니다. AI는 그 폴더와 옆의 `<폴더>-bundle`에만 쓰고, 저장소 코드를 실행하거나 게시·제출하지 않습니다. 결과는 원고(`paper.md` 또는 `paper.tex`), `claims.json`, `evidence/`, 투고처 비교, 검토와 한 번의 수정 기록, 제출 묶음입니다. 도구 막대에 지금 단계(저장소 읽기·투고처 비교, 원고 작성, 검토 반영, 제출 묶음; 정해진 파일이 생겼는지로 판단)와 경과 시간이 표시되고 취소할 수 있으며, 끝나면 그 폴더를 열고 검사를 실행합니다. 시작하지 못하고 실패하면 빈 폴더는 지웁니다. 시간이 오래 걸리고 AI 사용량이 많습니다.
- 편집: GPUI Deck `EditorState`(줄 번호, 자동 줄바꿈)로 UTF-8 `.tex`·`.md`·`.bib` 파일을 엽니다. 실행 인자로 경로를 주거나 **열기**(Ctrl/Cmd+O), **폴더 열기**(Ctrl/Cmd+Shift+O)를 씁니다.
- 원고 창의 **찾기**(Ctrl/Cmd+F)는 현재 문서에서 대소문자를 구분해 입력한 문자열을 찾습니다. Enter로 다음 위치, Shift+Enter로 이전 위치를 봅니다. **바꾸기**(Windows·Linux Ctrl+H, macOS Cmd+Shift+F)에서 하나 또는 모두 바꾸고 Esc로 닫습니다. 모두 바꾸기도 편집기에서 한 번에 실행 취소할 수 있습니다. 좁은 창에서는 경로와 단축키 안내를 줄여 작업 버튼을 유지합니다.
- 여러 파일 원고: 파일이 있는 폴더(또는 그 위 두 단계까지에서 이 파일을 `\input`하는 문서가 있는 폴더)를 프로젝트로 보고, `.tex`·`.md`·`.bib`·`.cls`·`.sty` 파일 목록을 보여 줍니다. 폴더를 열면 `paper.tex`·`paper.md`를 먼저 엽니다. Markdown 원고는 그 파일이 기본 문서입니다. 컴파일할 기본 문서는 `% !TEX root = ...` 주석, 현재 파일의 `\documentclass`, 현재 파일을 포함하는 문서, `main.tex` 순서로 고르고 목록에 **기본**으로 표시합니다. 목차에는 `\input`·`\include`·`\bibliography` 대상이 링크로 나오고, 다른 파일로 옮길 때 저장되지 않은 변경이 있으면 먼저 묻습니다.
- **저장**(Ctrl/Cmd+S)은 줄바꿈(CRLF/LF)과 UTF-8 BOM을 유지합니다. 임시 파일을 새로 만들어 쓴 뒤 교체 직전에 디스크의 원고와 마지막으로 읽거나 저장한 원고를 대조합니다. 외부에서 변경하거나 삭제한 파일이면 저장을 멈춥니다. **다른 이름으로 저장**(Ctrl/Cmd+Shift+S)으로 편집 내용을 보존할 수 있습니다.
- 변경 보호: 창 제목에 `●`로 저장되지 않은 변경을 표시합니다. 변경이 있을 때 다른 파일을 열거나 창을 닫으면 GPUI Deck `AlertDialog`로 저장 / 저장 안 함 / 취소를 묻고, 답할 때까지 편집 입력을 막습니다.
- 화면: GPUI Deck Create의 Base 프리셋(`v1.base.zinc.blue.neutral.pretendard.pretendard.outline.default`)을 씁니다. 상단 도구 막대와 목차 | 원고 | PDF·검사(탭으로 전환) 세 카드로 구성되며, 카드 사이 경계를 끌거나 포커스한 뒤 방향키로 너비를 조절합니다. 목차는 접을 수 있습니다.
- 문법 강조: 명령어, 구조 명령(`\section`, `\begin` 등), 환경 이름, 수식(`$…$`, `\[…\]`), 주석을 색으로 구분합니다. Markdown은 제목, 코드, 수식, 인용(`[@key]`)·링크, 주석·YAML 머리말을 구분하고 `#` 제목으로 목차를 만듭니다.
- 목차: 왼쪽에 `\part`~`\subsubsection` 목록을 수준별로 보여 주고, 누르면 해당 줄로 이동합니다. 입력할 때마다 갱신되고, 커서가 있는 섹션을 강조합니다. 원고 카드 머리에는 커서의 줄·칸을 표시합니다.
- 컴파일: **컴파일**(Ctrl/Cmd+B)은 저장되지 않은 변경을 먼저 저장한 뒤 [Tectonic](https://tectonic-typesetting.github.io/)으로 기본 문서 옆에 PDF를 만듭니다. Tectonic은 `PATH` 또는 `~/.local/tectonic`에서 찾으며, 처음 컴파일할 때 필요한 TeX 패키지를 내려받습니다. Markdown 원고는 앱의 Pandoc이 `--citeproc`과 Tectonic으로 PDF를 만듭니다.
- PDF 미리보기: 화면에 보이는 쪽만 백그라운드에서 렌더링하고 최근 10쪽만 메모리에 둡니다. 쪽 수와 컴파일 시간을 표시하고, 파일을 열 때 옆에 PDF가 있으면 바로 보여 줍니다.
- 배율: 기본은 폭 맞춤이며 **−**/**+**(Ctrl/Cmd+-, Ctrl/Cmd+=)로 25~300% 사이를 조절하고 **폭 맞춤**(Ctrl/Cmd+0)으로 돌아갑니다. 페이지가 창보다 넓으면 가로로 스크롤합니다.
- 컴파일 오류: 마지막으로 성공한 PDF를 그대로 둔 채 위에 오류를 보여 줍니다. 위치가 있는 오류를 누르면 그 파일(다른 장 파일이면 그 파일을 열어)의 해당 줄로 이동합니다.
- AI 수정안(Ctrl/Cmd+K): 선택한 부분 또는 현재 파일 전체와 요청 내용을 Claude Code나 Codex에 보냅니다. 요청 창에서 고른 엔진을 다음 요청에도 씁니다. Claude Code는 읽기 도구(`Read`, `Glob`, `Grep`)만, Codex는 읽기 전용 샌드박스로 프로젝트 폴더를 읽고 파일을 고치지 않습니다. 돌아온 수정안은 줄 단위 비교로 보여 주고, **원고에 적용**을 누를 때만 편집기에 들어갑니다(실행 취소 가능, 저장은 따로). 요청한 뒤 원고가 바뀌었거나 다른 파일로 옮겼으면 적용하지 않습니다. 작업 중에는 도구 막대에서 취소할 수 있습니다.
- Think Tank 검토: 같은 창에서 현재 파일 검토를 요청합니다. 먼저 최신 Think Tank를 받은 뒤, Claude Code는 그 폴더를 `--plugin-dir`로 이번 실행에만 불러와 `/think-tank:think-tank`로, Codex는 그 폴더의 `SKILL.md`를 읽고 따르도록 지시받아 검토합니다. 결과 첫 줄에 사용한 Think Tank 커밋과 AI가 표시되고, 파일은 만들거나 고치지 않습니다.
- 검사: 오른쪽 카드의 **검사** 탭에서 **검사 실행**을 누르면 최신 Think Tank 스크립트로 확인합니다. AI는 쓰지 않습니다.
  - 근거: `claims.json`이 있으면 각 주장의 원고 인용과 출처 위치·해시가 맞는지(`research_workspace.py evidence`)를 보여 줍니다. 주장이 참인지는 판단하지 않습니다. 주장을 누르면 원고의 그 줄로 이동합니다.
  - 형식: Markdown 원고를 `bundle-plan.json`의 투고처 규칙으로 검사해(`think_tank.py check`) 고칠 것과 사람이 확인할 항목을 보여 줍니다. Think Tank가 LaTeX 원고 검사를 지원하지 않아 LaTeX는 건너뜁니다.
  - 제출 묶음: `<폴더>-bundle/checklist.md`가 있으면 남은 항목을 보여 줍니다.

```sh
cargo run --locked -- path/to/paper.tex
```

### 원고 편집기의 기술 구성과 외부 도구

Paper Factory는 Rust와 [GPUI Deck](https://github.com/andongmin94/gpui-deck)을 사용합니다. 화면 구성과 스타일은 앱에서 관리합니다. 편집기는 GPUI Deck의 `EditorState`(줄 번호·진단·LSP 연결 지점)를 기반으로 합니다. GPUI Deck에는 파서와 PDF 표시 기능이 없으므로 LaTeX 문법 강조는 이 앱의 하이라이터로, PDF 미리보기는 [hayro](https://github.com/LaurenzV/hayro)(순수 Rust PDF 렌더러)로 구현합니다.

원고 작업은 [Claude Code 헤드리스 모드](https://code.claude.com/docs/en/headless.md)(`claude -p`) 또는 `codex exec --ephemeral`로 실행합니다. Windows에서는 Claude 데스크톱 앱과 Codex Store 앱의 번들도 확인합니다. macOS에서는 사용자와 시스템의 Applications 폴더에서 Codex 앱을 찾습니다. 재배포할 때는 [Claude Code 이용 조건](https://code.claude.com/docs/en/legal-and-compliance.md)을 확인하세요.

Think Tank는 이 저장소에 복제하지 않습니다. 온라인에서 원고 편집기의 초안 작성·검토·검사를 실행하면 GitHub의 `main` 최신 커밋을 앱 데이터 폴더(Windows `%LOCALAPPDATA%\Paper Factory\think-tank`, macOS `~/Library/Application Support/Paper Factory/think-tank`, Linux `~/.local/share/paper-factory/think-tank`)로 받아 그 실행에만 불러옵니다. 사용자의 `~/.claude/skills`나 `~/.codex/skills`는 건드리지 않습니다. 원격 주소가 다르거나 사본에 수정한 파일이 있으면 덮어쓰지 않고 중단합니다. `UV_OFFLINE=1`이면 원격 조회 없이 기존 사본을 검사해 사용합니다. Git 경로와 HTTPS 도우미 설정은 필요한 자식 프로세스에만 전달합니다.

원고 검사·초안 작성·Markdown 컴파일에는 앱 전용 Python 환경과 Pandoc을 사용합니다. uv로 설치하면 Windows 기준 `%LOCALAPPDATA%\Paper Factory\tools` 아래에 Python과 가상환경을 두므로 Think Tank를 갱신해도 유지됩니다. 앱은 Think Tank의 `requirements.txt`를 설치하고 요구 사항이 바뀔 때 갱신합니다. 앱의 원고 작업은 전용 가상환경에 포함된 Pandoc의 실제 경로를 확인하고, 오프라인 변환에도 같은 파일을 사용합니다. PC에 설정된 `PYPANDOC_PANDOC`과 PATH는 그대로 둡니다.

기존 앱 환경과 설치된 Python 3.15.3도 계속 사용할 수 있습니다. 새 설치 없이 실행할 때는 다른 3.15.x, 이후 3.11 이상을 찾습니다. 기존 pip 경로에서는 명시적인 버전 비호환만 호환 환경을 시도합니다. uv 설치 실패나 연결·권한 오류로 임의로 버전을 낮추지 않습니다. 초안과 검사 결과에는 실제 패치 버전을 표시합니다.

현재 스킬의 지원 범위를 넘는 전 학문 분야 지원을 선언하지 않습니다. 실시간 공동 편집·교내 인증·클라우드 서비스는 첫 구현에 포함하지 않습니다.

## 소스 구성

- `src/main.rs`: 앱 시작, 단축키, 창.
- `src/workspace.rs`: 화면(목차 | 편집기 | 미리보기), 열기·저장·컴파일 흐름, 변경 보호.
- `src/convergence.rs`와 `src/convergence/`는 2체·3체 수렴 검증과 폭 비교의 입력을 확인하고 로컬 스크립트를 실행·재검산하며 저장된 판정을 읽습니다.
- `src/research.rs`, `src/autonomy.rs`, `src/scholar.rs`, `src/scholar/ddp.rs`는 연구 기록과 도구 설정을 읽고 로컬 CLI를 호출합니다. `src/research_window.rs`와 `src/research_window/`는 연구 창과 단계별 실행을, `src/trend.rs`는 그래프와 비교 표를 담당합니다.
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
- `src/toolchain.rs`와 `src/toolchain/`은 Git·uv·Python과 선택한 AI 도구를 확인하고 앱과 연구의 전용 환경, 의존성, Pandoc을 준비합니다.
- `src/drafting.rs`: 새 논문 창과 초안 작성 진행·취소.
- `src/checks.rs`: 검사 탭(근거·형식·제출 묶음 체크리스트).
- `src/assistant.rs`: AI 요청 창, 수정안 비교·적용, 검토 결과 창.
- `rust-toolchain.toml`, `Cargo.toml`: GPUI Deck과 같은 Rust 1.99.1, `gpui-pre`/`gpui-pre-platform` =0.3.12, `gpui-deck` =0.0.1.

## 검증 현황

숨긴 Windows 편집 창에서 한글, 이모지, 대소문자가 섞인 원고로 찾기와 이동, 일치 항목이 없을 때 원본 유지, 하나·모두 바꾸기와 실행 취소를 확인했습니다. 실제 키보드로 한글을 조합하는 과정은 이 검사에 포함하지 않았습니다.

Windows 로컬에서 2체·3체의 추가 계산, 저장된 선택 재검산, 원고 생성, 잘못된 채택 단계와 변경된 CSV 거부를 확인했습니다. 숨긴 실제 앱 창에서 2체 문제의 해석값을 대조한 뒤 원고를 저장했습니다. Pandoc 3.9와 Tectonic 0.17.0으로 만든 한 쪽 PDF에서 한글, 수치, 결과표 두 개를 확인했습니다. 조건부 Codex 경로의 실제 계정 요청과 다른 운영체제에서 이번 변경은 확인하지 않았습니다.

Windows에서 `cargo fmt --all -- --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`, `cargo build --locked`로 검사합니다. [GitHub Actions](https://github.com/andongmin94/paper-factory/actions/workflows/verify.yml)는 Windows·macOS·Linux에서 빈 도구 검색 경로와 기존 uv를 사용하는 경로를 나눠 검사합니다. 3체 수렴 검증을 포함한 커밋 `7d251da`는 [세 운영체제에서 모두 통과](https://github.com/andongmin94/paper-factory/actions/runs/51073205430)했습니다. GitHub API를 쓰지 않는 예비 경로의 Git 설치도 포함합니다.

| 검사 대상 | 확인한 범위 |
| --- | --- |
| 다음 계산 비교 | Windows의 숨긴 연구 창에서 로컬 Think Tank로 2체·3체 조건을 비교하고 재검산했습니다. 공개 헬륨 예제는 같은 창의 실행 함수를 통해 Codex를 한 번 호출하고 저장된 선택을 오프라인으로 검산했습니다. 별도로 20문제의 기록을 열고 두 크기로 비교 화면을 출력했습니다. 작은 창에서 시간·오차 전환과 선택한 범위를 새 연구로 옮기는 버튼을 자동으로 눌러 확인했습니다. 다른 운영체제와 사용자 직접 조작은 확인하지 않았습니다. |
| AI 도구 설치 | Windows x64에서 Codex·Claude·Node.js·npm이 없는 PATH와 한글·공백이 있는 임시 폴더로 Codex 0.179.0과 Claude Code 2.1.353의 실제 다운로드, SHA-256, `--version`, 오프라인 재사용을 확인했습니다. Codex의 검색·샌드박스 도우미도 확인했습니다. 로그인과 AI 요청은 실행하지 않았습니다. |
| 연구 AI 선택 | Codex와 Claude Code의 인자 전달, 이전 기록 열기, 저장된 AI로만 재개, 모르는 AI 거부와 이전 Think Tank 차단을 검사했습니다. Windows에서는 창을 숨긴 채 최소 너비에서 선택 버튼을 누르고 동의가 해제되는지 확인했습니다. 시작·재개·검산은 AI를 호출하지 않는 대역 스크립트로 확인했습니다. 실제 Claude Code 연구와 로그인 안내 화면은 확인하지 않았습니다. |
| 첫 설치와 재사용 | Windows x64에서 PATH에 Git·uv·Python·py·pip가 없는 상태로 MinGit 2.56.1.windows.2, uv 0.14.0, Python 3.15.3과 Pandoc 3.9를 설치했습니다. [Think Tank `7963787`](https://github.com/andongmin94/think-tank/commit/796378716c09b5547a0b237ea373546128cec88d)을 HTTPS로 복제·갱신해 원격 `main`과 일치함을 확인했습니다. 원격 연결을 막은 뒤 `doctor`가 통과했고 Git·uv·Python 실행 파일의 해시도 같았습니다. |
| 내려받기 거부 | 이 PC의 가짜 서버와 실제 curl로 횟수 제한, 그 밖의 거부, 프록시 거부, 끊긴 연결을 재현해 안내를 구분하고 받다 만 파일을 지우는지 검사했습니다. 주소·이름·해시가 다른 목록은 거부합니다. Windows x64에서는 API를 쓰지 않고 실제 MinGit 2.56.1.windows.1을 설치했습니다. GitHub Actions의 Windows·macOS·Linux에서도 같은 경로의 설치가 통과했습니다. 이 PC에서 설치하지 않은 플랫폼은 실제 목록의 주소와 이름을 확인했습니다. GitHub의 실제 횟수 제한 응답은 시험하지 않았습니다. |
| Git 없는 로컬 연구 | 앱 데이터가 없는 환경에서 합성 입력으로 수동 연구 2건과 자율 수치 연구 4건을 재검산했습니다. 앱과 연구 도구 폴더에 Git을 설치하지 않았습니다. |
| 기존 도구와 변환 | 공용 Git 2.56.0.windows.4가 설치된 경우 앱이 이를 우선 사용했고 실행 파일의 해시도 그대로였습니다. [Think Tank `60c542d`](https://github.com/andongmin94/think-tank/commit/60c542db6426b4ad505cc2b5f32328d290b3c28a)으로 원고 패키지 7개의 호환성을 확인하고, Pandoc 3.9로 한글 합성 원고를 DOCX로 변환해 제목과 수치 0.125를 다시 읽었습니다. |
| 학습 선택과 검산 | uv와 Python이 없는 검색 경로에서 대역 CLI로 CPU·CUDA·DDP와 로컬 LLM의 실행 동의·재개·검산을 확인했습니다. 이 검사는 모델을 호출하거나 학습하지 않습니다. |
| CPU·LLM 설치 | Windows에서 Rust 통합 테스트로 `bootstrap.py --device cpu --llm`을 실행했습니다. 학습 환경은 앱 전용 Git을 재사용했고, Think Tank 폴더에는 Git을 추가로 설치하지 않았습니다. Python 3.15.3, PyTorch 2.16.0+cpu, Transformers 5.27.1, PEFT 0.22.0을 포함한 환경에서 `uv pip check`로 패키지 59개의 호환성을 확인했습니다. 모델이나 외부 AI는 호출하지 않았습니다. |
| Python 선택 | 한글·공백 경로의 앱 전용 환경, 기존 폴더 보존과 로컬 연구 환경 우선을 확인했습니다. 오프라인 검사 `cargo test --locked --offline -- --ignored local_python_environment`는 내장 pip와 Pandoc 대역을 사용합니다. |
| Python 3.15.3 재검산 | PATH에서 uv와 Python을 제외한 채 앱이 준비한 CPU 환경으로 시작했습니다. 오프라인에서 같은 환경을 재사용한 뒤 온라인에서 `bootstrap.ps1 --device cuda --llm`으로 전환했습니다. 두 환경에서 소형 모델을 LoRA로 4단계씩 학습한 뒤 Rust 검산 경로로 재학습했습니다. CPU 작업자 2개와 RTX 3090 Ti 한 장을 공유한 작업자 2개에서 각각 검증 손실(약 3.25804)과 모델 해시가 재현됐고 연구별 원본 파일 8개가 그대로였습니다. 문헌·원고 응답은 테스트 자료를 사용했습니다. 이전 3.15.2 연구는 기록된 패치로 재검산했습니다. |
| 로컬 모델 DDP 연동 | Rust에서 사용자 CNN, [SmolLM2-135M](https://huggingface.co/HuggingFaceTB/SmolLM2-135M/tree/93efa2f097d58c2a74874c7e644dbc9b0cee75a2) LoRA, 전체 파인튜닝 연구를 열고 CPU·Gloo 작업자 2개로 처음부터 다시 학습했습니다. 세 연구 모두 지표와 가중치가 일치했고 각 연구 파일 8개의 해시가 그대로였습니다. 문헌 검색과 원고 작성에는 테스트 응답을 사용했습니다. |
| 입력 확인 | CLI 대역을 사용해 모듈 실행 동의와 데이터 유무, 중단과 재개, 입력 해시 불일치 차단을 검사했습니다. 기록된 JSONL과 일반 텍스트 형식이 달라진 경우도 검사합니다. |
| DDP 실행기 | 한 PC에서 CPU·Gloo로 합성 분류 100단계를 학습했습니다. 프로세스 2개를 한 서버에 두거나 루프백 서버 두 곳에 하나씩 두어도 정확도 95.61%와 모델 해시가 일치했습니다. 회귀 학습은 중단 후 새 포트로 재참여해 700단계를 마쳤고 처음부터 재학습해 검증했습니다. |
| DDP 앱 연동 | 검색과 원고 응답에는 테스트 자료를 사용했습니다. Rust에서 단일 서버와 루프백 두 서버의 CPU 연구를 열고 실제 DDP로 다시 학습했습니다. 잘못된 설계를 수정한 기록까지 검산했고 각 연구 파일 8개의 해시가 유지됐습니다. |
| CUDA 검증 범위 | RTX 3090 Ti 한 장을 루프백 작업자 2개가 공유해 Windows CUDA·Gloo 기본 분류 100단계와 사용자 CNN, LoRA 8단계, 전체 파인튜닝 3단계를 학습하고 재검산했습니다. 물리 서버 여러 대, 여러 GPU, Linux CUDA·NCCL과 새 화면의 직접 조작은 확인하지 못했습니다. |
| 장시간 CUDA | 문헌과 모델 응답을 모의 처리한 합성 연구에서 **실제 RTX 3090 Ti**로 두 구현을 각각 120단계 학습했습니다. 구현당 24시간, GPU 0, 85%로 설정했습니다. Rust에서 처음부터 재학습한 뒤 지표, 가중치와 연구 파일 8개의 해시가 일치했습니다. 24시간은 설정한 상한입니다. |
| GPU 여러 장 | `3,1` 순서와 GPU별 92% 설정을 실행기에 전달하고 기록을 검증했습니다. 장치 처리에는 테스트 대역을 사용했습니다. 실제 GPU 두 장에서의 동시 학습과 처리 속도는 미확인입니다. |
| 중지와 재개 | 앱의 일시정지 요청 파일 보호, 실행기의 체크포인트 복원, 다른 설정의 재개 거부를 검사했습니다. Windows 앱의 편집기와 연구 창 진입을 확인했습니다. 장시간 학습 버튼부터 재개까지의 화면 조작은 미확인입니다. |
| 2체 수렴 검증 | 공개 Think Tank [`fd588d5`](https://github.com/andongmin94/think-tank/commit/fd588d5)의 실제 스크립트를 앱의 실행 코드로 불러 수렴·미수렴·유보 연구 3건을 만들고, 다시 열어 재검산했습니다. 값을 고친 파일의 재검산 거부와 기존 결과 보존도 확인했습니다(`cargo test --locked --offline -- --ignored local_convergence`, `THINK_TANK_ROOT` 필요). 입력 오류, 스크립트 없음과 변경, 다른 버전의 코드, 손상된 파일도 테스트했습니다. Windows 창에서는 카드와 **근거 보기**, 최소 너비의 입력칸과 폴더 선택 위치, 도구 선택·처음 값·손상된 파일 안내, 새 연구로 질문을 옮기고 취소하는 동작을 눈으로 확인했습니다. 실행·재검산 버튼을 화면에서 직접 누르는 확인은 하지 않았습니다. 대신 Windows의 자동 시험이 화면에 표시하지 않는 실제 앱 창에 클릭을 보내 두 버튼의 연결, 조건 12개의 순서와 값, 취소 뒤 초기화와 기존 결과 보존을 검사합니다. 새 연구를 만드는 단계는 `THINK_TANK_ROOT`를 지정한 위 명령에서만 검사합니다. |
| 3체 수렴 검증 | 공개 Think Tank [`5d7540e`](https://github.com/andongmin94/think-tank/commit/5d7540e)의 실제 스크립트로 수렴한 헬륨, 미수렴, 한 입자가 묶이지 않은 경우, 같은 입자 셋을 계산하고 다시 열어 재검산했습니다. 파일의 환경 기록을 바꿔 반올림 범위 일치와 확인 불가도 구분했으며, 값을 고친 파일은 오류로 처리했습니다. 실제로 다른 운영체제에서 저장한 파일은 앱에서 시험하지 않았습니다. Think Tank 저장소의 자체 검사는 [Windows와 macOS의 Python 3.11, 3.15.3에서 통과](https://github.com/andongmin94/think-tank/actions/runs/51070037852)했습니다. Windows의 숨긴 앱 창에서는 시작·재검산·새 연구 버튼, 조건 20개의 순서와 값, 무한대 선택, 같은 입자 확인의 선택·취소·초기화, 두 결과가 함께 있는 폴더를 검사했습니다. 최소 너비의 실제 창에서는 헬륨과 비속박 결과 카드, 근거 펼침, 요약 상자, 3체 입력 화면 전체가 잘리지 않는지 눈으로 확인했습니다. 같은 입자 셋 확인 버튼, 진행 문구, 재검산 네 가지 결과가 보이는 모습은 눈으로 확인하지 않았습니다. 그 뒤 고친 새 연구의 조건 안내와 **무한대** 버튼 높이도 눈으로 다시 확인하지 않았습니다. 실제 스크립트 시험 명령은 2체와 같습니다. |
| 기존 연구 | [Wine](https://archive.ics.uci.edu/dataset/109/wine)의 CUDA 재학습과 [Covertype](https://archive.ics.uci.edu/dataset/31/covertype)의 본문 30편·581,012행 검산을 확인했습니다. 두 연구 모두 저장된 자료만 사용해 앱에서 결과를 대조했습니다. |

<details>
<summary>AI 도구와 Git·uv·Python의 첫 설치 및 재사용 검사하기</summary>

`cargo test --locked --offline -- --ignored --exact toolchain::cli::tests::fresh_vendor_clis --nocapture`는 기존 로그인과 시스템·번들 CLI를 사용하지 않고 임시 경로에서 공식 CLI 두 개를 내려받아 검증합니다.

기본 빌드를 마친 저장소에서 아래 명령을 실행하면 임시 앱 폴더와 빈 도구 검색 경로를 사용합니다. 실제 공개 저장소를 HTTPS로 복제·갱신한 뒤 원고 도구 설치와 재사용, 수정 파일 보존을 확인합니다. Cargo의 `--offline`은 Rust 의존성에만 적용됩니다. 첫 설치에는 인터넷이 필요합니다.

```sh
cargo test --locked --offline -- --ignored --exact toolchain::tests::fresh_desktop_environment --nocapture
cargo test --locked --offline -- --ignored --exact toolchain::git::tests::fresh_git_without_the_release_api --nocapture
```

두 번째 명령은 GitHub API를 쓰지 않고 예비 목록에서 Git을 설치합니다.

수동·수치 연구도 함께 확인하려면 Windows에서 새 PowerShell 7.4 이상 창을 열고 저장소 루트에서 실행하세요. 아래 명령은 검증 프로세스의 PATH와 앱 데이터·임시 폴더만 바꿉니다.

```powershell
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = (New-Item -ItemType Directory -Path target\uv-pf-check).FullName
$env:LOCALAPPDATA = (New-Item -ItemType Directory -Path "$root\AppData").FullName
$env:TEMP = $env:TMP = (New-Item -ItemType Directory -Path "$root\scratch").FullName
$env:Path = "$HOME\.cargo\bin;$env:SystemRoot\System32;$PSHOME"
if (Get-Command git,uv,python,python3,python3.15,python3.15.3,py,pip -CommandType Application -ErrorAction SilentlyContinue) {
    throw '검증용 PATH에서 Git, uv와 Python 도구를 제외하세요.'
}
$env:UV_OFFLINE = $null
cargo test --locked --offline -- --ignored --exact toolchain::tests::prepare_installs_requirements_and_finds_pandoc --nocapture
$app = "$env:LOCALAPPDATA\Paper Factory"
$env:THINK_TANK_ROOT = "$app\think-tank"
& "$app\tools\.git-bin\cmd\git.exe" --version
cargo test --locked --offline -- --ignored --exact thinktank::tests::latest_matches_the_remote_branch --nocapture
cargo test --locked --offline -- --ignored --exact research::tests::local_research_cli --nocapture
$env:UV_OFFLINE = '1'
$env:GIT_ALLOW_PROTOCOL = 'file'
cargo test --locked --offline -- --ignored --exact autonomy::tests::local_research_autonomy --nocapture
cargo test --locked --offline -- --ignored --exact toolchain::tests::prepare_installs_requirements_and_finds_pandoc --nocapture
foreach ($dir in "$app\tools", $env:THINK_TANK_ROOT) {
    & "$dir\.uv-bin\uv.exe" --version
    & "$dir\.venv\Scripts\python.exe" -I -c 'import sys, pathlib; print(sys.version, sys.executable, pathlib.Path(sys.base_prefix).resolve())'
}
```

두 환경의 Python 버전이 3.15.3이고 실제 기본 경로가 각각 해당 폴더의 `.uv-python` 아래인지 확인합니다. CPU용 PyTorch와 LLM 패키지 설치도 확인하려면 `UV_OFFLINE`을 켜기 전에 `cargo test --locked --offline -- --ignored --exact research::tests::bootstrap_cpu_llm --nocapture`를 실행하세요. 이 선택 검사는 모델을 호출하거나 학습하지 않습니다. 검사 후 창을 닫고 이번에 만든 `target\uv-pf-check` 폴더만 정리하세요.

</details>

<details>
<summary>로컬 재검산 명령과 세부 검사 범위</summary>

`THINK_TANK_ROOT`에 로컬 Think Tank의 절대 경로, `RESEARCH_PROJECT`에 확인할 연구의 절대 경로를 지정합니다. 아래 명령은 저장된 연구 유형에 맞게 하나씩 선택합니다.

```powershell
cargo test --locked --offline -- --ignored replay_recorded_study
cargo test --locked --offline -- --ignored replay_scholar_study

# 장시간 CUDA 예시. 실제 연구를 시작할 때 선택한 옵션을 그대로 사용합니다.
$env:RESEARCH_PYTHON_EXPERIMENT = "cuda"
$env:RESEARCH_TRAINING_HOURS = "24"
$env:RESEARCH_GPU_MEMORY_PERCENT = "85"
$env:RESEARCH_GPU_IDS = "0"
cargo test --locked --offline -- --ignored replay_python_study
```

CPU와 기본 CUDA에는 `RESEARCH_PYTHON_EXPERIMENT`만 `cpu` 또는 `cuda`로 지정하고 확장 옵션 세 개는 설정하지 않습니다. Python 검산은 생성된 프로그램을 다시 실행하므로 신뢰하는 연구를 선택하세요.

DDP는 `replay_python_study`를 사용합니다. 예를 들어 단일 서버 CPU 연구는 새 셸에서 `RESEARCH_PYTHON_EXPERIMENT=ddp`, `RESEARCH_DDP_DEVICE=cpu`, `RESEARCH_DDP_BACKEND=gloo`, `RESEARCH_DDP_NODES=1`, `RESEARCH_DDP_WORKERS=2`, `RESEARCH_TRAINING_HOURS=1`을 연구 설정에 맞게 지정합니다. CUDA 연구에서는 `RESEARCH_GPU_IDS`와 `RESEARCH_GPU_MEMORY_PERCENT`도 맞춥니다. 다중 서버 연구에만 `RESEARCH_MASTER_ADDR`, `RESEARCH_MASTER_PORT`, `RESEARCH_ALLOW_DDP_NETWORK=1`이 필요합니다. Cargo의 `--offline`은 의존성 다운로드를 막으며 서버 간 학습 통신은 허용한 설정을 따릅니다.

로컬 모델은 아래 환경변수도 해당 실행에만 지정합니다. 입력 경로는 모두 절대 경로입니다.

- 사용자 모듈은 `RESEARCH_DDP_MODULE`과 `RESEARCH_TRUST_DDP_MODULE=1`을 함께 지정합니다. 처음에 데이터도 사용했다면 `RESEARCH_DDP_DATA`가 필요합니다. 이 검산도 서버 사용자 권한으로 모듈을 실행합니다.
- LLM은 `RESEARCH_DDP_MODEL`, `RESEARCH_DDP_DATA`와 `RESEARCH_DDP_FINETUNE=lora` 또는 `RESEARCH_DDP_FINETUNE=full`을 지정합니다. 학습 방식의 기본값은 `lora`입니다.

**추가 검사 범위**

- `local_research`와 `local_research_scholar_double`은 로컬 도구 선택, 시작·재개 동의, 기존 기록 보존, 변경된 원본 차단을 검사합니다.
- 합성 본문 50편을 10개 묶음으로 읽고 합성 CSV 100만 행을 두 SQL로 집계했습니다. 과거 인용 발췌 기록, 본문 인용 위치, CSV 표본과 전체 행 수 구분, 데이터 미동의 시 중단도 확인했습니다.
- [Wine](https://archive.ics.uci.edu/dataset/109/wine) 연구는 두 프로그램을 각각 100단계 재학습한 뒤 지표 5개와 가중치 및 연구 파일 9개의 해시가 일치했습니다.

</details>

<details>
<summary>원고 편집기와 기존 연구 화면의 세부 검사 및 제약</summary>

- Windows 연구 창에서 미저장 원고 유지, 독립 실행, 로컬 도구 선택, 연구 생성·열기, CSV 선택, 데모, 허용치 오류, 재계산 일치와 두 실행 비교를 확인했습니다. 자율 연구에서 버전 변경 차단, 한도 오류 수정, 자동 진행, 일시정지와 재개, 실험 비교, 보고서 스크롤과 재검산을 확인했습니다. 연구 창의 한국어 입력기 조합, 실제 Codex·Claude Code 연구 요청과 다른 운영체제의 창 동작은 확인하지 않았습니다.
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
- Windows에서 실행해 확인(새 논문, Codex 데스크톱 앱에 든 codex-cli 0.180, Think Tank `48ae4e4`): 공개 저장소 `andongmin94/min-toon`으로 13분 만에 IEEE Software 초안(약 1,230단어, 미완성 표시)이 끝났고, 앱이 `paper.md`를 열어 주장 53개의 위치·해시 일치를 표시했으며 Tectonic 0.17.0으로 PDF를 만들었습니다. 그전에는 Windows 격리 설정이 빠져 Codex의 모든 명령이 거부됐고, 원고 없이 끝나도 완료로 표시했습니다. 원고 내용의 정확성은 확인하지 않았습니다.
- Windows에서 실행해 확인(논문 연구 버튼, codex-cli 0.180, Think Tank `48ae4e4`): 숨긴 실제 창에서 **연구 만들기**와 **Codex·전문 조사 허용 후 시작**을 눌러 7분 만에 11단계가 끝났습니다(`live_codex_study`). 계산은 맞았지만 원고의 수식 표기가 검사를 통과하지 못해 판단 유보로 끝났고, 기록은 재검산과 일치했습니다. Think Tank 폴더 선택 창은 거치지 않았습니다.
- CI(`.github/workflows/verify.yml`): Linux·Windows·macOS에서 테스트와 빌드, Linux에서 포맷·Clippy. 커밋 `31b96ae`에서 세 운영체제 모두 통과했습니다.
- 확인하지 않음: macOS·Linux에서 창 실행, 다른 한글 입력기, 화면 낭독기, 선택 영역만 고치는 AI 요청, Codex 수정안 적용, Codex로 하는 Think Tank 검토, macOS의 Codex 앱 경로, Git·uv·Python이 없는 PC에서의 실제 창 안내.
- 알려진 제약: 렌더링 해상도는 PDF 1pt당 2픽셀로 고정이라 고해상도 화면에서 200%를 넘게 확대하면 흐려질 수 있습니다.

</details>

## 라이선스

**허락받은 사람만 사용할 수 있습니다.** 사용, 수정, 배포하려면 저작권자의 사전 서면 허락이 필요합니다. 저장소 공개는 사용 허락이 아닙니다. 외부 코드, 글꼴과 아이콘에는 각자의 라이선스가 적용됩니다. 전문은 [LICENSE](LICENSE)에 있습니다.

## 저장소

[GitHub에서 Paper Factory 보기](https://github.com/andongmin94/paper-factory)

기본 브랜치는 `main`입니다. 이 저장소는 Paper Factory 데스크톱 앱을 위한 별도 Git 이력으로 시작했으며, 기존 연구·집필 스킬과 이력은 [Think Tank](https://github.com/andongmin94/think-tank)에서 유지합니다.
