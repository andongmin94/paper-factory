//! Scalar replay of the primary digital measurement. Do not infer a physical calibration from this check.
mod frames;
use super::{State, hash};
use anyhow::{Context as _, Result, ensure};
use frames::{Case, METHODS, sample};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Deserialize)]
struct Plan {
    minutes: i64,
    blocks: usize,
    cutoffs: Vec<i64>,
    panels: Vec<Panel>,
}
#[derive(Deserialize)]
struct Panel {
    name: String,
    sites: Vec<String>,
    min_cases: usize,
    thresholds: Vec<i32>,
}
#[derive(Deserialize)]
struct Source {
    panel: String,
    site: String,
    file: String,
    kept: usize,
    matrix_sha256: String,
    words_sha256: Option<String>,
    mae: Option<BTreeMap<String, f64>>,
}

#[derive(Default)]
struct Tally {
    events: usize,
    averaged: usize,
    reference: usize,
    fixed: [usize; 4],
    extra: [usize; 4],
    lost: [usize; 4],
    widths: [i64; 3],
    exact: [usize; 3],
    within: [usize; 3],
}

impl Tally {
    fn update(&mut self, c: &Case, starts: [i64; 4], mean: i64, cut: i64) {
        for (i, &w) in c.widths.iter().enumerate() {
            self.widths[i] += i64::from(w);
            self.exact[i] += usize::from(w == 0);
            self.within[i] += usize::from(w <= 2);
        }
        if !c.mixed {
            return;
        }
        self.events += 1;
        let avg = starts.iter().sum::<i64>() >= 8 * cut;
        self.averaged += usize::from(avg);
        self.reference += usize::from(mean >= 2 * cut);
        for (i, v) in starts.iter().enumerate() {
            let hit = *v >= 2 * cut;
            self.fixed[i] += usize::from(hit);
            self.extra[i] += usize::from(hit && !avg);
            self.lost[i] += usize::from(avg && !hit);
        }
    }

    fn check(&self, row: &Value, cut: i64) -> Result<()> {
        let p = &row["scores"][0]["phase"][cut.to_string()];
        ensure!(
            p["events"] == self.events
                && p["first"] == self.averaged
                && p["reference"] == self.reference
                && p["fixed"] == json!(self.fixed)
                && p["extra"] == json!(self.extra)
                && p["lost"] == json!(self.lost),
            "고정 시작 시각별 건수 또는 평균 후 건수가 일치하지 않습니다."
        );
        for (i, name) in ["Nested", "Five", "Scale"].iter().enumerate() {
            let c = &row["certificates"][name];
            ensure!(
                c["sum_width"] == self.widths[i]
                    && c["exact"] == self.exact[i]
                    && c["within_one"] == self.within[i],
                "구간 폭 검증 실패 · {name}"
            );
        }
        Ok(())
    }
}

fn site_errors(
    raw: &str,
    s: &Source,
    plan: &Plan,
    panel: &Panel,
    tally: &mut Tally,
) -> Result<[f64; 10]> {
    let mut total = [0_i64; 10];
    let mut digest = Sha256::new();
    let &q = panel.thresholds.first().context("임계값 누락")?;
    let &cut = plan.cutoffs.first().context("판정 기준 누락")?;
    ensure!(
        (-999..=1000).contains(&q)
            && (1..=60).contains(&plan.minutes)
            && (1..=1440).contains(&plan.blocks)
            && (1..=i32::MAX as i64).contains(&cut),
        "입력 범위 오류"
    );
    for line in raw.lines() {
        let x = line
            .split(',')
            .skip(2)
            .map(str::parse::<i32>)
            .collect::<Result<Vec<_>, _>>()?;
        ensure!(
            x.len() == 12 * plan.blocks && x.iter().all(|v| (-1000..=1000).contains(v)),
            "기록 범위 오류"
        );
        let mut c = Case::default();
        for block in x.as_chunks::<12>().0 {
            c.add(block, q, &mut digest)?;
        }
        // A count and its complement have the same absolute error.
        let loss = |p: i32| i64::from((p - c.truth).abs()) * plan.minutes;
        let starts = std::array::from_fn(|j| loss(sample(&x, q, j, 4)));
        tally.update(&c, starts, loss(c.counts[0]), cut);
        for (j, count) in c.counts.iter().enumerate() {
            total[j] += loss(*count);
        }
        total[8] += starts.iter().sum::<i64>();
        total[9] += (0..3).map(|j| loss(sample(&x, q, j, 3))).sum::<i64>();
    }
    let bytes = format!("{:x}", digest.finalize());
    ensure!(
        s.words_sha256.as_deref() == Some(&bytes),
        "6바이트 기록 지문 불일치 · {}",
        s.site
    );
    let mae = s.mae.as_ref().context("측정 지점별 오차가 없습니다.")?;
    let means = std::array::from_fn(|j| {
        let phases = match j {
            8 => 4,
            9 => 3,
            _ => 1,
        };
        total[j] as f64 / (2 * s.kept * phases) as f64
    });
    for (key, v) in METHODS.into_iter().chain(["Linear", "Qround"]).zip(means) {
        ensure!(
            mae.get(key).is_some_and(|x| (x - v).abs() < 1e-9),
            "지점별 오차 불일치 · {} · {key}",
            s.site
        );
    }
    Ok(means)
}

