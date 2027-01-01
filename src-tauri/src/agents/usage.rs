use super::{Agent, Event, Output, Value, err, json, probe::Probe, string};
use serde::Serialize;
use std::{path::PathBuf, process::Stdio, time::Duration};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::time::timeout;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Weekly {
    percent: f64,
    resets_at: Option<i64>,
}

impl Weekly {
    fn new(percent: f64, reset: &Value) -> Option<Self> {
        if !percent.is_finite() || percent < 0.0 {
            return None;
        }
        let resets_at = reset.as_i64().or_else(|| {
            Some(
                OffsetDateTime::parse(reset.as_str()?, &Rfc3339)
                    .ok()?
                    .unix_timestamp(),
            )
        });
        Some(Self { percent, resets_at })
    }

    pub(super) fn codex(limits: &Value) -> Option<Self> {
        let snapshot = limits["rateLimitsByLimitId"]
            .get("codex")
            .unwrap_or(&limits["rateLimits"]);
        if snapshot["limitId"].as_str().is_some_and(|id| id != "codex") {
            return None;
        }
        let window = [&snapshot["primary"], &snapshot["secondary"]]
            .into_iter()
            .find(|window| window["windowDurationMins"] == 7 * 24 * 60)?;
        Self::new(window["usedPercent"].as_f64()?, &window["resetsAt"])
    }

    fn antigravity(report: &Value) -> Option<Self> {
        let buckets = report["command"]["data"]["groups"]
            .as_array()?
            .iter()
            .filter_map(|group| group["buckets"].as_array())
            .flatten();
        buckets
            .filter(|b| b["window"] == "weekly")
            .filter_map(|b| {
                Self::new(
                    (1.0 - b["remaining_fraction"].as_f64()?) * 100.0,
                    &b["reset_time"],
                )
            })
            .max_by(|a, b| a.percent.total_cmp(&b.percent))
    }

    fn claude(report: &Value) -> Option<Self> {
        let week = &report["rate_limits"]["seven_day"];
        Self::new(week["utilization"].as_f64()?, &week["resets_at"])
    }

    pub(super) fn claude_event(info: &Value) -> Option<Self> {
        if info["rateLimitType"] != "seven_day" {
            return None;
        }
        Self::new(info["utilization"].as_f64()? * 100.0, &info["resetsAt"])
    }
}

pub async fn read(agent: Agent, cwd: PathBuf) -> Result<Option<Weekly>, String> {
    if agent == Agent::Opencode {
        return Ok(None);
    }
    std::fs::create_dir_all(&cwd).map_err(err)?;
    timeout(Duration::from_secs(15), fetch(agent, cwd))
        .await
        .map_err(|_| "Usage lookup timed out.".to_owned())?
}

