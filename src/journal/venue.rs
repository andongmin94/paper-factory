//! Journal costs, category-specific rankings and table-backed graphical abstracts.
use super::{State, hash};
use anyhow::{Context as _, Result, ensure};
use serde_json::Value;
use std::{fs, path::Path};

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or("—")
}

fn fee(row: &Value) -> &'static str {
    let prices = &row["costs"];
    let required = ["submission", "publication", "pages", "colour"];
    if required.iter().any(|key| prices[key] == "paid") {
        "paid"
    } else if required.iter().all(|key| prices[key] == "free") {
        "free"
    } else {
        "unknown"
    }
}

fn cost(value: &Value) -> &'static str {
    match value.as_str() {
        Some("free") => "무료",
        Some("paid") => "유료",
        _ => "미확인",
    }
}

fn profile(row: &Value) -> Vec<String> {
    let route = if row["route"] == "subscription" {
        "구독형"
    } else {
        "공개형"
    };
    let terms = &row["costs"];
    let ai = match row["drafting"].as_str() {
        Some("prohibited") => "AI 집필 금지",
        Some("permission") => "편집자 승인 필요",
        Some("disclose") => "AI 사용 공개 및 저자 검증",
        _ => "AI 규정 확인 필요",
    };
    let mut output = vec![
        format!(
            "{} · {} · {}",
            text(&row["name"]),
            route,
            text(&row["checked"])
        ),
        format!(
            "투고 {} · 게재 {} · 페이지 {} · 컬러 {} · {ai}",
            cost(&terms["submission"]),
            cost(&terms["publication"]),
            cost(&terms["pages"]),
            cost(&terms["colour"])
        ),
        text(&row["basis"]).to_owned(),
    ];
    if let Some(items) = row["matched"].as_array() {
        let fields = items.iter().map(text).collect::<Vec<_>>().join(", ");
        if !fields.is_empty() {
            output.push(format!("일치하는 주제 · {fields}"));
        }
    }
    for metric in row["metrics"].as_array().into_iter().flatten() {
        let kind = if metric["system"] == "JCR" {
            "JCR JIF"
        } else {
            text(&metric["system"])
        };
        let q = metric["quartile"]
            .as_u64()
            .map_or("미확인".into(), |n| format!("Q{n}"));
        let secondary = if metric["source"] == "secondary" {
            " · 재집계 자료"
        } else {
            ""
        };
        let rank = match (metric["rank"].as_u64(), metric["total"].as_u64()) {
            (Some(r), Some(n)) => format!(" · {r}/{n}"),
            _ => String::new(),
        };
        output.push(format!(
            "{} {kind} {} · {} · {q}{rank}{secondary}",
            metric["year"],
            text(&metric["value"]),
            text(&metric["field"])
        ));
    }
    output
}

pub fn lines(state: &State) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(target) = state.details.get("target") {
        out.extend(profile(target));
        let check = &target["checks"];
        let limits = &target["limits"];
        out.push(format!(
            "본문 약 {}/{}단어 · 초록 {}/{}단어 · 짧은 제목 {}/{}자",
            check["words"],
            limits["words"],
            check["abstract"],
            limits["abstract"],
            check["running"],
            limits["running"]
        ));
        for field in target["violations"].as_array().into_iter().flatten() {
            out.push(format!("규정 한도 초과 · {}", text(field)));
        }
        for item in target["evidence"]["comparisons"]
            .as_array()
            .into_iter()
            .flatten()
        {
            out.push(format!(
                "{} · {}",
                text(&item["doi"]),
                text(&item["difference"])
            ));
        }
    }
    for row in state
        .details
        .get("venues")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if state.details.get("selected") == Some(&row["issn"]) {
            out.push("선택한 학술지".to_owned());
        }
        out.extend(profile(row));
    }
    if let Some(matches) = state.details.get("matches").and_then(Value::as_object) {
        out.push(format!(
            "검색 결과 {}편 · 원문과 대조할 DOI를 선택하세요.",
            matches.len()
        ));
        for (doi, title) in matches {
            out.push(format!("{doi} · {}", text(title)));
        }
    }
    out
}