fn replay(plan: &Plan, report: &Value, path: &Path) -> Result<()> {
    ensure!(
        hash(&fs::read(path)?) == report["manifest"],
        "입력 목록이 변경됐습니다."
    );
    let dir = path.parent().context("입력 경로 누락")?;
    let mut entries = serde_json::from_value::<Vec<Source>>(report["sources"].clone())?.into_iter();
    for (i, panel) in plan.panels.iter().enumerate() {
        let mut tally = Tally::default();
        let row = &report["panels"][i];
        let mut sites = 0;
        let mut cases = 0;
        let mut means = [0.0; 10];
        for name in &panel.sites {
            let s = entries.next().context("입력 지점 누락")?;
            ensure!(
                s.panel == panel.name
                    && s.site == *name
                    && Path::new(&s.file).file_name() == Some(s.file.as_ref()),
                "입력 지점과 경로를 확인하세요."
            );
            let file = dir.join(&s.file);
            ensure!(
                file.symlink_metadata()?.is_file(),
                "연결된 파일은 입력할 수 없습니다."
            );
            let raw = fs::read_to_string(file)?;
            ensure!(
                raw.lines().count() == s.kept && hash(raw.as_bytes()) == s.matrix_sha256,
                "원자료 지문이 달라졌습니다."
            );
            if s.kept < panel.min_cases {
                continue;
            }
            ensure!(s.kept > 0, "빈 자료입니다.");
            let errors = site_errors(&raw, &s, plan, panel, &mut tally)?;
            for (sum, v) in means.iter_mut().zip(errors) {
                *sum += v;
            }
            cases += s.kept;
            sites += 1_usize;
        }
        ensure!(
            sites > 0
                && row["sites"] == sites
                && row["cases"] == cases
                && row["name"] == panel.name,
            "주요 분석 대상 누락"
        );
        tally.check(row, plan.cutoffs[0])?;
        for (key, v) in METHODS.into_iter().chain(["Linear", "Qround"]).zip(means) {
            ensure!(
                row["scores"][0]["mae"][key]
                    .as_f64()
                    .is_some_and(|x| (x - v / sites as f64).abs() < 1e-9),
                "지점을 같은 비중으로 둔 오차 불일치 · {key}"
            );
        }
    }
    ensure!(entries.next().is_none(), "추가 입력이 있습니다.");
    Ok(())
}

pub(super) fn verify(
    state: &mut State,
    stage: &str,
    path: Option<&Path>,
    folder: &Path,
) -> Result<()> {
    if state.kind != "sensors" {
        return Ok(());
    }
    let Some(saved) = state.details.get("sensor_results") else {
        return Ok(());
    };
    let protocol = &state.details["sensor_plan"];
    ensure!(
        saved["protocol"] == protocol["sha256"] && saved["sha256"].is_string(),
        "관측 계획 확인 실패"
    );
    let report = &saved["report"];
    let panels = report["panels"].as_array().context("분석 결과 누락")?;
    let plan: Plan = serde_json::from_value(protocol["plan"].clone())?;
    ensure!(plan.panels.len() == panels.len(), "결과 행 개수 오류");
    let receipt = folder.join("sensor-replay.json");
    let key = json!({"result":saved["sha256"],"matrix":report["manifest"],
       "verifier":hash(include_bytes!("sensors.rs")),"frames":hash(include_bytes!("sensors/frames.rs"))});
    let fresh = matches!(stage, "sensor-run" | "sensor-check");
    if fresh {
        replay(&plan, report, path.context("입력 명세를 선택하세요.")?)?;
        if !receipt.try_exists()? {
            super::save_new(&receipt, &serde_json::to_vec(&key)?)?;
        }
    }
    let ok = fresh
        || (receipt.try_exists()?
            && receipt.symlink_metadata()?.is_file()
            && serde_json::from_slice::<Value>(&fs::read(receipt)?)? == key);
    if ok {
        state.notes.push(
            "독립 Rust 검산 완료 · 주 임계값 10개 방법, 관측 시각 4개, 기록 지문과 구간 폭 대조"
                .into(),
        );
    } else {
        state
            .notes
            .push("측정별 검산을 위해 동일한 입력 목록으로 센서 재검산을 실행하세요.".into());
    }
    state
        .details
        .insert("independent_sensor_check".into(), json!(ok));
    Ok(())
}