async fn fetch(agent: Agent, cwd: PathBuf) -> Result<Option<Weekly>, String> {
    if agent == Agent::Antigravity {
        let output = agent
            .command(&cwd)?
            .args(["usage", "--json"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .await
            .map_err(err)?;
        let report = serde_json::from_slice(&output.stdout).map_err(err)?;
        return Ok(Weekly::antigravity(&report));
    }
    let mut probe = Probe::start(agent, cwd)?;
    let mut driver = probe.driver();
    let usage = if agent == Agent::Codex {
        driver.initialize_codex().await?;
        let reply = driver
            .rpc(
                2,
                "account/rateLimits/read",
                json!({"excludeResetCreditDetails":true}),
            )
            .await?;
        Weekly::codex(&reply)
    } else {
        driver.claude_catalog().await?;
        Weekly::claude(&driver.claude_control("usage", "get_usage").await?)
    };
    drop(driver);
    probe.close().await;
    Ok(usage)
}

impl Output {
    pub(super) fn weekly_usage(&self, usage: Option<Weekly>) {
        if let Some(usage) = usage {
            let _ = self.channel.send(Event::WeeklyUsage { usage });
        }
    }

    pub(super) fn context_usage(&self, used: Option<u64>, limit: Option<u64>) {
        if let (Some(used), Some(limit)) = (used, limit.filter(|n| *n > 0)) {
            let _ = self.channel.send(Event::ContextUsage { used, limit });
        }
    }

    pub(super) fn codex_usage(&self, usage: &Value) {
        let last = &usage["last"];
        let tokens = last["totalTokens"].as_u64().or_else(|| {
            Some(
                last["inputTokens"]
                    .as_u64()?
                    .saturating_add(last["outputTokens"].as_u64().unwrap_or(0)),
            )
        });
        self.context_usage(tokens, usage["modelContextWindow"].as_u64());
    }
}

#[derive(Default)]
pub(super) struct ClaudeContext {
    model: String,
    tokens: Option<u64>,
}

impl ClaudeContext {
    pub fn update(&mut self, message: &Value) {
        let usage = &message["usage"];
        if usage["input_tokens"].is_u64() {
            self.model = string(&message["model"]).to_owned();
            self.tokens = Some(
                [
                    "input_tokens",
                    "cache_creation_input_tokens",
                    "cache_read_input_tokens",
                    "output_tokens",
                ]
                .iter()
                .filter_map(|key| usage[key].as_u64())
                .fold(0, u64::saturating_add),
            );
        }
    }

    pub fn limit(&self, models: &Value) -> Option<u64> {
        let models = models.as_object()?;
        let model = models
            .get(&self.model)
            .or_else(|| models.values().find(|m| m["canonicalModel"] == self.model))
            .or_else(|| {
                if models.len() == 1 {
                    models.values().next()
                } else {
                    None
                }
            })?;
        model["contextWindow"].as_u64()
    }

    pub fn report(&self, output: &Output, models: &Value) {
        output.context_usage(self.tokens, self.limit(models));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::ipc::Channel;
    use tokio::sync::mpsc;

    #[test]
    fn codex_selects_the_weekly_window_by_duration() {
        let week = json!({"usedPercent":22,"windowDurationMins":10080,"resetsAt":1234});
        let short = json!({"usedPercent":80,"windowDurationMins":300});
        let reply = json!({"rateLimits":{"primary":short,"secondary":week}});
        let usage = Weekly::codex(&reply).unwrap();
        assert_eq!(usage.percent, 22.0);
        assert_eq!(usage.resets_at, Some(1234));
        let reply = json!({"rateLimitsByLimitId":{"codex":{"primary":week}}});
        assert_eq!(Weekly::codex(&reply).unwrap().percent, 22.0);
        assert!(Weekly::codex(&json!({"rateLimits":{"primary":short}})).is_none());
        assert!(Weekly::codex(&json!({"rateLimits":{"limitId":"other","primary":week}})).is_none());
    }

    #[test]
    fn weekly_usage_handles_remaining_fractions_percentages_and_reset_dates() {
        let report = json!({"command":{"data":{"groups":[{"buckets":[
            {"window":"daily","remaining_fraction":0.01},
            {"window":"weekly","remaining_fraction":0.75,"reset_time":"2027-01-01T00:00:00Z"}
        ]}]}}});
        let usage = Weekly::antigravity(&report).unwrap();
        assert_eq!(usage.percent, 25.0);
        assert_eq!(usage.resets_at, Some(1798761600));
        let report = json!({"rate_limits":{"seven_day":{"utilization":12.5}}});
        assert_eq!(Weekly::claude(&report).unwrap().percent, 12.5);
        let event = json!({"rateLimitType":"seven_day","utilization":0.125});
        assert_eq!(Weekly::claude_event(&event).unwrap().percent, 12.5);
        assert!(
            Weekly::claude_event(&json!({"rateLimitType":"five_hour","utilization":1})).is_none()
        );
    }

    #[test]
    fn context_uses_the_latest_request_and_ignores_missing_windows() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let output = Output {
            blocks: vec![],
            channel: Channel::new(move |body| {
                tx.send(body.deserialize::<Value>().unwrap()).unwrap();
                Ok(())
            }),
        };
        output.codex_usage(&json!({"last":{"totalTokens":10},"modelContextWindow":0}));
        output.codex_usage(&json!({
            "last":{"totalTokens":2200},"total":{"totalTokens":100000},"modelContextWindow":10000
        }));
        assert_eq!(
            rx.try_recv().unwrap(),
            json!({"kind":"contextUsage","used":2200,"limit":10000})
        );
        let mut context = ClaudeContext::default();
        context.update(&json!({"usage":{"input_tokens":100000}}));
        context.update(&json!({"model":"main","usage":{
            "input_tokens":10,"output_tokens":12,"cache_creation_input_tokens":30,"cache_read_input_tokens":40
        }}));
        context.report(
            &output,
            &json!({"main":{"contextWindow":200000},"other":{"contextWindow":500000}}),
        );
        assert_eq!(
            rx.try_recv().unwrap(),
            json!({"kind":"contextUsage","used":92,"limit":200000})
        );
        assert!(rx.try_recv().is_err());
        assert!(output.blocks.is_empty());
    }
}