fn check_rows(target: &Value, file: &Value) -> Result<()> {
    let chart = &target["figure"];
    let table = file["measurements"]
        .as_array()
        .context("측정표 없음")?
        .iter()
        .find(|t| t["title"] == chart["table"])
        .context("그래픽 초록의 근거 표 없음")?;
    let cols = table["columns"].as_array().context("근거 표의 열 없음")?;
    let rows = table["rows"].as_array().context("근거 표의 행 없음")?;
    let selected = chart["values"]
        .as_array()
        .context("그래픽 초록 수치 없음")?;
    ensure!(
        !selected.is_empty()
            && selected
                .iter()
                .all(|row| rows.iter().any(|candidate| candidate
                    .as_array()
                    .is_some_and(|cells| cols.len() == cells.len()
                        && cols.iter().zip(cells).all(|(k, v)| row[text(k)] == *v)))),
        "그래픽 초록의 수치가 검증된 측정표와 다릅니다."
    );
    Ok(())
}

pub(super) fn verify(state: &State, folder: &Path) -> Result<()> {
    if let Some(venues) = state.details.get("venues") {
        let entries = venues.as_array().context("학술지 목록이 비어 있습니다.")?;
        ensure!(
            !entries.is_empty()
                && entries.iter().all(|row| row["fee_status"] == fee(row))
                && (state.details.get("selected").and_then(Value::as_str) == Some("")
                    || entries
                        .iter()
                        .any(|row| Some(&row["issn"]) == state.details.get("selected"))),
            "선택한 학술지와 비용 근거를 확인하세요."
        );
    }
    let Some(target) = state.details.get("target") else {
        ensure!(
            !state.files.contains_key("GraphicalAbstract.png"),
            "그래픽 초록의 투고지 정보 없음"
        );
        return Ok(());
    };
    ensure!(
        target["fee_status"] == fee(target)
            && target["issn"] == target["evidence"]["issn"]
            && target["name"] == target["evidence"]["journal"]
            && state.article.contains(text(&target["ai"])),
        "학술지와 AI 공개문 및 비용 상태가 일치하지 않습니다."
    );
    if !state.exported {
        return Ok(());
    }
    let raw = fs::read(folder.join("S1_File.json"))?;
    let file: Value = serde_json::from_slice(&raw)?;
    ensure!(
        state.files.get("S1_File.json") == Some(&hash(&raw))
            && file["venue_search"] == target["evidence"]
            && state.files.get("paper.md") == Some(&hash(state.article.as_bytes()))
            && state.files.contains_key("GraphicalAbstract.png"),
        "투고 원고, 문헌 근거 또는 그래픽 초록 누락"
    );
    check_rows(target, &file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn missing_submission_fee_never_means_free() {
        let mut record = json!({"costs":{"publication":"free","pages":"free","colour":"free"}});
        assert_eq!(fee(&record), "unknown");
        record["costs"]["submission"] = json!("free");
        assert_eq!(fee(&record), "free");
        record["costs"]["colour"] = json!("paid");
        assert_eq!(fee(&record), "paid");
    }

    #[test]
    fn category_and_origin_stay_with_each_quartile() {
        let info = json!({"matched":["latency"], "metrics":[
            {"system":"JCR", "field":"Engineering", "year":2024, "rank":6, "total":10,
             "quartile":3, "source":"secondary", "value":"2.5"},
            {"system":"SJR", "field":"Robotics", "year":2025, "quartile":1, "value":"0.9"}
        ]});
        let lines = profile(&info);
        assert!(lines.iter().any(|s| s.contains("일치하는 주제 · latency")));
        assert!(
            lines
                .iter()
                .any(|s| s == "2024 JCR JIF 2.5 · Engineering · Q3 · 6/10 · 재집계 자료")
        );
        assert!(lines.iter().any(|s| s == "2025 SJR 0.9 · Robotics · Q1"));
    }

    #[test]
    fn graphical_values_belong_to_the_same_row() {
        let data = json!({"measurements":[{"title":"Counts","columns":["Trial","N"],"rows":[["X","17"],["Y","19"]]}]});
        let mut selection = json!({"figure":{"table":"Counts","values":[{"Trial":"X","N":"17"}]}});
        assert!(check_rows(&selection, &data).is_ok());
        selection["figure"]["values"][0]["N"] = json!("19");
        assert!(check_rows(&selection, &data).is_err());
    }
}
