//! Usage metadata only; selectable models and efforts still come from Hermes.
use axum::Json;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::OnceLock,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

#[derive(Default)]
struct Cache {
    checked: Option<Instant>,
    data: Option<Value>,
    failed: bool,
}
static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();

async fn api_key() -> Result<String, ()> {
    if let Ok(key) = std::env::var("OPENROUTER_API_KEY") {
        if !key.trim().is_empty() {
            return Ok(key);
        }
    }
    // The service need not inherit interactive API keys. As with Eunice's
    // catalog, use the local interactive shell, keeping credentials server-side.
    let output = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::process::Command::new("bash")
            .args([
                "-ic",
                "printf '\\n__OPENROUTER_KEY__%s\\n' \"${OPENROUTER_API_KEY-}\"",
            ])
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| ())?
    .map_err(|_| ())?;
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("__OPENROUTER_KEY__"))
        .filter(|key| !key.trim().is_empty())
        .map(str::to_owned)
        .ok_or(())
}

fn summarize(usage: &Value, models: &Value) -> Result<Value, ()> {
    let mut totals = HashMap::<String, u64>::new();
    for row in usage["data"].as_array().ok_or(())? {
        let id = row["model_permaslug"].as_str().ok_or(())?;
        if id == "other" {
            continue;
        }
        let tokens = row["total_tokens"]
            .as_str()
            .and_then(|s| s.parse::<u64>().ok())
            .ok_or(())?;
        *totals.entry(id.into()).or_default() += tokens;
    }
    let mut ordered: Vec<_> = totals.into_iter().filter(|(_, n)| *n > 0).collect();
    ordered.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    if ordered.is_empty() {
        return Err(());
    }
    let mut ranks: HashMap<String, usize> = ordered
        .into_iter()
        .enumerate()
        .map(|(i, (id, _))| (id, i + 1))
        .collect();
    let canonical_ranks = ranks.clone();
    for model in models["data"].as_array().ok_or(())? {
        let (Some(id), Some(slug)) = (model["id"].as_str(), model["canonical_slug"].as_str())
        else {
            continue;
        };
        // Free and other variants have independent usage, even when the models
        // API gives them the same canonical slug as their paid counterpart.
        let canonical = match id.split_once(':') {
            Some((_, variant)) if !slug.contains(':') => format!("{slug}:{variant}"),
            _ => slug.to_owned(),
        };
        if let Some(rank) = canonical_ranks.get(&canonical) {
            ranks.insert(id.into(), *rank);
        }
    }
    Ok(
        json!({"available": true, "ranks": ranks, "as_of": usage["meta"]["as_of"],
        "start_date": usage["meta"]["start_date"], "end_date": usage["meta"]["end_date"]}),
    )
}

async fn fetch() -> Result<Value, ()> {
    let key = api_key().await?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|_| ())?;
    let (usage, models) = tokio::try_join!(
        async {
            client
                .get("https://openrouter.ai/api/v1/datasets/rankings-daily")
                .bearer_auth(key)
                .send()
                .await?
                .error_for_status()?
                .json::<Value>()
                .await
        },
        async {
            client
                .get("https://openrouter.ai/api/v1/models")
                .send()
                .await?
                .error_for_status()?
                .json::<Value>()
                .await
        },
    )
    .map_err(|_| ())?;
    summarize(&usage, &models)
}

pub async fn rankings() -> Json<Value> {
    let mut cache = CACHE
        .get_or_init(|| Mutex::new(Cache::default()))
        .lock()
        .await;
    let ttl = Duration::from_secs(if cache.failed { 60 } else { 3600 });
    if cache.checked.is_none_or(|at| at.elapsed() >= ttl) {
        match fetch().await {
            Ok(data) => {
                cache.data = Some(data);
                cache.failed = false;
            }
            Err(()) => cache.failed = true,
        }
        cache.checked = Some(Instant::now());
    }
    let mut data = cache
        .data
        .clone()
        .unwrap_or_else(|| json!({"available": false}));
    data["stale"] = cache.failed.into();
    Json(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranks_total_usage_and_maps_aliases_without_merging_variants() {
        let usage = json!({"data": [
            {"model_permaslug":"a/model-dated", "total_tokens":"20"},
            {"model_permaslug":"a/model-dated", "total_tokens":"30"},
            {"model_permaslug":"b/model", "total_tokens":"40"},
            {"model_permaslug":"a/model-dated:free", "total_tokens":"10"},
            {"model_permaslug":"other", "total_tokens":"999999"}
        ]});
        let models = json!({"data": [
            {"id":"a/model", "canonical_slug":"a/model-dated"},
            {"id":"a/model:free", "canonical_slug":"a/model-dated"},
            {"id":"a/model:extended", "canonical_slug":"a/model-dated"}
        ]});
        let result = summarize(&usage, &models).unwrap();
        assert_eq!(result["ranks"]["a/model"], 1);
        assert_eq!(result["ranks"]["b/model"], 2);
        assert_eq!(result["ranks"]["a/model:free"], 3);
        assert!(result["ranks"]["a/model:extended"].is_null());
        assert!(result["ranks"]["other"].is_null());
        assert!(summarize(&json!({"data":[]}), &models).is_err());
    }
}
