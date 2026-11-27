//! Adapt the running CLI's model menu. Choices come from the actual session,
//! including account restrictions and model-specific reasoning controls.
use axum::{extract::Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
};
use tokio::time::{sleep, Duration};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Choice {
    pub label: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub efforts: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Menu {
    pub agent: String,
    pub stage: String,
    pub title: String,
    pub options: Vec<Choice>,
    pub cursor: usize,
    pub effort: Option<String>,
    pub adjustable: bool,
    pub session_only: bool,
    pub fingerprint: String,
}

fn fingerprint(menu: &Menu) -> String {
    let mut copy = menu.clone();
    copy.fingerprint.clear();
    let mut hash = DefaultHasher::new();
    serde_json::to_string(&copy).unwrap().hash(&mut hash);
    format!("{:016x}", hash.finish())
}

pub fn parse(pane: &str) -> Option<Menu> {
    let lines: Vec<&str> = pane.lines().collect();
    let last = lines.iter().rposition(|l| !l.trim().is_empty())?;
    if let Some(menu) = parse_hermes_menu(&lines, last) {
        return Some(menu);
    }
    if let Some(menu) = parse_grok_menu(&lines, last) {
        return Some(menu);
    }
    // Native menus must still own the bottom of the pane. Never act on an old
    // menu in scrollback after the CLI has returned to a composer or shell.
    let tail = lines[last.saturating_sub(3)..=last].join("\n");
    let bottom = lines[last].trim();
    let (agent, stage, start, end) = if bottom.ends_with("Esc to cancel")
        && (tail.contains("s to use this session only") || tail.contains("Enter to confirm"))
    {
        (
            "claude",
            "model",
            lines.iter().rposition(|l| l.trim() == "Select model")?,
            last,
        )
    } else if bottom.ends_with("esc to go back") && tail.contains("Press enter to confirm") {
        let start = lines.iter().rposition(|l| {
            l.trim() == "Select Model and Effort"
                || l.trim().starts_with("Select Reasoning Level for ")
                || l.trim() == "Advanced Reasoning"
        })?;
        (
            "codex",
            if lines[start].trim() == "Select Model and Effort" {
                "model"
            } else {
                "effort"
            },
            start,
            last,
        )
    } else if tail.contains("Keyboard:") {
        let start = lines.iter().rposition(|l| l.trim() == "Switch Model")?;
        let end = lines.iter().rposition(|l| l.starts_with("Keyboard:"))?;
        if start < end
            && last <= end + 2
            && (lines[last].starts_with("  ")
                || bottom.starts_with("Keyboard:")
                || bottom.contains('·'))
            && !bottom.starts_with('$')
            && !bottom.starts_with('%')
            && !bottom.starts_with('>')
            && !bottom.starts_with('❯')
            && !bottom.starts_with('›')
        {
            ("agy", "model", start, end)
        } else {
            return None;
        }
    } else if tail.contains("↵ send") && bottom.ends_with("/model") {
        let start = lines
            .iter()
            .rposition(|l| l.starts_with("EUNICE_MODEL_SETTINGS "))?;
        let mut menu: Menu =
            serde_json::from_str(lines[start].strip_prefix("EUNICE_MODEL_SETTINGS ")?).ok()?;
        if menu.options.is_empty() || menu.cursor >= menu.options.len() {
            return None;
        }
        menu.fingerprint = fingerprint(&menu);
        return Some(menu);
    } else {
        return None;
    };
    let numbered = regex::Regex::new(r"^\s*([❯›]?)\s*\d+\.\s+(.+)$").unwrap();
    let columns = regex::Regex::new(r"\s{2,}").unwrap();
    let mut options = Vec::new();
    let mut cursor = None;
    let mut effort = None;
    let mut adjustable = false;
    let mut agy_rows = false;
    for (offset, line) in lines[start + 1..end].iter().enumerate() {
        if agent == "agy" {
            let trimmed = line.trim();
            if trimmed.starts_with("Search:")
                || (!trimmed.is_empty() && trimmed.chars().all(|c| c == '─' || c == '-'))
            {
                continue;
            }
            if line.trim_start().starts_with("Effort") {
                adjustable = true;
                if let (Some(dot), Some(labels)) = (
                    line.chars().position(|c| c == '◉'),
                    lines.get(start + offset + 2),
                ) {
                    let positions: Vec<(usize, &str)> = labels
                        .match_indices(|c: char| !c.is_whitespace())
                        .filter(|(i, _)| *i == 0 || labels.as_bytes()[i - 1].is_ascii_whitespace())
                        .collect();
                    effort = positions
                        .iter()
                        .min_by_key(|(i, _)| i.abs_diff(dot))
                        .map(|(i, _)| labels[*i..].split_whitespace().next().unwrap().to_string());
                }
                agy_rows = false;
                continue;
            }
            if line.is_empty() {
                if agy_rows {
                    agy_rows = false;
                }
                continue;
            }
            if !adjustable
                && (line.starts_with("  ") || line.starts_with("> "))
                && !line.contains("responses")
            {
                // The option block ends at its first blank row.
                if !options.is_empty() && !agy_rows {
                    continue;
                }
                agy_rows = true;
                if line.starts_with('>') {
                    cursor = Some(options.len());
                }
                options.push(Choice {
                    label: line.trim_start_matches('>').trim().to_string(),
                    description: String::new(),
                    id: String::new(),
                    efforts: vec![],
                });
            }
        } else if let Some(c) = numbered.captures(line) {
            if !c[1].is_empty() {
                cursor = Some(options.len());
            }
            let mut parts = columns.splitn(&c[2], 2);
            options.push(Choice {
                label: parts.next()?.to_string(),
                description: parts.next().unwrap_or("").to_string(),
                id: String::new(),
                efforts: vec![],
            });
        } else if agent == "claude" && line.contains("effort") && line.contains("←/→") {
            adjustable = true;
            effort = line
                .split_whitespace()
                .find(|word| {
                    ["low", "medium", "high", "xhigh", "max"]
                        .contains(&word.to_ascii_lowercase().as_str())
                })
                .map(|s| s.to_ascii_lowercase());
        }
    }
    let mut menu = Menu {
        agent: agent.into(),
        stage: stage.into(),
        title: lines[start].trim().into(),
        options,
        cursor: cursor?,
        effort,
        adjustable,
        session_only: agent == "agy" || tail.contains("s to use this session only"),
        fingerprint: String::new(),
    };
    if menu.options.is_empty() {
        return None;
    }
    menu.fingerprint = fingerprint(&menu);
    Some(menu)
}

fn hermes_prompt_column(line: &str) -> Option<usize> {
    let (profile, _) = line.split_once('❯')?;
    if !profile
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || " _-.".contains(c))
    {
        return None;
    }
    Some(profile.chars().count() + 2)
}

fn parse_grok_menu(lines: &[&str], last: usize) -> Option<Menu> {
    if lines[last].trim() != "↑/↓ navigate · enter confirm · esc cancel" {
        return None;
    }
    let rule = (1..last).rev().find(|&i| {
        let t = lines[i].trim();
        t.chars().count() >= 20 && t.chars().all(|c| c == '─')
    })?;
    if !lines[rule - 1].trim_start().starts_with("❯ /model") {
        return None;
    }
    let mut options = Vec::new();
    let mut cursor = None;
    for line in &lines[rule + 1..last] {
        if line.trim().is_empty() {
            continue;
        }
        let selected = line.trim_start().starts_with('❯');
        let raw = line.trim_start().trim_start_matches('❯').trim();
        if raw.is_empty() {
            continue;
        }
        let (label, description) = match raw.strip_suffix(" (current)") {
            Some(name) => (name.trim().to_string(), "current".to_string()),
            None => (raw.to_string(), String::new()),
        };
        if selected {
            cursor = Some(options.len());
        }
        options.push(Choice {
            id: label.clone(),
            label,
            description,
            efforts: vec![],
        });
    }
    let mut menu = Menu {
        agent: "grok".into(),
        stage: "model".into(),
        title: "Select model".into(),
        options,
        cursor: cursor?,
        effort: None,
        adjustable: false,
        session_only: false,
        fingerprint: String::new(),
    };
    if menu.options.is_empty() {
        return None;
    }
    menu.fingerprint = fingerprint(&menu);
    Some(menu)
}

fn parse_hermes_menu(lines: &[&str], last: usize) -> Option<Menu> {
    let start = lines.iter().rposition(|line| {
        let line = line.trim();
        line.starts_with("╭─ ⚙ Model Picker — ") && line.ends_with('╮')
    })?;
    // Blank padding varies with pane height and filtering. Require the actual
    // composer below the dialog, not a fixed number of screen rows.
    let end = (start + 1..=last)
        .rev()
        .find(|&i| lines[i].trim().starts_with('╰'))?;
    let suffix: Vec<_> = lines[end + 1..=last]
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    let rule = |line: &str| !line.is_empty() && line.chars().all(|c| c == '─');
    if end <= start
        || suffix.len() != 3
        || !rule(suffix[0])
        || hermes_prompt_column(suffix[1]).is_none()
        || !rule(suffix[2])
    {
        return None;
    }
    let heading = lines[start].trim();
    let stage = if heading.contains("Select Provider") {
        "provider"
    } else if heading.contains("Reasoning effort for ") {
        "effort"
    } else {
        "model"
    };
    let mut options = Vec::new();
    let mut cursor = None;
    for line in &lines[start + 1..end] {
        let Some(inner) = line
            .trim()
            .strip_prefix('│')
            .and_then(|s| s.strip_suffix('│'))
        else {
            continue;
        };
        let selected = inner.trim_start().starts_with('❯');
        let text = inner.trim().trim_start_matches('❯').trim();
        if text.is_empty()
            || text.starts_with("Current:")
            || text.starts_with("Select a model")
            || text.starts_with("Filter:")
            || text.starts_with("Applies with the model switch")
            || text == "Cancel"
            || text == "← Back"
        {
            continue;
        }
        let current = text.ends_with("← current");
        let text = text.trim_end_matches("← current").trim_end();
        let eligible = if stage == "provider" {
            text.contains(" model") || text.contains(" models")
        } else if stage == "effort" {
            [
                "minimal",
                "low",
                "medium",
                "high",
                "xhigh",
                "max",
                "ultra",
                "none (disable reasoning)",
                "Keep current effort",
            ]
            .contains(&text)
        } else {
            !text.contains(char::is_whitespace)
        };
        if !eligible {
            continue;
        }
        if selected {
            cursor = Some(options.len());
        }
        options.push(Choice {
            label: text.to_string(),
            description: if current {
                "current".into()
            } else {
                String::new()
            },
            id: text.split_whitespace().next().unwrap_or(text).to_string(),
            efforts: vec![],
        });
    }
    let effort_re =
        regex::Regex::new(r"Reasoning effort:\s+(none|minimal|low|medium|high|xhigh|max|ultra)")
            .ok()?;
    let effort = lines[..start]
        .iter()
        .rev()
        .find_map(|line| effort_re.captures(line).map(|caps| caps[1].to_string()));
    let mut menu = Menu {
        agent: "hermes".into(),
        stage: stage.into(),
        title: if stage == "provider" {
            "Select provider".into()
        } else {
            heading.trim_matches(['╭', '─', '╮', ' ']).to_string()
        },
        options,
        cursor: cursor?,
        effort,
        adjustable: false,
        session_only: true,
        fingerprint: String::new(),
    };
    if menu.options.is_empty() {
        return None;
    }
    menu.fingerprint = fingerprint(&menu);
    Some(menu)
}

struct Pane {
    target: String,
    command: String,
    x: usize,
    y: usize,
    text: String,
    input: String,
    result: Option<serde_json::Value>,
}
async fn snapshot(target: &str) -> Result<Pane, String> {
    let info = super::hosts::tmux().args(["display-message", "-p", "-t", target, "#{pane_id}\t#{pane_current_command}\t#{cursor_x}\t#{cursor_y}\t#{pane_in_mode}\t#{@eunice_model_settings}\t#{@eunice_model_result}"]).output().await.map_err(|e| e.to_string())?;
    if !info.status.success() {
        return Err("This window has closed.".into());
    }
    let raw = String::from_utf8_lossy(&info.stdout);
    let fields: Vec<_> = raw.trim_end_matches('\n').split('\t').collect();
    if fields.len() != 7 || fields[4] != "0" {
        return Err("Leave tmux copy mode before changing models.".into());
    }
    let out = super::hosts::tmux()
        .args(["capture-pane", "-p", "-t", fields[0]])
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("Could not read this window.".into());
    }
    let screen = String::from_utf8_lossy(&out.stdout).to_string();
    let y = fields[3].parse().unwrap_or(999);
    let input = screen
        .lines()
        .nth(y)
        .unwrap_or("")
        .trim()
        .to_string();
    let text = if fields[1] == "eunice" && !fields[5].is_empty() {
        format!("EUNICE_MODEL_SETTINGS {}\n{}", fields[5], screen)
    } else {
        screen
    };
    let result = serde_json::from_str(fields[6]).ok();
    Ok(Pane {
        target: fields[0].into(),
        command: fields[1].into(),
        x: fields[2].parse().unwrap_or(999),
        y,
        text,
        input,
        result,
    })
}

fn is_claude_pane(p: &Pane) -> bool {
    p.command == "claude"
        || (p.command == "node"
            && super::detect_running_agent(&p.text, &p.command) == Some(super::AgentKind::Claude))
}

fn is_agy_pane(p: &Pane) -> bool {
    p.command == "agy"
        || (p.command == "node"
            && super::detect_running_agent(&p.text, &p.command) == Some(super::AgentKind::Agy))
}

fn is_pi_pane(p: &Pane) -> bool {
    p.command == "pi"
        || (p.command == "node"
            && super::detect_running_agent(&p.text, &p.command) == Some(super::AgentKind::Pi))
}

fn has_pi_native_overlay(text: &str) -> bool {
    let non_empty: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = &non_empty[non_empty.len().saturating_sub(10)..];
    tail.iter().any(|l| super::is_pi_status(l))
        && tail.iter().any(|l| {
            l.contains("Escape/Ctrl+C to cancel") || l.contains("Esc/Ctrl+C to cancel")
        })
}

fn pi_composer_ready(p: &Pane) -> bool {
    if !is_pi_pane(p) || p.x != 0 || !p.input.is_empty() {
        return false;
    }
    if super::picker::parse(&p.text).is_some() || super::picker::awaiting_typed_reply(&p.text) {
        return false;
    }
    if !super::has_live_pi_ui(&p.text) || has_pi_native_overlay(&p.text) {
        return false;
    }
    let lines: Vec<&str> = p.text.lines().collect();
    p.y >= 1
        && p.y + 1 < lines.len()
        && lines[p.y].trim().is_empty()
        && super::is_pi_composer_rule(lines[p.y - 1])
        && super::is_pi_composer_rule(lines[p.y + 1])
}

fn claude_footer_busy(text: &str) -> bool {
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .rev()
        .take(4)
        .any(|line| line.contains("esc to interrupt"))
}

fn is_horizontal_rule(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.chars().count() >= 10 && trimmed.chars().all(|c| c == '─')
}

fn is_agy_empty_prompt(line: &str, cursor_x: usize) -> bool {
    if line == ">" {
        return true;
    }
    if cursor_x != 2 {
        return false;
    }
    let Some(rest) = line.strip_prefix("> ") else {
        return false;
    };
    rest.starts_with("Auto mode:")
        || rest.starts_with("Plan mode:")
        || rest.starts_with("Accept-edits mode:")
        || rest.starts_with("Best-of-N mode:")
        || rest.ends_with("(shift+tab to cycle)")
}

/// AGY's composer can hold blank lines (e.g. stray newlines) so the cursor sits
/// on an empty continuation row below `>` while the composer has no actual text.
/// AGY still accepts `/model` and `/exit` in that state.
fn is_agy_whitespace_only_composer(p: &Pane) -> bool {
    if !p.input.is_empty() || p.x > 2 {
        return false;
    }
    let lines: Vec<&str> = p.text.lines().collect();
    if p.y == 0 || p.y >= lines.len() {
        return false;
    }
    let Some(top) = (0..p.y).rev().find(|&i| is_horizontal_rule(lines[i])) else {
        return false;
    };
    let Some(bottom) = (p.y + 1..lines.len()).find(|&i| is_horizontal_rule(lines[i])) else {
        return false;
    };
    if top + 1 >= bottom || lines[top + 1].trim() != ">" {
        return false;
    }
    lines[top + 2..bottom].iter().all(|l| l.trim().is_empty())
}

fn ready(p: &Pane) -> Option<&'static str> {
    if super::parse_working(&p.text).is_some() {
        return None;
    }
    if pi_composer_ready(p) {
        return Some("pi");
    }
    if ["hermes", "heretic", "python", "python3"].contains(&p.command.as_str())
        && hermes_prompt_column(&p.input) == Some(p.x)
        && p.text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .rev()
            .take(15)
            .any(|line| super::is_hermes_status(line))
        && parse(&p.text).is_none()
    {
        return Some("hermes");
    }
    if p.x > 2 {
        return None;
    }
    let line = p.input.as_str();
    match p.command.as_str() {
        "claude" if line == "❯" && !claude_footer_busy(&p.text) => Some("claude"),
        "node" if line == "❯" && is_claude_pane(p) && !claude_footer_busy(&p.text) => {
            Some("claude")
        }
        "codex" | "node" if line == "›" || line == "› Ask Codex to do anything" => {
            Some("codex")
        }
        "agy" | "node"
            if (is_agy_empty_prompt(line, p.x) || is_agy_whitespace_only_composer(p))
                && is_agy_pane(p) =>
        {
            Some("agy")
        }
        "eunice" if line == "›" && p.text.contains("↵ send") => Some("eunice"),
        "grok" if line == "❯" && super::has_live_grok_ui(&p.text) => Some("grok"),
        _ => None,
    }
}

async fn key(target: &str, key: &str) -> Result<(), String> {
    super::send_keys(target, &[key.into()]).await
}
fn owns_menu(p: &Pane, menu: &Menu) -> bool {
    match menu.agent.as_str() {
        "claude" => is_claude_pane(p),
        "codex" => ["codex", "node"].contains(&p.command.as_str()),
        "agy" => is_agy_pane(p),
        "eunice" => p.command == "eunice",
        "pi" => is_pi_pane(p),
        "grok" => p.command == "grok",
        "hermes" => {
            ["hermes", "heretic", "python", "python3"].contains(&p.command.as_str())
                && parse(&p.text).is_some_and(|m| m.agent == "hermes")
        }
        _ => false,
    }
}
async fn command(target: &str, text: &str) -> Result<(), String> {
    super::send_keys_literal(target, text).await?;
    sleep(Duration::from_millis(100)).await;
    key(target, "Enter").await
}
async fn changed(target: &str, before: &Menu) -> Result<Option<Menu>, String> {
    for _ in 0..40 {
        sleep(Duration::from_millis(50)).await;
        let p = snapshot(target).await?;
        match parse(&p.text) {
            Some(m) if m.fingerprint != before.fingerprint => return Ok(Some(m)),
            None if ready(&p).is_some() => return Ok(None),
            _ => {}
        }
    }
    Err("The CLI did not confirm the change. Check the terminal and reopen the picker.".into())
}

fn hermes_switch_confirmed(p: &Pane, menu: &Menu) -> bool {
    if ready(p) != Some("hermes") {
        return false;
    }
    let model = if menu.stage == "effort" {
        menu.title
            .split_once("Reasoning effort for ")
            .map(|(_, model)| model)
    } else {
        menu.options
            .get(menu.cursor)
            .map(|choice| choice.id.as_str())
    };
    let Some(model) = model else {
        return false;
    };
    let Some((_, confirmation)) = p.text.rsplit_once(&format!("✓ Model switched: {model}\n"))
    else {
        return false;
    };
    if confirmation.contains('✗') || confirmation.contains("cancelled") {
        return false;
    }
    if menu.stage == "effort" && menu.options[menu.cursor].label != "Keep current effort" {
        return confirmation.contains(&format!(
            "Reasoning effort: {}",
            menu.options[menu.cursor].id
        ));
    }
    true
}

async fn confirm_hermes_switch(target: &str, menu: &Menu) -> Result<(), String> {
    for _ in 0..200 {
        sleep(Duration::from_millis(50)).await;
        if hermes_switch_confirmed(&snapshot(target).await?, menu) {
            return Ok(());
        }
    }
    Err("Hermes has not confirmed the model and reasoning change. Check the terminal.".into())
}

fn hermes_filter(text: &str) -> Option<&str> {
    let start = text.rfind("╭─ ⚙ Model Picker — ")?;
    text[start..].rsplit_once("Filter: ")?
        .1
        .split_once('▏')
        .map(|(query, _)| query)
}

fn hermes_model_count(text: &str) -> Option<usize> {
    let title = text.rfind("╭─ ⚙ Model Picker — ")?;
    let hint = &text[title..];
    let count = regex::Regex::new(r"Select a model \((\d+) available\)").ok()?;
    count.captures(hint)?[1].parse().ok()
}

async fn settled_hermes_model(target: &str, title: &str) -> Result<(Pane, Menu), String> {
    // A burst of arrow keys can paint intermediate frames. Require two equal
    // snapshots before treating the viewport as the result of that burst.
    let mut previous = String::new();
    for _ in 0..30 {
        sleep(Duration::from_millis(75)).await;
        let pane = snapshot(target).await?;
        if let Some(menu) = parse(&pane.text) {
            if menu.agent == "hermes"
                && menu.stage == "model"
                && menu.title == title
                && owns_menu(&pane, &menu)
            {
                if menu.fingerprint == previous {
                    return Ok((pane, menu));
                }
                previous = menu.fingerprint;
            } else {
                return Err("The Hermes menu changed while reading models. Reopen it.".into());
            }
        }
    }
    Err("Hermes did not finish displaying its models. Reopen the picker.".into())
}

async fn model_arrows(target: &str, direction: &str, count: usize) -> Result<(), String> {
    if count > 0 {
        super::send_keys(target, &["-N".into(), count.to_string(), direction.into()]).await?;
    }
    Ok(())
}

async fn hermes_catalog(
    target: &str,
    mut pane: Pane,
    mut menu: Menu,
) -> Result<serde_json::Value, String> {
    if hermes_filter(&pane.text).is_some() {
        key(target, "Escape").await?; // Hermes clears its filter before closing.
        (pane, menu) = settled_hermes_model(target, &menu.title).await?;
    }
    let total =
        hermes_model_count(&pane.text).ok_or("Could not read the full Hermes model count.")?;
    if total == 0 || total > 2000 {
        return Err("Unsupported Hermes model count.".into());
    }
    if total > menu.options.len() {
        model_arrows(target, "Up", total).await?;
        (_, menu) = settled_hermes_model(target, &menu.title).await?;
        if menu.cursor != 0 {
            return Err("Could not reach the start of the Hermes model list.".into());
        }
        let mut all = menu.options.clone();
        let mut position = 0;
        while all.len() < total {
            let next_position = (all.len() + menu.options.len().saturating_sub(2)).min(total - 1);
            if next_position <= position {
                return Err("The Hermes model list stopped scrolling.".into());
            }
            model_arrows(target, "Down", next_position - position).await?;
            let (fresh, next) = settled_hermes_model(target, &menu.title).await?;
            if hermes_model_count(&fresh.text) != Some(total) {
                return Err("The Hermes model list changed. Reopen it.".into());
            }
            let offset = next_position
                .checked_sub(next.cursor)
                .ok_or("Unexpected Hermes cursor.")?;
            if offset >= all.len() {
                return Err("Hermes skipped model rows. Reopen the picker.".into());
            }
            let before = all.len();
            for (i, option) in next.options.iter().enumerate() {
                if offset + i < all.len() {
                    if all[offset + i] != *option {
                        return Err("The Hermes model list changed while scrolling.".into());
                    }
                } else {
                    all.push(option.clone());
                }
            }
            if all.len() <= before || all.len() > total {
                return Err("Could not read all Hermes models.".into());
            }
            position = next_position;
            menu = next;
        }
        model_arrows(target, "Up", total).await?;
        (_, menu) = settled_hermes_model(target, &menu.title).await?;
        if menu.cursor != 0 || !all.starts_with(&menu.options) {
            return Err("The Hermes menu changed before the catalog was ready.".into());
        }
        // Keep the native viewport fingerprint for subsequent actions, but
        // expose every choice. Clients select these choices by exact model ID.
        menu.options = all;
    }
    prepend_hermes_openrouter_models(&mut menu);
    Ok(serde_json::json!({"target": target, "menu": menu, "catalog_complete": true}))
}

const HERMES_OPENROUTER_TOP_MODELS: [&str; 2] = ["openrouter/auto", "openrouter/free"];
const HERMES_EFFORT_CHOICES: [(&str, &str); 9] = [
    ("minimal", "minimal"),
    ("low", "low"),
    ("medium", "medium"),
    ("high", "high"),
    ("xhigh", "xhigh"),
    ("max", "max"),
    ("ultra", "ultra"),
    ("none (disable reasoning)", "none"),
    ("Keep current effort", "Keep"),
];

fn is_hermes_openrouter(menu: &Menu) -> bool {
    menu.agent == "hermes"
        && menu.stage == "model"
        && menu
            .title
            .rsplit_once('—')
            .is_some_and(|(_, provider)| provider.trim().eq_ignore_ascii_case("OpenRouter"))
}

fn prepend_hermes_openrouter_models(menu: &mut Menu) {
    if !is_hermes_openrouter(menu) {
        return;
    }
    let mut options: Vec<Choice> = HERMES_OPENROUTER_TOP_MODELS
        .iter()
        .map(|&id| {
            menu.options
                .iter()
                .find(|opt| opt.id == id || opt.label == id)
                .cloned()
                .unwrap_or_else(|| Choice {
                    label: id.into(),
                    description: String::new(),
                    id: id.into(),
                    efforts: vec![],
                })
        })
        .collect();
    options.extend(menu.options.drain(..).filter(|opt| {
        !HERMES_OPENROUTER_TOP_MODELS.contains(&opt.id.as_str())
            && !HERMES_OPENROUTER_TOP_MODELS.contains(&opt.label.as_str())
    }));
    menu.options = options;
}

fn hermes_openrouter_effort_menu(menu: &Menu, model: &str, cursor: usize) -> Menu {
    Menu {
        agent: "hermes".into(),
        stage: "effort".into(),
        title: format!("⚙ Model Picker — Reasoning effort for {model}"),
        options: HERMES_EFFORT_CHOICES
            .iter()
            .map(|&(label, id)| Choice {
                label: label.into(),
                description: if menu.effort.as_deref() == Some(id) {
                    "current".into()
                } else {
                    String::new()
                },
                id: id.into(),
                efforts: vec![],
            })
            .collect(),
        cursor,
        effort: menu.effort.clone(),
        adjustable: false,
        session_only: true,
        fingerprint: menu.fingerprint.clone(),
    }
}

async fn switch_hermes_openrouter_model(
    target: &str,
    mut menu: Menu,
    model: &str,
    effort: Option<&str>,
) -> Result<serde_json::Value, String> {
    let requested = effort.filter(|s| !s.is_empty()).unwrap_or("minimal");
    let cursor = HERMES_EFFORT_CHOICES
        .iter()
        .position(|&(label, id)| id == requested || label == requested)
        .ok_or("Unsupported effort for this model.")?;
    let effort_menu = hermes_openrouter_effort_menu(&menu, model, cursor);
    let (_, effort_id) = HERMES_EFFORT_CHOICES[cursor];
    let mut closed = false;
    for _ in 0..4 {
        key(target, "Escape").await?;
        match changed(target, &menu).await? {
            Some(next) => menu = next,
            None => {
                closed = true;
                break;
            }
        }
    }
    if !closed {
        return Err("Close the remaining menu in the terminal.".into());
    }
    let before = snapshot(target).await?.text;
    let switch_cmd = if effort_id == "Keep" {
        format!("/model {model} --provider openrouter")
    } else {
        format!("/model {model} --provider openrouter --reasoning {effort_id}")
    };
    command(target, &switch_cmd).await?;
    for _ in 0..200 {
        sleep(Duration::from_millis(50)).await;
        let fresh = snapshot(target).await?;
        if fresh.text != before && hermes_switch_confirmed(&fresh, &effort_menu) {
            return Ok(serde_json::json!({"target": target, "closed": true, "applied": true}));
        }
    }
    Err("Hermes has not confirmed the model and reasoning change. Check the terminal.".into())
}

async fn filter_hermes_model(
    target: &str,
    pane: &Pane,
    menu: &Menu,
    model: &str,
) -> Result<Menu, String> {
    if model.is_empty()
        || model.len() > 256
        || !model
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._:/+-".contains(&c))
    {
        return Err("Invalid Hermes model ID.".into());
    }
    if hermes_filter(&pane.text).is_some() {
        key(target, "Escape").await?;
        settled_hermes_model(target, &menu.title).await?;
    }
    super::send_keys_literal(target, model).await?;
    let (fresh, filtered) = settled_hermes_model(target, &menu.title).await?;
    if hermes_filter(&fresh.text) != Some(model)
        || !filtered.options.iter().any(|opt| opt.id == model)
    {
        return Err("Hermes did not show that exact model. Reopen the picker.".into());
    }
    Ok(filtered)
}

fn validate_claude_session_id(raw: &str) -> Option<String> {
    let id = raw.trim();
    if id.is_empty() || id.len() > 128 || id.starts_with('-') {
        return None;
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return None;
    }
    Some(id.to_string())
}

fn is_claude_exit_prompt(line: &str) -> bool {
    !line.starts_with(char::is_whitespace)
        && line
            .trim()
            .strip_prefix('❯')
            .is_some_and(|rest| rest.trim() == "/exit")
}

/// Extract the `<SESSION_ID>` Claude Code prints after `/exit`:
///
///     Resume this session with:
///     claude --resume 4525795a-945c-4b61-ac87-be1e43ef2d66
///
/// Slices strictly below the `/exit` prompt from this restart so an older
/// `claude --resume` block in scrollback is never reused. A brand-new 0-turn
/// session exits cleanly without printing a resume hint (`Ok(None)`), whereas
/// a printed `Resume this session with:` whose ID cannot be validated fails
/// closed (`Err`) rather than starting an unresumed session over real work.
fn parse_claude_exit_resume(before: &str, after: &str) -> Result<Option<String>, String> {
    let after_lines: Vec<&str> = after.lines().collect();
    let post_exit: &[&str] = if let Some(idx) = after_lines
        .iter()
        .rposition(|line| is_claude_exit_prompt(line))
        .filter(|&idx| {
            !after_lines[idx + 1..]
                .iter()
                .any(|line| line.contains("Claude Code v"))
        }) {
        &after_lines[idx + 1..]
    } else {
        let before_resumes = before
            .lines()
            .filter(|l| l.trim().eq_ignore_ascii_case("Resume this session with:"))
            .count();
        let after_resumes = after_lines
            .iter()
            .filter(|l| l.trim().eq_ignore_ascii_case("Resume this session with:"))
            .count();
        if after_resumes > before_resumes {
            let idx = after_lines
                .iter()
                .rposition(|l| l.trim().eq_ignore_ascii_case("Resume this session with:"))
                .unwrap();
            &after_lines[idx..]
        } else {
            &[]
        }
    };

    if let Some(resume_idx) = post_exit
        .iter()
        .rposition(|l| l.trim().starts_with("Resume this session with:"))
    {
        for (offset, line) in post_exit[resume_idx..].iter().enumerate() {
            let candidate = if offset == 0 {
                line.trim()
                    .strip_prefix("Resume this session with:")
                    .map(str::trim)
                    .and_then(|rest| rest.strip_prefix("claude --resume "))
            } else {
                line.trim().strip_prefix("claude --resume ")
            };
            if let Some(raw_id) = candidate {
                return validate_claude_session_id(raw_id).map(Some).ok_or_else(|| {
                    "Claude exited, but its session ID could not be read safely. Check the terminal."
                        .into()
                });
            }
        }
        return Err(
            "Claude exited, but its session ID could not be read from the terminal output.".into(),
        );
    }

    for line in post_exit.iter().rev() {
        if let Some(raw_id) = line.trim().strip_prefix("claude --resume ") {
            return validate_claude_session_id(raw_id).map(Some).ok_or_else(|| {
                "Claude exited, but its session ID could not be read safely. Check the terminal."
                    .into()
            });
        }
    }

    Ok(None)
}

fn check_claude_restartable(p: &Pane) -> Result<(), String> {
    if !is_claude_pane(p) {
        return Err("Only a running Claude session can be restarted.".into());
    }
    if super::parse_working(&p.text).is_some() || claude_footer_busy(&p.text) {
        return Err("Wait for Claude to finish working before restarting.".into());
    }
    if super::picker::parse(&p.text).is_some() {
        return Err("Answer or close the active prompt in Claude before restarting.".into());
    }
    if ready(p) != Some("claude") {
        return Err("Leave Claude idle with an empty prompt before restarting.".into());
    }
    Ok(())
}

async fn capture_joined(target: &str, history_lines: usize) -> Result<String, String> {
    let out = super::hosts::tmux()
        .args([
            "capture-pane",
            "-p",
            "-J",
            "-t",
            target,
            "-S",
            &format!("-{history_lines}"),
        ])
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("Could not read this window.".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

async fn pane_foreground(target: &str) -> Result<(String, bool), String> {
    let out = super::hosts::tmux()
        .args([
            "display-message",
            "-p",
            "-t",
            target,
            "#{pane_current_command}\t#{pane_dead}",
        ])
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("This window has closed.".into());
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    let (cmd, dead) = raw
        .trim_end_matches('\n')
        .split_once('\t')
        .unwrap_or((raw.trim(), "0"));
    Ok((cmd.to_string(), dead == "1"))
}

async fn restart_claude(target: &str, mut p: Pane) -> Result<serde_json::Value, String> {
    // If Claude's own `/model` menu was left open, close it cleanly first.
    if let Some(mut menu) = parse(&p.text).filter(|m| m.agent == "claude" && owns_menu(&p, m)) {
        for _ in 0..4 {
            key(target, "Escape").await?;
            match changed(target, &menu).await? {
                Some(next) => menu = next,
                None => break,
            }
        }
        p = snapshot(target).await?;
    }
    check_claude_restartable(&p)?;

    let before = capture_joined(target, 120).await?;
    super::send_keys_literal(target, "/exit").await?;
    sleep(Duration::from_millis(180)).await;
    key(target, "Enter").await?;

    let mut exited = false;
    for tick in 0..100 {
        sleep(Duration::from_millis(100)).await;
        let (fg, dead) = pane_foreground(target).await?;
        if dead {
            return Err("The tmux pane closed when Claude exited.".into());
        }
        if !matches!(fg.as_str(), "claude" | "node") {
            exited = true;
            break;
        }
        if tick == 25 {
            if let Ok(cur) = snapshot(target).await {
                if is_claude_pane(&cur)
                    && cur
                        .input
                        .strip_prefix('❯')
                        .is_some_and(|rest| rest.trim() == "/exit")
                {
                    let _ = key(target, "Enter").await;
                }
            }
        }
    }
    if !exited {
        return Err("Claude did not exit after /exit. Check the terminal.".into());
    }

    // Let the shell finish painting Claude's goodbye + resume hint before reading.
    sleep(Duration::from_millis(150)).await;
    let first = capture_joined(target, 120).await?;
    sleep(Duration::from_millis(80)).await;
    let mut after = capture_joined(target, 120).await?;
    if after != first {
        sleep(Duration::from_millis(120)).await;
        after = capture_joined(target, 120).await?;
    }

    let session_id = parse_claude_exit_resume(&before, &after)?;
    let relaunch = match &session_id {
        Some(id) => format!("claude --yolo --resume {id}"),
        None => "claude --yolo".to_string(),
    };

    super::send_keys_literal(target, &relaunch).await?;
    sleep(Duration::from_millis(120)).await;
    key(target, "Enter").await?;
    super::auto_accept_trust_prompt(target.to_string());

    let mut saw_claude_proc = false;
    for tick in 0..100 {
        sleep(Duration::from_millis(150)).await;
        let fresh = snapshot(target).await?;
        if is_claude_pane(&fresh) {
            saw_claude_proc = true;
            if ready(&fresh) == Some("claude") || super::parse_working(&fresh.text).is_some() {
                return Ok(serde_json::json!({
                    "target": target,
                    "closed": true,
                    "restarted": true,
                    "session_id": session_id,
                    "command": relaunch,
                }));
            }
        } else if (saw_claude_proc || tick >= 28) && tick >= 15 {
            return Err(
                "Claude exited, but relaunching returned to the shell. Check the terminal.".into(),
            );
        }
    }

    let final_pane = snapshot(target).await?;
    if is_claude_pane(&final_pane) {
        return Ok(serde_json::json!({
            "target": target,
            "closed": true,
            "restarted": true,
            "session_id": session_id,
            "command": relaunch,
        }));
    }
    Err("Claude did not finish starting after relaunch. Check the terminal.".into())
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct PiState {
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    current_provider: Option<String>,
    #[serde(default)]
    current_model: Option<String>,
    #[serde(default)]
    thinking_level: Option<String>,
    #[serde(default)]
    providers: Vec<PiProvider>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct PiProvider {
    id: String,
    name: String,
    #[serde(default)]
    models: Vec<PiModel>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct PiModel {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    reasoning: bool,
    #[serde(default)]
    efforts: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "stage", rename_all = "lowercase")]
enum PiPickerState {
    Provider {
        #[serde(default)]
        cursor: Option<usize>,
    },
    Model {
        provider: String,
        #[serde(default)]
        cursor: Option<usize>,
    },
    Effort {
        provider: String,
        model: String,
        #[serde(default)]
        cursor: Option<usize>,
    },
}

struct PiMeta {
    session_id: String,
    picker: Option<PiPickerState>,
    result: Option<serde_json::Value>,
    sync_nonce: String,
}

fn pi_buffer_name(target: &str) -> String {
    let sanitized: String = target
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .collect();
    format!(
        "pi_state_{}",
        if sanitized.is_empty() {
            "default"
        } else {
            &sanitized
        }
    )
}

fn validate_pi_token(raw: &str) -> Result<String, String> {
    let token = raw.trim();
    if token.is_empty()
        || token.len() > 200
        || token.starts_with('-')
        || !token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '/' | '+' | '-'))
    {
        return Err("Invalid Pi model setting.".into());
    }
    Ok(token.to_string())
}

fn validate_pi_session_id(raw: &str) -> Option<String> {
    let id = raw.trim();
    if id.is_empty() || id.len() > 128 || id.starts_with('-') {
        return None;
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return None;
    }
    Some(id.to_string())
}

async fn read_pi_meta(target: &str) -> Result<PiMeta, String> {
    let out = super::hosts::tmux()
        .args([
            "display-message",
            "-p",
            "-t",
            target,
            "#{@pi_session_id}\t#{@pi_picker}\t#{@pi_model_result}\t#{@pi_sync_nonce}",
        ])
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("This window has closed.".into());
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    let mut parts = raw.trim_end_matches('\n').split('\t');
    let session_id = parts.next().unwrap_or("").trim().to_string();
    let picker = parts
        .next()
        .and_then(|s| serde_json::from_str::<PiPickerState>(s.trim()).ok());
    let result = parts
        .next()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(s.trim()).ok());
    let sync_nonce = parts.next().unwrap_or("").trim().to_string();
    Ok(PiMeta {
        session_id,
        picker,
        result,
        sync_nonce,
    })
}

async fn read_pi_state(target: &str) -> Option<PiState> {
    let out = super::hosts::tmux()
        .args(["show-buffer", "-b", &pi_buffer_name(target)])
        .output()
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice::<PiState>(&out.stdout)
        .ok()
        .filter(|s| !s.providers.is_empty())
}

async fn set_pi_picker(target: &str, state: Option<&PiPickerState>) -> Result<(), String> {
    match state {
        Some(st) => {
            let encoded = serde_json::to_string(st).map_err(|e| e.to_string())?;
            let status = super::hosts::tmux()
                .args(["set-option", "-p", "-t", target, "@pi_picker", &encoded])
                .status()
                .await
                .map_err(|e| e.to_string())?;
            if !status.success() {
                return Err("Could not save Pi picker state.".into());
            }
        }
        None => {
            let _ = super::hosts::tmux()
                .args(["set-option", "-p", "-u", "-t", target, "@pi_picker"])
                .status()
                .await;
        }
    }
    Ok(())
}

async fn clear_pi_pane_state(target: &str) {
    for opt in [
        "@pi_session_id",
        "@pi_picker",
        "@pi_model_result",
        "@pi_sync_nonce",
    ] {
        let _ = super::hosts::tmux()
            .args(["set-option", "-p", "-u", "-t", target, opt])
            .status()
            .await;
    }
    let _ = super::hosts::tmux()
        .args(["delete-buffer", "-b", &pi_buffer_name(target)])
        .status()
        .await;
}

async fn unwind_pi_native_overlay(target: &str, p: &mut Pane) -> Result<(), String> {
    if !is_pi_pane(p) || !has_pi_native_overlay(&p.text) {
        return Ok(());
    }
    for _ in 0..2 {
        key(target, "Escape").await?;
        for _ in 0..20 {
            sleep(Duration::from_millis(50)).await;
            let fresh = snapshot(target).await?;
            if !has_pi_native_overlay(&fresh.text) {
                *p = fresh;
                return Ok(());
            }
        }
    }
    *p = snapshot(target).await?;
    Ok(())
}

fn prepend_pi_openrouter_models(options: &mut Vec<Choice>) {
    let mut pinned: Vec<Choice> = HERMES_OPENROUTER_TOP_MODELS
        .iter()
        .filter_map(|&id| {
            options
                .iter()
                .find(|opt| opt.id == id || opt.label == id)
                .cloned()
        })
        .collect();
    if pinned.is_empty() {
        return;
    }
    pinned.extend(options.drain(..).filter(|opt| {
        !HERMES_OPENROUTER_TOP_MODELS.contains(&opt.id.as_str())
            && !HERMES_OPENROUTER_TOP_MODELS.contains(&opt.label.as_str())
    }));
    *options = pinned;
}

const PI_PROVIDER_PRIORITY: &[&str] = &["abliteration", "local-qwen", "ollama", "openrouter"];

fn pi_provider_rank(id: &str) -> usize {
    PI_PROVIDER_PRIORITY
        .iter()
        .position(|&p| p == id)
        .unwrap_or(PI_PROVIDER_PRIORITY.len())
}

fn build_pi_menu(catalog: &PiState, picker: &PiPickerState) -> Option<Menu> {
    let mut providers: Vec<&PiProvider> = catalog
        .providers
        .iter()
        .filter(|p| !p.models.is_empty())
        .collect();
    if providers.is_empty() {
        return None;
    }
    providers.sort_by(|a, b| {
        let ra = pi_provider_rank(&a.id);
        let rb = pi_provider_rank(&b.id);
        ra.cmp(&rb).then_with(|| {
            if ra < PI_PROVIDER_PRIORITY.len() {
                std::cmp::Ordering::Equal
            } else {
                a.name.to_lowercase().cmp(&b.name.to_lowercase())
            }
        })
    });
    let current_effort = catalog
        .thinking_level
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "medium".into());

    let mut menu = match picker {
        PiPickerState::Provider { cursor } => {
            let options: Vec<Choice> = providers
                .iter()
                .map(|prov| {
                    let count = prov.models.len();
                    let noun = if count == 1 { "model" } else { "models" };
                    let is_cur = catalog.current_provider.as_deref() == Some(prov.id.as_str());
                    Choice {
                        label: format!("{} ({count} {noun})", prov.name),
                        description: if is_cur {
                            "current".into()
                        } else {
                            String::new()
                        },
                        id: prov.id.clone(),
                        efforts: vec![],
                    }
                })
                .collect();
            let resolved_cursor = cursor
                .filter(|&c| c < options.len())
                .or_else(|| {
                    options.iter().position(|opt| {
                        catalog.current_provider.as_deref() == Some(opt.id.as_str())
                    })
                })
                .unwrap_or(0);
            Menu {
                agent: "pi".into(),
                stage: "provider".into(),
                title: "Select provider".into(),
                options,
                cursor: resolved_cursor,
                effort: Some(current_effort),
                adjustable: false,
                session_only: true,
                fingerprint: String::new(),
            }
        }
        PiPickerState::Model { provider, cursor } => {
            let prov = providers.iter().copied().find(|p| p.id == *provider)?;
            let mut options: Vec<Choice> = prov
                .models
                .iter()
                .map(|m| {
                    let is_cur = catalog.current_provider.as_deref() == Some(prov.id.as_str())
                        && catalog.current_model.as_deref() == Some(m.id.as_str());
                    let mut desc = Vec::new();
                    if !m.name.is_empty() && m.name != m.id {
                        desc.push(m.name.as_str());
                    }
                    if is_cur {
                        desc.push("current");
                    }
                    Choice {
                        label: m.id.clone(),
                        description: desc.join(" · "),
                        id: m.id.clone(),
                        efforts: m.efforts.clone(),
                    }
                })
                .collect();
            if prov.id.eq_ignore_ascii_case("openrouter") {
                prepend_pi_openrouter_models(&mut options);
            }
            let resolved_cursor = cursor
                .filter(|&c| c < options.len())
                .or_else(|| {
                    (catalog.current_provider.as_deref() == Some(prov.id.as_str()))
                        .then(|| {
                            options.iter().position(|opt| {
                                catalog.current_model.as_deref() == Some(opt.id.as_str())
                            })
                        })
                        .flatten()
                })
                .unwrap_or(0);
            Menu {
                agent: "pi".into(),
                stage: "model".into(),
                title: format!("⚙ Model Picker — {}", prov.name),
                options,
                cursor: resolved_cursor,
                effort: Some(current_effort),
                adjustable: false,
                session_only: true,
                fingerprint: String::new(),
            }
        }
        PiPickerState::Effort {
            provider,
            model,
            cursor,
        } => {
            let prov = providers.iter().copied().find(|p| p.id == *provider)?;
            let m = prov.models.iter().find(|m| m.id == *model)?;
            let raw_efforts: Vec<&str> = if m.efforts.is_empty() {
                vec!["off"]
            } else {
                m.efforts.iter().map(String::as_str).collect()
            };
            let mut options: Vec<Choice> = raw_efforts
                .into_iter()
                .map(|eff| Choice {
                    label: if eff == "off" {
                        "off (disable thinking)".into()
                    } else {
                        eff.into()
                    },
                    description: if current_effort == eff {
                        "current".into()
                    } else {
                        String::new()
                    },
                    id: eff.into(),
                    efforts: vec![],
                })
                .collect();
            options.push(Choice {
                label: "Keep current effort".into(),
                description: String::new(),
                id: "Keep".into(),
                efforts: vec![],
            });
            let resolved_cursor = cursor
                .filter(|&c| c < options.len())
                .or_else(|| options.iter().position(|opt| opt.id == current_effort))
                .unwrap_or(0);
            Menu {
                agent: "pi".into(),
                stage: "effort".into(),
                title: format!("⚙ Model Picker — Reasoning effort for {}", m.id),
                options,
                cursor: resolved_cursor,
                effort: Some(current_effort),
                adjustable: false,
                session_only: true,
                fingerprint: String::new(),
            }
        }
    };
    if menu.options.is_empty() {
        return None;
    }
    menu.fingerprint = fingerprint(&menu);
    Some(menu)
}

async fn ensure_pi_state(target: &str) -> Result<PiState, String> {
    if let Some(state) = read_pi_state(target).await {
        return Ok(state);
    }
    let p = snapshot(target).await?;
    if ready(&p) != Some("pi") {
        return Err("Wait for Pi to finish and leave its input empty before changing models.".into());
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
        .to_string();
    command(target, &format!("/pi-tmux-sync {nonce}")).await?;
    for _ in 0..100 {
        sleep(Duration::from_millis(50)).await;
        if let Ok(meta) = read_pi_meta(target).await {
            if meta.sync_nonce == nonce {
                if let Some(state) = read_pi_state(target).await {
                    return Ok(state);
                }
                break;
            }
        }
    }
    Err("Could not read Pi's model catalog. Check the terminal and reopen the picker.".into())
}

async fn apply_pi_model(
    target: &str,
    provider: &str,
    model: &str,
    effort: &str,
) -> Result<(), String> {
    let provider = validate_pi_token(provider)?;
    let model = validate_pi_token(model)?;
    let effort = validate_pi_token(effort)?;
    let p = snapshot(target).await?;
    if ready(&p) != Some("pi") {
        return Err("Leave Pi idle with an empty prompt before applying model settings.".into());
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
        .to_string();
    command(
        target,
        &format!("/pi-tmux-apply {provider} {model} {effort} {nonce}"),
    )
    .await?;
    for _ in 0..160 {
        sleep(Duration::from_millis(50)).await;
        let Ok(meta) = read_pi_meta(target).await else {
            continue;
        };
        let Some(result) = meta.result.filter(|r| r["nonce"] == nonce) else {
            continue;
        };
        if result["success"] != true {
            return Err(result["error"]
                .as_str()
                .unwrap_or("Pi could not apply these model settings.")
                .to_string());
        }
        for _ in 0..40 {
            let fresh = snapshot(target).await?;
            if ready(&fresh) == Some("pi") {
                return Ok(());
            }
            sleep(Duration::from_millis(50)).await;
        }
        return Ok(());
    }
    Err("Pi has not confirmed the model and reasoning change. Check the terminal.".into())
}

async fn perform_pi_model(
    req: &Request,
    target: &str,
    mut p: Pane,
) -> Result<serde_json::Value, String> {
    if req.action == "inspect" {
        let meta = read_pi_meta(target).await?;
        if ready(&p) == Some("pi") {
            if let Some(picker_state) = meta.picker {
                if let Some(catalog) = read_pi_state(target).await {
                    if let Some(menu) = build_pi_menu(&catalog, &picker_state) {
                        return Ok(serde_json::json!({
                            "target": target,
                            "menu": menu,
                            "catalog_complete": true,
                        }));
                    }
                }
            }
            return Ok(serde_json::json!({"target": target, "closed": true, "recovered": true}));
        }
        return Err("The current model menu could not be read. Check the terminal before reopening the picker.".into());
    }

    if req.action == "open" {
        unwind_pi_native_overlay(target, &mut p).await?;
        if ready(&p) != Some("pi") {
            return Err(
                "Wait for Pi to finish and leave its input empty before changing models.".into(),
            );
        }
        let catalog = ensure_pi_state(target).await?;
        let picker_state = PiPickerState::Provider { cursor: None };
        let menu = build_pi_menu(&catalog, &picker_state)
            .ok_or("Pi reported no available model providers.")?;
        set_pi_picker(target, Some(&picker_state)).await?;
        return Ok(serde_json::json!({
            "target": target,
            "menu": menu,
            "catalog_complete": true,
        }));
    }

    if req.action == "cancel" {
        set_pi_picker(target, None).await?;
        return Ok(serde_json::json!({"target": target, "closed": true}));
    }

    if ready(&p) != Some("pi") {
        return Err("Wait for Pi and leave its input empty before changing models.".into());
    }
    let meta = read_pi_meta(target).await?;
    let picker_state = meta
        .picker
        .ok_or("The model menu has closed. Reopen it to continue.")?;
    let catalog = ensure_pi_state(target).await?;
    let menu = build_pi_menu(&catalog, &picker_state)
        .ok_or("The model menu changed elsewhere. Reopen it to refresh the choices.")?;
    if menu.fingerprint != req.fingerprint {
        return Err("The model menu changed elsewhere. Reopen it to refresh the choices.".into());
    }

    match req.action.as_str() {
        "catalog" => Ok(serde_json::json!({
            "target": target,
            "menu": menu,
            "catalog_complete": true,
        })),
        "select" => match picker_state {
            PiPickerState::Provider { .. } => {
                let idx = req
                    .index
                    .filter(|&i| i < menu.options.len())
                    .ok_or("Choose a listed option.")?;
                let provider_id = menu.options[idx].id.clone();
                let next_state = PiPickerState::Model {
                    provider: provider_id,
                    cursor: None,
                };
                let next_menu = build_pi_menu(&catalog, &next_state)
                    .ok_or("Selected provider has no available models.")?;
                set_pi_picker(target, Some(&next_state)).await?;
                Ok(serde_json::json!({
                    "target": target,
                    "menu": next_menu,
                    "closed": false,
                    "applied": false,
                    "catalog_complete": true,
                }))
            }
            PiPickerState::Model { provider, .. } => {
                let chosen_id = if let Some(model_id) = req.model.as_deref().filter(|s| !s.is_empty()) {
                    model_id.to_string()
                } else {
                    let idx = req
                        .index
                        .filter(|&i| i < menu.options.len())
                        .ok_or("Choose a listed option.")?;
                    menu.options[idx].id.clone()
                };
                let prov = catalog
                    .providers
                    .iter()
                    .find(|pr| pr.id == provider)
                    .ok_or("Choose a listed provider.")?;
                let pi_model = prov
                    .models
                    .iter()
                    .find(|m| m.id == chosen_id)
                    .ok_or("Choose a listed model.")?;
                if !pi_model.reasoning {
                    apply_pi_model(target, &provider, &pi_model.id, "off").await?;
                    set_pi_picker(target, None).await?;
                    return Ok(serde_json::json!({
                        "target": target,
                        "menu": serde_json::Value::Null,
                        "closed": true,
                        "applied": true,
                    }));
                }
                let next_state = PiPickerState::Effort {
                    provider,
                    model: pi_model.id.clone(),
                    cursor: None,
                };
                let next_menu = build_pi_menu(&catalog, &next_state)
                    .ok_or("Could not read effort levels for this model.")?;
                set_pi_picker(target, Some(&next_state)).await?;
                Ok(serde_json::json!({
                    "target": target,
                    "menu": next_menu,
                    "closed": false,
                    "applied": false,
                    "catalog_complete": true,
                }))
            }
            PiPickerState::Effort {
                provider, model, ..
            } => {
                let idx = req
                    .index
                    .filter(|&i| i < menu.options.len())
                    .ok_or("Choose a listed option.")?;
                let next_state = PiPickerState::Effort {
                    provider,
                    model,
                    cursor: Some(idx),
                };
                let next_menu = build_pi_menu(&catalog, &next_state)
                    .ok_or("Could not update effort selection.")?;
                set_pi_picker(target, Some(&next_state)).await?;
                Ok(serde_json::json!({"target": target, "menu": next_menu}))
            }
        },
        "back" => match picker_state {
            PiPickerState::Effort { provider, .. } => {
                let next_state = PiPickerState::Model {
                    provider,
                    cursor: None,
                };
                let next_menu =
                    build_pi_menu(&catalog, &next_state).ok_or("The model menu closed.")?;
                set_pi_picker(target, Some(&next_state)).await?;
                Ok(serde_json::json!({
                    "target": target,
                    "menu": next_menu,
                    "catalog_complete": true,
                }))
            }
            PiPickerState::Model { .. } => {
                let next_state = PiPickerState::Provider { cursor: None };
                let next_menu =
                    build_pi_menu(&catalog, &next_state).ok_or("The model menu closed.")?;
                set_pi_picker(target, Some(&next_state)).await?;
                Ok(serde_json::json!({
                    "target": target,
                    "menu": next_menu,
                    "catalog_complete": true,
                }))
            }
            PiPickerState::Provider { .. } => {
                Ok(serde_json::json!({"target": target, "menu": menu}))
            }
        },
        "apply" => match picker_state {
            PiPickerState::Effort {
                provider, model, ..
            } => {
                let effort_id = if let Some(req_eff) = req.effort.as_deref().filter(|s| !s.is_empty())
                {
                    menu.options
                        .iter()
                        .find(|o| o.id == req_eff || o.label == req_eff)
                        .map(|o| o.id.clone())
                        .ok_or("Unsupported effort for this model.")?
                } else {
                    menu.options
                        .get(menu.cursor)
                        .map(|o| o.id.clone())
                        .ok_or("Choose a Pi model and reasoning level first.")?
                };
                apply_pi_model(target, &provider, &model, &effort_id).await?;
                set_pi_picker(target, None).await?;
                Ok(serde_json::json!({
                    "target": target,
                    "closed": true,
                    "applied": true,
                }))
            }
            _ => Err("Choose a Pi model and reasoning level first.".into()),
        },
        _ => Err("Unsupported model action.".into()),
    }
}

fn parse_pi_exit_resume(before: &str, after: &str) -> Result<Option<String>, String> {
    fn extract_id(line: &str) -> Option<&str> {
        let trimmed = line.trim();
        trimmed
            .strip_prefix("To resume this session:")
            .map(str::trim)
            .and_then(|rest| rest.strip_prefix("pi --session "))
            .or_else(|| trimmed.strip_prefix("pi --session "))
    }
    let before_count = before.lines().filter(|l| extract_id(l).is_some()).count();
    let after_matches: Vec<&str> = after.lines().filter_map(extract_id).collect();
    if after_matches.len() > before_count {
        let raw_id = after_matches.last().copied().unwrap_or("");
        return validate_pi_session_id(raw_id).map(Some).ok_or_else(|| {
            "Pi exited, but its session ID could not be read safely. Check the terminal.".into()
        });
    }
    Ok(None)
}

fn check_pi_restartable(p: &Pane) -> Result<(), String> {
    if !is_pi_pane(p) {
        return Err("Only a running Claude or Pi session can be restarted.".into());
    }
    if super::parse_working(&p.text).is_some() {
        return Err("Wait for Pi to finish working before restarting.".into());
    }
    if super::picker::parse(&p.text).is_some() || super::picker::awaiting_typed_reply(&p.text) {
        return Err("Answer or close the active prompt in Pi before restarting.".into());
    }
    if ready(p) != Some("pi") {
        return Err("Leave Pi idle with an empty prompt before restarting.".into());
    }
    Ok(())
}

async fn restart_pi(target: &str, mut p: Pane) -> Result<serde_json::Value, String> {
    let _ = set_pi_picker(target, None).await;
    unwind_pi_native_overlay(target, &mut p).await?;
    check_pi_restartable(&p)?;

    let pre_meta = read_pi_meta(target).await.ok();
    let stored_session_id = pre_meta
        .as_ref()
        .and_then(|m| validate_pi_session_id(&m.session_id));

    let before = capture_joined(target, 120).await?;
    clear_pi_pane_state(target).await;

    super::send_keys_literal(target, "/quit").await?;
    sleep(Duration::from_millis(180)).await;
    key(target, "Enter").await?;

    let mut exited = false;
    for tick in 0..100 {
        sleep(Duration::from_millis(100)).await;
        let (fg, dead) = pane_foreground(target).await?;
        if dead {
            return Err("The tmux pane closed when Pi exited.".into());
        }
        if !matches!(fg.as_str(), "pi" | "node") {
            exited = true;
            break;
        }
        if matches!(tick, 18 | 35) {
            if let Ok(cur) = snapshot(target).await {
                if is_pi_pane(&cur) && has_pending_exit_input(&cur.input, "/quit") {
                    let _ = key(target, "Enter").await;
                }
            }
        }
    }
    if !exited {
        return Err("Pi did not exit after /quit. Check the terminal.".into());
    }

    sleep(Duration::from_millis(150)).await;
    let first = capture_joined(target, 120).await?;
    sleep(Duration::from_millis(80)).await;
    let mut after = capture_joined(target, 120).await?;
    if after != first {
        sleep(Duration::from_millis(120)).await;
        after = capture_joined(target, 120).await?;
    }

    let printed_session_id = parse_pi_exit_resume(&before, &after)?;
    let session_id = printed_session_id.or(stored_session_id);
    let relaunch = match &session_id {
        Some(id) => format!("pi --tui-mode regular --approve --session-id {id}"),
        None => "pi --tui-mode regular --approve".to_string(),
    };

    super::send_keys_literal(target, &relaunch).await?;
    sleep(Duration::from_millis(120)).await;
    key(target, "Enter").await?;
    super::auto_accept_trust_prompt(target.to_string());

    let mut saw_pi_proc = false;
    for tick in 0..100 {
        sleep(Duration::from_millis(150)).await;
        let fresh = snapshot(target).await?;
        if is_pi_pane(&fresh) {
            saw_pi_proc = true;
            if ready(&fresh) == Some("pi") || super::parse_working(&fresh.text).is_some() {
                return Ok(serde_json::json!({
                    "target": target,
                    "closed": true,
                    "restarted": true,
                    "agent": "pi",
                    "session_id": session_id,
                    "command": relaunch,
                }));
            }
        } else if (saw_pi_proc || tick >= 28) && tick >= 15 {
            return Err(
                "Pi exited, but relaunching returned to the shell. Check the terminal.".into(),
            );
        }
    }

    let final_pane = snapshot(target).await?;
    if is_pi_pane(&final_pane) {
        return Ok(serde_json::json!({
            "target": target,
            "closed": true,
            "restarted": true,
            "agent": "pi",
            "session_id": session_id,
            "command": relaunch,
        }));
    }
    Err("Pi did not finish starting after relaunch. Check the terminal.".into())
}

fn parse_runtime_target(raw: Option<&str>) -> Result<super::Agent, String> {
    let raw = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Choose a runtime to switch to.".to_string())?;
    let agent = super::Agent::parse(raw).ok_or_else(|| format!("Unknown runtime: {raw}"))?;
    match agent {
        super::Agent::Claude
        | super::Agent::Agy
        | super::Agent::Pi
        | super::Agent::Grok
        | super::Agent::Heretic => Ok(agent),
        _ => Err(format!("Runtime is disabled: {}", agent.name())),
    }
}

fn is_agent_foreground(cmd: &str) -> bool {
    matches!(
        cmd,
        "claude"
            | "codex"
            | "agy"
            | "eunice"
            | "hermes"
            | "heretic"
            | "pi"
            | "grok"
            | "node"
            | "python"
            | "python3"
    )
}

fn exit_slash_command(agent: super::AgentKind) -> &'static str {
    match agent {
        super::AgentKind::Eunice | super::AgentKind::Pi => "/quit",
        super::AgentKind::Claude
        | super::AgentKind::Codex
        | super::AgentKind::Agy
        | super::AgentKind::Hermes
        | super::AgentKind::Heretic
        | super::AgentKind::Grok => "/exit",
    }
}

async fn cancel_grok_menu(target: &str) -> Result<(), String> {
    key(target, "Escape").await?;
    sleep(Duration::from_millis(120)).await;
    key(target, "C-c").await?;
    for _ in 0..40 {
        sleep(Duration::from_millis(50)).await;
        let p = snapshot(target).await?;
        if parse(&p.text).is_none() && ready(&p) == Some("grok") {
            return Ok(());
        }
    }
    Err("Close the remaining menu in the terminal.".into())
}

fn has_pending_exit_input(input: &str, exit_cmd: &str) -> bool {
    let trimmed = input.trim();
    trimmed == exit_cmd
        || trimmed
            .rsplit_once(['❯', '›', '>'])
            .is_some_and(|(_, rest)| rest.trim() == exit_cmd)
}

fn check_runtime_switchable(p: &Pane, dest: super::Agent) -> Result<super::AgentKind, String> {
    let current = super::detect_running_agent(&p.text, &p.command)
        .ok_or_else(|| "No running CLI session was detected in this window.".to_string())?;
    if current == dest.kind() {
        return Err(format!("This window is already running {}.", dest.label()));
    }
    if super::parse_working(&p.text).is_some()
        || (current == super::AgentKind::Claude && claude_footer_busy(&p.text))
    {
        return Err(format!(
            "Wait for {} to finish working before switching runtimes.",
            current.label()
        ));
    }
    if super::picker::parse(&p.text).is_some()
        || super::picker::awaiting_typed_reply(&p.text)
        || super::picker::codex_question_back_key(&p.text).is_some()
    {
        return Err(format!(
            "Answer or close the active prompt in {} before switching runtimes.",
            current.label()
        ));
    }
    if ready(p).is_none() {
        return Err(format!(
            "Leave {} idle with an empty prompt before switching runtimes.",
            current.label()
        ));
    }
    Ok(current)
}

async fn change_runtime(
    target: &str,
    mut p: Pane,
    dest: super::Agent,
) -> Result<serde_json::Value, String> {
    if super::detect_running_agent(&p.text, &p.command) == Some(dest.kind()) {
        return Err(format!("This window is already running {}.", dest.label()));
    }
    // Unwind an open native `/model` dialog before sending the CLI's exit command.
    if is_pi_pane(&p) {
        let _ = set_pi_picker(target, None).await;
        unwind_pi_native_overlay(target, &mut p).await?;
    } else if parse(&p.text).is_some_and(|m| m.agent == "grok" && owns_menu(&p, &m)) {
        cancel_grok_menu(target).await?;
        p = snapshot(target).await?;
    } else if let Some(mut menu) = parse(&p.text).filter(|m| m.agent != "eunice" && owns_menu(&p, m)) {
        for _ in 0..4 {
            key(target, "Escape").await?;
            match changed(target, &menu).await? {
                Some(next) => menu = next,
                None => break,
            }
        }
        p = snapshot(target).await?;
    }
    let current = check_runtime_switchable(&p, dest)?;
    let exit_cmd = exit_slash_command(current);

    super::send_keys_literal(target, exit_cmd).await?;
    sleep(Duration::from_millis(180)).await;
    key(target, "Enter").await?;

    let mut exited = false;
    for tick in 0..100 {
        sleep(Duration::from_millis(100)).await;
        let (fg, dead) = pane_foreground(target).await?;
        if dead {
            return Err(format!(
                "The tmux pane closed when {} exited.",
                current.label()
            ));
        }
        if !is_agent_foreground(&fg) {
            exited = true;
            break;
        }
        if matches!(tick, 12 | 30) {
            if let Ok(cur) = snapshot(target).await {
                if super::detect_running_agent(&cur.text, &cur.command) == Some(current)
                    && has_pending_exit_input(&cur.input, exit_cmd)
                {
                    let _ = key(target, "Enter").await;
                }
            }
        }
    }
    if !exited {
        return Err(format!(
            "{} did not exit after {}. Check the terminal.",
            current.label(),
            exit_cmd
        ));
    }

    if current == super::AgentKind::Eunice {
        let _ = super::hosts::tmux()
            .args([
                "set-option",
                "-p",
                "-u",
                "-t",
                target,
                "@eunice_model_settings",
            ])
            .status()
            .await;
        let _ = super::hosts::tmux()
            .args([
                "set-option",
                "-p",
                "-u",
                "-t",
                target,
                "@eunice_model_result",
            ])
            .status()
            .await;
    } else if current == super::AgentKind::Pi {
        clear_pi_pane_state(target).await;
    }

    sleep(Duration::from_millis(150)).await;
    if let Ok(project_dir) = super::read_pane_cwd(target).await {
        let _ = super::host_instruction_links(&project_dir).await;
    }

    let launch = dest.command();
    super::send_keys_literal(target, launch).await?;
    sleep(Duration::from_millis(120)).await;
    key(target, "Enter").await?;
    super::auto_accept_trust_prompt(target.to_string());

    let dest_kind = dest.kind();
    let mut saw_agent_proc = false;
    for tick in 0..100 {
        sleep(Duration::from_millis(150)).await;
        let fresh = snapshot(target).await?;
        if is_agent_foreground(&fresh.command) {
            saw_agent_proc = true;
            if super::detect_running_agent(&fresh.text, &fresh.command) == Some(dest_kind)
                && (ready(&fresh).is_some() || super::parse_working(&fresh.text).is_some())
            {
                return Ok(serde_json::json!({
                    "target": target,
                    "closed": true,
                    "switched": true,
                    "agent": dest.name(),
                    "command": launch,
                }));
            }
        } else if (saw_agent_proc || tick >= 28) && tick >= 15 {
            return Err(format!(
                "Exited {}, but launching {} returned to the shell. Check the terminal.",
                current.label(),
                dest.label()
            ));
        }
    }

    let final_pane = snapshot(target).await?;
    if super::detect_running_agent(&final_pane.text, &final_pane.command) == Some(dest_kind)
        || (matches!(
            dest,
            super::Agent::Claude
                | super::Agent::Agy
                | super::Agent::Pi
                | super::Agent::Grok
                | super::Agent::Heretic
        ) && final_pane.command == dest.name())
    {
        return Ok(serde_json::json!({
            "target": target,
            "closed": true,
            "switched": true,
            "agent": dest.name(),
            "command": launch,
        }));
    }
    Err(format!(
        "{} did not finish starting after launch. Check the terminal.",
        dest.label()
    ))
}

#[derive(Deserialize)]
pub struct Request {
    target: String,
    action: String,
    #[serde(default)]
    fingerprint: String,
    index: Option<usize>,
    delta: Option<i32>,
    model: Option<String>,
    effort: Option<String>,
    agent: Option<String>,
}

async fn perform(req: Request) -> Result<serde_json::Value, String> {
    let runtime_dest = if req.action == "change_runtime" {
        Some(parse_runtime_target(req.agent.as_deref())?)
    } else {
        None
    };
    let p = snapshot(&req.target).await?;
    let target = p.target.clone();
    if let Some(dest) = runtime_dest {
        return change_runtime(&target, p, dest).await;
    }
    if req.action == "restart" {
        if is_pi_pane(&p) {
            return restart_pi(&target, p).await;
        }
        if is_claude_pane(&p) {
            return restart_claude(&target, p).await;
        }
        return Err("Only a running Claude or Pi session can be restarted.".into());
    }
    if is_pi_pane(&p) {
        return perform_pi_model(&req, &target, p).await;
    }
    if req.action == "inspect" {
        // Recover a lost HTTP response without sending any keys. The pane lock
        // lets an earlier action finish before we read its resulting state.
        if let Some(menu) = parse(&p.text) {
            if owns_menu(&p, &menu) {
                return Ok(serde_json::json!({"target": target, "menu": menu}));
            }
        } else if ready(&p).is_some() {
            return Ok(serde_json::json!({"target": target, "closed": true, "recovered": true}));
        }
        return Err("The current model menu could not be read. Check the terminal before reopening the picker.".into());
    }
    if req.action == "open" {
        if let Some(menu) = parse(&p.text) {
            if menu.agent != "eunice" {
                if !owns_menu(&p, &menu) {
                    return Err("The CLI in this window has changed.".into());
                }
                return Ok(serde_json::json!({"target": target, "menu": menu}));
            }
        }
        let agent = ready(&p).ok_or(
            "Wait for the CLI to finish and leave its input empty before changing models.",
        )?;
        if agent == "eunice" && !p.text.trim_end().ends_with("/model") {
            return Err("This Eunice process predates live model switching. Start a window with the updated CLI to use the picker.".into());
        }
        if agent == "eunice" {
            let cleared = super::hosts::tmux()
                .args([
                    "set-option",
                    "-p",
                    "-t",
                    &target,
                    "@eunice_model_settings",
                    "",
                ])
                .status()
                .await
                .map_err(|e| e.to_string())?;
            if !cleared.success() {
                return Err("Could not refresh Eunice settings.".into());
            }
        }
        if agent == "grok" {
            super::send_keys_literal(&target, "/model ").await?;
        } else {
            command(
                &target,
                if agent == "eunice" {
                    "/model --tmux"
                } else {
                    "/model"
                },
            )
            .await?;
        }
        for _ in 0..200 {
            sleep(Duration::from_millis(50)).await;
            if let Some(menu) = parse(&snapshot(&target).await?.text) {
                if menu.agent == agent {
                    return Ok(serde_json::json!({"target": target, "menu": menu}));
                }
            }
        }
        return Err("The model menu did not open. Check the terminal before trying again.".into());
    }
    let mut menu = parse(&p.text).ok_or("The model menu has closed. Reopen it to continue.")?;
    if menu.fingerprint != req.fingerprint {
        return Err("The model menu changed elsewhere. Reopen it to refresh the choices.".into());
    }
    // A shell printing a previous menu is not an agent. Pin every action to the
    // resolved pane id and check its foreground process again.
    if !owns_menu(&p, &menu) {
        return Err("The CLI in this window has changed.".into());
    }
    if req.action == "catalog" && menu.agent == "hermes" && menu.stage == "model" {
        return hermes_catalog(&target, p, menu).await;
    }
    if menu.agent == "eunice" {
        if ready(&p) != Some("eunice") {
            return Err("Wait for Eunice and leave its input empty.".into());
        }
        if req.action == "cancel" {
            return Ok(serde_json::json!({"target": target, "closed": true}));
        }
        if req.action != "apply" {
            return Err("Unsupported action.".into());
        }
        let selected = menu
            .options
            .iter()
            .find(|m| Some(&m.id) == req.model.as_ref())
            .ok_or("Choose a listed model.")?;
        let effort = req.effort.as_deref().unwrap_or("default");
        if !selected.efforts.iter().any(|e| e == effort) {
            return Err("Unsupported effort for this model.".into());
        }
        super::validate_model(&selected.id)?;
        super::validate_model(effort)?;
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
            .to_string();
        command(
            &target,
            &format!("/model {} {} {}", selected.id, effort, nonce),
        )
        .await?;
        for _ in 0..200 {
            sleep(Duration::from_millis(50)).await;
            let fresh = snapshot(&target).await?;
            if ready(&fresh) == Some("eunice") {
                if let Some(result) = fresh.result.filter(|r| r["nonce"] == nonce) {
                    if result["success"] == true {
                        return Ok(
                            serde_json::json!({"target": target, "closed": true, "applied": true}),
                        );
                    }
                    return Err(result["error"]
                        .as_str()
                        .unwrap_or("Eunice could not apply these settings.")
                        .to_string());
                }
            }
        }
        return Err("Eunice has not confirmed the change. Check the terminal.".into());
    }
    match req.action.as_str() {
        "select" => {
            if is_hermes_openrouter(&menu)
                && req
                    .model
                    .as_deref()
                    .is_some_and(|m| HERMES_OPENROUTER_TOP_MODELS.contains(&m))
                && !menu
                    .options
                    .iter()
                    .any(|opt| Some(opt.id.as_str()) == req.model.as_deref())
            {
                let model = req.model.as_deref().unwrap();
                if hermes_filter(&p.text).is_some() {
                    key(&target, "Escape").await?;
                    (_, menu) = settled_hermes_model(&target, &menu.title).await?;
                }
                let cursor = match req.index {
                    Some(i) if i < HERMES_EFFORT_CHOICES.len() => i,
                    Some(_) => return Err("Choose a listed option.".into()),
                    None => 0,
                };
                let next = hermes_openrouter_effort_menu(&menu, model, cursor);
                return Ok(if req.index.is_some() {
                    serde_json::json!({"target": target, "menu": next})
                } else {
                    serde_json::json!({"target": target, "menu": next, "closed": false, "applied": false})
                });
            }
            let index = if menu.agent == "hermes" && menu.stage == "model" && req.model.is_some() {
                let model = req.model.as_deref().unwrap();
                menu = filter_hermes_model(&target, &p, &menu, model).await?;
                menu.options
                    .iter()
                    .position(|opt| opt.id == model)
                    .ok_or("Choose a listed model.")?
            } else {
                req.index
                    .filter(|i| *i < menu.options.len())
                    .ok_or("Choose a listed option.")?
            };
            for _ in 0..64 {
                if menu.cursor == index {
                    break;
                }
                let labels = menu.options.clone();
                key(&target, if index > menu.cursor { "Down" } else { "Up" }).await?;
                menu = changed(&target, &menu)
                    .await?
                    .ok_or("The menu closed while selecting. Nothing was applied.")?;
                if menu.options != labels {
                    return Err("The choices changed. Reopen the picker.".into());
                }
            }
            if menu.cursor != index {
                return Err("Could not select that option.".into());
            }
            // Codex enters its per-model effort screen without committing yet.
            if (menu.agent == "codex"
                && (menu.stage == "model"
                    || menu.options[index].label.starts_with("More reasoning")))
                || (menu.agent == "hermes" && ["provider", "model"].contains(&menu.stage.as_str()))
            {
                key(&target, "Enter").await?;
                let next = changed(&target, &menu).await?;
                if menu.agent == "hermes" && next.is_none() {
                    confirm_hermes_switch(&target, &menu).await?;
                }
                return Ok(
                    serde_json::json!({"target": target, "menu": next, "closed": next.is_none(), "applied": next.is_none()}),
                );
            }
        }
        "effort" if menu.adjustable => {
            key(
                &target,
                if req.delta == Some(-1) {
                    "Left"
                } else if req.delta == Some(1) {
                    "Right"
                } else {
                    return Err("Invalid effort direction.".into());
                },
            )
            .await?;
            // At an endpoint the native slider may stay put.
            sleep(Duration::from_millis(250)).await;
            menu = parse(&snapshot(&target).await?.text).ok_or("The model menu closed.")?;
        }
        "back" if ["codex", "hermes"].contains(&menu.agent.as_str()) && menu.stage == "effort" => {
            key(&target, "Escape").await?;
            menu = changed(&target, &menu)
                .await?
                .ok_or("The model menu closed.")?;
        }
        "back" if is_hermes_openrouter(&menu) => {}
        "cancel" => {
            if menu.agent == "grok" {
                cancel_grok_menu(&target).await?;
                return Ok(serde_json::json!({"target": target, "closed": true}));
            }
            for _ in 0..4 {
                key(&target, "Escape").await?;
                match changed(&target, &menu).await? {
                    Some(next) => menu = next,
                    None => return Ok(serde_json::json!({"target": target, "closed": true})),
                }
            }
            return Err("Close the remaining menu in the terminal.".into());
        }
        "apply" => {
            if is_hermes_openrouter(&menu) {
                let Some(model) = req
                    .model
                    .as_deref()
                    .filter(|m| HERMES_OPENROUTER_TOP_MODELS.contains(m))
                else {
                    return Err("Choose a Hermes model and reasoning level first.".into());
                };
                return switch_hermes_openrouter_model(
                    &target,
                    menu,
                    model,
                    req.effort.as_deref(),
                )
                .await;
            }
            if menu.agent == "hermes" && menu.stage != "effort" {
                return Err("Choose a Hermes model and reasoning level first.".into());
            }
            if menu.agent == "codex"
                && (menu.stage != "effort"
                    || menu.options[menu.cursor]
                        .label
                        .starts_with("More reasoning"))
            {
                return Err("Choose a model and effort first.".into());
            }
            key(
                &target,
                if menu.agent == "claude" && menu.session_only {
                    "s"
                } else {
                    "Enter"
                },
            )
            .await?;
            if menu.agent == "hermes" {
                confirm_hermes_switch(&target, &menu).await?;
                return Ok(serde_json::json!({"target": target, "closed": true, "applied": true}));
            }
            for _ in 0..40 {
                sleep(Duration::from_millis(50)).await;
                let p = snapshot(&target).await?;
                if parse(&p.text).is_none() && ready(&p).is_some() {
                    return Ok(
                        serde_json::json!({"target": target, "closed": true, "applied": true}),
                    );
                }
            }
            if let Some(next) = parse(&snapshot(&target).await?.text) {
                return Ok(serde_json::json!({"target": target, "menu": next}));
            }
            return Ok(serde_json::json!({"target": target, "closed": true, "applied": true}));
        }
        _ => return Err("Unsupported model action.".into()),
    }
    Ok(serde_json::json!({"target": target, "menu": menu}))
}

pub async fn handle(Json(req): Json<Request>) -> (StatusCode, Json<serde_json::Value>) {
    let (target, _guard) = match super::lock_pane_action(&req.target).await {
        Ok(locked) => locked,
        Err(error) => {
            return (
                StatusCode::CONFLICT,
                Json(serde_json::json!({"success":false,"error":error})),
            )
        }
    };
    match perform(Request { target, ..req }).await {
        Ok(mut data) => {
            data["success"] = true.into();
            (StatusCode::OK, Json(data))
        }
        Err(error) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({"success": false, "error": error})),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_model_and_effort_screens() {
        for (text, agent, count, cursor, effort) in [
            (
                include_str!("../tests/fixtures/session_model/claude_model.txt"),
                "claude",
                5,
                1,
                Some("xhigh"),
            ),
            (
                include_str!("../tests/fixtures/session_model/claude_haiku.txt"),
                "claude",
                5,
                4,
                None,
            ),
            (
                include_str!("../tests/fixtures/session_model/agy_pro.txt"),
                "agy",
                7,
                3,
                Some("low"),
            ),
            (
                include_str!("../tests/fixtures/session_model/agy_fixed_effort.txt"),
                "agy",
                7,
                4,
                None,
            ),
            (
                include_str!("../tests/fixtures/session_model/agy_1_2_pro.txt"),
                "agy",
                7,
                0,
                Some("high"),
            ),
            (
                include_str!("../tests/fixtures/session_model/agy_1_2_fixed_effort.txt"),
                "agy",
                7,
                4,
                None,
            ),
            (
                include_str!("../tests/fixtures/session_model/codex_model.txt"),
                "codex",
                7,
                0,
                None,
            ),
            (
                include_str!("../tests/fixtures/session_model/codex_effort.txt"),
                "codex",
                5,
                3,
                None,
            ),
            (
                include_str!("../tests/fixtures/session_model/codex_more_effort.txt"),
                "codex",
                2,
                0,
                None,
            ),
        ] {
            let m = parse(text).expect(agent);
            assert_eq!(
                (
                    m.agent.as_str(),
                    m.options.len(),
                    m.cursor,
                    m.effort.as_deref()
                ),
                (agent, count, cursor, effort)
            );
            assert!(
                parse(&format!("{text}\n$ echo hello\n")).is_none(),
                "stale {agent} menu"
            );
            assert!(
                parse(&format!("{}\n$ ", text.trim_end())).is_none(),
                "adjacent shell after {agent}"
            );
        }
    }
    #[test]
    fn parses_live_hermes_provider_and_model_dialogs() {
        let provider = "\
  Reasoning effort:  medium
╭─ ⚙ Model Picker — Select Provider ───╮
│ Current: z-ai/glm-5.3-flash on OpenRouter │
│   Mixture of Agents (1 model)              │
│ ❯ OpenRouter (50 models)  ← current       │
│   Anthropic (13 models)                    │
│   Cancel                                   │
╰─────────────────────────────────────────────╯
────────
❯ Ask anything
────────
";
        let menu = parse(provider).expect("Hermes provider menu");
        assert_eq!(
            (
                menu.agent.as_str(),
                menu.stage.as_str(),
                menu.options.len(),
                menu.cursor
            ),
            ("hermes", "provider", 3, 1)
        );
        assert_eq!(menu.effort.as_deref(), Some("medium"));

        let models = provider.replace(
            "Select Provider",
            "OpenRouter",
        ).replace(
            "\u{2502} Current: z-ai/glm-5.3-flash on OpenRouter \u{2502}\n\u{2502}   Mixture of Agents (1 model)              \u{2502}\n\u{2502} ❯ OpenRouter (50 models)  ← current       \u{2502}\n\u{2502}   Anthropic (13 models)                    \u{2502}",
            "\u{2502} Select a model (2 available) — type to filter \u{2502}\n\u{2502} ❯ z-ai/glm-5.3-flash                         \u{2502}\n\u{2502}   anthropic/claude-sonnet-5                 \u{2502}\n\u{2502}   ← Back                                    \u{2502}",
        );
        let menu = parse(&models).expect("Hermes model menu");
        assert_eq!(
            (menu.stage.as_str(), menu.options.len(), menu.cursor),
            ("model", 2, 0)
        );
        assert!(!menu.adjustable);
    }

    #[test]
    fn rejects_a_stale_hermes_dialog() {
        let pane = "╭─ ⚙ Model Picker — Select Provider ─╮\n│ ❯ OpenRouter (50 models) │\n╰──╯\n❯ Ask anything\n───\nordinary output\n$ ";
        assert!(parse(pane).is_none());
    }
    #[test]
    fn hermes_requires_model_and_effort_confirmation() {
        let mut menu = parse(include_str!(
            "../tests/fixtures/session_model/hermes_effort.txt"
        ))
        .unwrap();
        menu.cursor = 3;
        let mut p = Pane {
            target: "%0".into(),
            command: "python".into(),
            x: 7,
            y: 0,
            input: "test ❯ Ask anything".into(),
            result: None,
            text: "✓ Model switched: z-ai/glm-5.3-flash\nReasoning effort: high\n ☤ glm-5.3-flash │ ctx --\ntest ❯ Ask anything\n".into(),
        };
        assert!(hermes_switch_confirmed(&p, &menu));
        p.text = p.text.replace("effort: high", "effort: medium");
        assert!(!hermes_switch_confirmed(&p, &menu));
        p.text = p
            .text
            .replace("effort: medium", "effort: high\nModel switch cancelled.");
        assert!(!hermes_switch_confirmed(&p, &menu));
        p.text = " ☤ glm-5.3-flash │ ctx --\ntest ❯ Ask anything\n".into();
        assert!(!hermes_switch_confirmed(&p, &menu));
    }
    #[test]
    fn parses_captured_hermes_stages_with_padding_and_profile_prompt() {
        for (text, stage, count, cursor) in [
            (
                include_str!("../tests/fixtures/session_model/hermes_provider.txt"),
                "provider",
                8,
                1,
            ),
            (
                include_str!("../tests/fixtures/session_model/hermes_model.txt"),
                "model",
                1,
                0,
            ),
            (
                include_str!("../tests/fixtures/session_model/hermes_effort.txt"),
                "effort",
                9,
                0,
            ),
        ] {
            let menu = parse(text).expect(stage);
            assert_eq!(
                (
                    menu.agent.as_str(),
                    menu.stage.as_str(),
                    menu.options.len(),
                    menu.cursor
                ),
                ("hermes", stage, count, cursor)
            );
            assert!(parse(&format!("{text}\n$ ")).is_none());
            assert!(parse(&text.replace(
                "test ❯ Plan a feature, then build it step by step",
                "unrelated output"
            ))
            .is_none());
            let mut p = Pane {
                target: "%0".into(),
                command: "python".into(),
                x: 7,
                y: 0,
                text: text.into(),
                input: "test ❯ Plan a feature, then build it step by step".into(),
                result: None,
            };
            assert!(owns_menu(&p, &menu));
            assert_eq!(ready(&p), None);
            p.command = "bash".into();
            assert!(!owns_menu(&p, &menu));
            if stage == "effort" {
                assert_eq!(menu.options[2].label, "medium");
                assert_eq!(menu.options[2].description, "current");
                assert_eq!(menu.options[7].id, "none");
            }
        }
    }
    #[test]
    fn hermes_is_ready_after_context_usage_replaces_ctx_placeholder() {
        let idle = include_str!("../tests/fixtures/hermes/idle_after_turn.txt");
        assert!(!idle.contains("ctx "));
        let input = idle.lines().find(|line| line.starts_with('❯')).unwrap();
        let mut p = Pane {
            target: "%14".into(),
            command: "python".into(),
            x: 2,
            y: 0,
            text: idle.into(),
            input: input.into(),
            result: None,
        };
        assert_eq!(ready(&p), Some("hermes"));
        let busy = "☤ ❯ msg=interrupt · /queue · /bg · /steer · Ctrl+C cancel\n";
        p.text = format!("{busy}{idle}");
        assert_eq!(
            ready(&p),
            Some("hermes"),
            "stale busy footer must not block an idle picker"
        );
        p.text = format!("{idle}{busy}");
        assert_eq!(
            ready(&p),
            None,
            "live busy footer must still block the picker"
        );
        p.text = idle.into();
        p.x = 3;
        assert_eq!(ready(&p), None, "typed input remains protected");
        p.x = 2;
        p.command = "bash".into();
        assert_eq!(ready(&p), None);
    }

    #[test]
    fn refuses_busy_or_nonempty_composers() {
        let mut p = Pane {
            target: "%1".into(),
            command: "claude".into(),
            x: 2,
            y: 0,
            text: "❯\n".into(),
            input: "❯".into(),
            result: None,
        };
        assert_eq!(ready(&p), Some("claude"));
        p.text = "❯ draft\n".into();
        p.input = "❯ draft".into();
        assert_eq!(ready(&p), None);
        p.input = "❯".into();
        p.text = "❯\n✻ Working… (5s · esc to interrupt)\n".into();
        assert_eq!(ready(&p), None);
        p.text = "❯\n".into();
        p.command = "bash".into();
        assert_eq!(ready(&p), None);

        p.command = "python".into();
        p.x = 2;
        p.input = "❯ Ask anything".into();
        p.text = " ☤ glm-5.3-flash │ ctx --\n❯ Ask anything\n".into();
        assert_eq!(ready(&p), Some("hermes"));
        p.text.push_str(&"\n".repeat(50));
        assert_eq!(ready(&p), Some("hermes"));
        p.input = "test ❯ Plan a feature, then build it step by step".into();
        p.x = 7;
        assert_eq!(ready(&p), Some("hermes"));
        p.x = 8;
        assert_eq!(ready(&p), None);
        p.x = 7;
        p.text = "ordinary Python output".into();
        assert_eq!(ready(&p), None);
    }

    #[test]
    fn agy_is_ready_with_bare_prompt_or_mode_placeholder() {
        let mut p = Pane {
            target: "%2".into(),
            command: "agy".into(),
            x: 2,
            y: 0,
            text: ">\n? for shortcuts   auto · Gemini 4 Carbon · medium\n".into(),
            input: ">".into(),
            result: None,
        };
        assert_eq!(ready(&p), Some("agy"));

        p.input = "> Auto mode: edits & safe commands auto-approved (shift+tab to cycle)".into();
        p.text = format!(
            "{}\n? for shortcuts   auto · Gemini 4 Carbon · medium\n",
            p.input
        );
        assert_eq!(ready(&p), Some("agy"));

        // Narrow mobile panes may wrap or truncate the placeholder while cursor stays at x=2.
        p.input = "> Plan mode: research & plan only".into();
        assert_eq!(ready(&p), Some("agy"));

        // Non-empty draft or moved cursor blocks ready().
        p.x = 3;
        assert_eq!(ready(&p), None);
        p.x = 2;
        p.input = "> fix the bug".into();
        assert_eq!(ready(&p), None);

        // Busy footer blocks ready().
        p.input = "> Auto mode: edits & safe commands auto-approved (shift+tab to cycle)".into();
        p.text = format!(
            "{}\nesc to cancel   auto · Gemini 4 Carbon · medium\n",
            p.input
        );
        assert_eq!(ready(&p), None);
    }

    #[test]
    fn agy_is_ready_with_whitespace_only_multiline_composer() {
        let rule = "─".repeat(80);
        let idle = format!(
            "  Done!\n\n{rule}\n>\n\n\n{rule}\n                                                   auto · Gemini 4 Neon · medium\n"
        );
        let mut p = Pane {
            target: "%15".into(),
            command: "agy".into(),
            x: 2,
            y: 5,
            text: idle,
            input: String::new(),
            result: None,
        };
        assert_eq!(ready(&p), Some("agy"));
        assert_eq!(
            check_runtime_switchable(&p, crate::Agent::Claude),
            Ok(crate::AgentKind::Agy)
        );

        // Actual draft text on the first composer line must block ready().
        p.text = format!(
            "  Done!\n\n{rule}\n> fix the bug\n\n\n{rule}\n                                                   auto · Gemini 4 Neon · medium\n"
        );
        assert_eq!(ready(&p), None);

        // Actual draft text on a middle continuation line must block ready().
        p.text = format!(
            "  Done!\n\n{rule}\n>\n  still typing\n\n{rule}\n                                                   auto · Gemini 4 Neon · medium\n"
        );
        assert_eq!(ready(&p), None);

        // Busy footer must still block ready() even with blank continuation lines.
        p.text = format!(
            "  Working...\n\n{rule}\n>\n\n\n{rule}\nesc to cancel                                      auto · Gemini 4 Neon · medium\n"
        );
        assert_eq!(ready(&p), None);
    }

    #[test]
    fn prepends_openrouter_auto_and_free_to_hermes_openrouter_catalog() {
        let mut menu = parse(include_str!(
            "../tests/fixtures/session_model/hermes_model.txt"
        ))
        .unwrap();
        let original_fp = menu.fingerprint.clone();
        prepend_hermes_openrouter_models(&mut menu);
        assert_eq!(
            menu.options.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(),
            vec!["openrouter/auto", "openrouter/free", "z-ai/glm-5.3-flash"]
        );
        assert_eq!(menu.fingerprint, original_fp);
        prepend_hermes_openrouter_models(&mut menu);
        assert_eq!(menu.options.len(), 3, "must not duplicate pinned models");

        menu.effort = Some("medium".into());
        let effort = hermes_openrouter_effort_menu(&menu, "openrouter/auto", 3);
        assert_eq!(effort.stage, "effort");
        assert_eq!(
            effort.title,
            "⚙ Model Picker — Reasoning effort for openrouter/auto"
        );
        assert_eq!(effort.options.len(), 9);
        assert_eq!(effort.options[2].description, "current");
        assert_eq!(effort.options[3].id, "high");
        assert_eq!(effort.fingerprint, original_fp);
    }

    #[test]
    fn parses_claude_exit_resume_and_ignores_stale_scrollback() {
        let before = "\
xeb@host:~/p/tmux$ claude --yolo
Resume this session with:
claude --resume 00000000-0000-0000-0000-000000000000
xeb@host:~/p/tmux$ claude --yolo --resume 00000000-0000-0000-0000-000000000000
 ▐▛███▛█   Claude Code v2.1.311
▝▜██████▀  Opus 4.7 · Claude Pro
────────────────────────────────────────
❯\u{a0}
────────────────────────────────────────
  ⏵⏵ bypass permissions on · ✔ Update installed · Restart to update
";
        let after_with_turn = "\
xeb@host:~/p/tmux$ claude --yolo
Resume this session with:
claude --resume 00000000-0000-0000-0000-000000000000
xeb@host:~/p/tmux$ claude --yolo --resume 00000000-0000-0000-0000-000000000000
 ▐▛███▛█   Claude Code v2.1.311
▝▜██████▀  Opus 4.7 · Claude Pro
────────────────────────────────────────
❯\u{a0}/exit
────────────────────────────────────────
  ❯ /exit                               Exit the CLI
    /context                            Visualize current context usage
Resume this session with:
claude --resume 4525795a-945c-4b61-ac87-be1e43ef2d66
xeb@host:~/p/tmux$ ";
        assert_eq!(
            parse_claude_exit_resume(before, after_with_turn).unwrap(),
            Some("4525795a-945c-4b61-ac87-be1e43ef2d66".into())
        );

        // A 0-turn session prints no new resume block; stale scrollback above
        // the current `/exit` must never be mistaken for it.
        let after_zero_turns = "\
xeb@host:~/p/tmux$ claude --yolo
Resume this session with:
claude --resume 00000000-0000-0000-0000-000000000000
xeb@host:~/p/tmux$ claude --yolo
 ▐▛███▛█   Claude Code v2.1.311
▝▜██████▀  Haiku 5.5 · Claude Pro
────────────────────────────────────────
❯\u{a0}/exit
────────────────────────────────────────
  ❯ /exit                               Exit the CLI
xeb@host:~/p/tmux$ ";
        assert_eq!(
            parse_claude_exit_resume(before, after_zero_turns).unwrap(),
            None
        );

        // Fallback when a TUI clears its `/exit` line on shutdown.
        let after_cleared_prompt = format!(
            "{before}\nResume this session with:\nclaude --resume named_session-12\nxeb@host:~/p/tmux$ "
        );
        assert_eq!(
            parse_claude_exit_resume(before, &after_cleared_prompt).unwrap(),
            Some("named_session-12".into())
        );

        // Unsafe characters in a printed resume line fail closed.
        let injected = after_with_turn.replace(
            "4525795a-945c-4b61-ac87-be1e43ef2d66",
            "4525795a; touch /tmp/nope",
        );
        assert!(parse_claude_exit_resume(before, &injected).is_err());
        let flag_like = after_with_turn.replace(
            "4525795a-945c-4b61-ac87-be1e43ef2d66",
            "--evil-flag",
        );
        assert!(parse_claude_exit_resume(before, &flag_like).is_err());
    }

    #[test]
    fn claude_restart_requires_idle_empty_claude_composer() {
        let mut p = Pane {
            target: "%23".into(),
            command: "claude".into(),
            x: 2,
            y: 0,
            text: "Claude Code v2.1.310\n❯\n  ⏵⏵ bypass permissions on · ✔ Update installed · Restart to update\n".into(),
            input: "❯".into(),
            result: None,
        };
        assert!(check_claude_restartable(&p).is_ok());

        p.command = "node".into();
        assert!(check_claude_restartable(&p).is_ok());

        p.command = "codex".into();
        assert!(check_claude_restartable(&p).is_err());

        p.command = "claude".into();
        p.input = "❯ half-typed prompt".into();
        p.x = 18;
        assert!(check_claude_restartable(&p).is_err());

        p.input = "❯".into();
        p.x = 2;
        p.text = "❯\n✻ Wrangling… (4s · esc to interrupt)\n".into();
        assert!(check_claude_restartable(&p).is_err());

        // Sub-1s startup of a Claude turn before "(1s ...)" appears on the spinner:
        p.text = "· Contemplating…\n────\n❯\n────\n  ⏵⏵ bypass permissions on · esc to interrupt\n".into();
        assert!(check_claude_restartable(&p).is_err());
        assert_eq!(ready(&p), None);
    }

    #[test]
    fn pi_composer_readiness_requires_idle_empty_composer_without_overlays() {
        let idle = "\
pi v1.5.0
────────────────────────────────────────
 
────────────────────────────────────────
~/p/tmux (main)
0.9%/262k (auto)  (abliteration) abliterated-model-large-v2 • medium
";
        let mut p = Pane {
            target: "%31".into(),
            command: "pi".into(),
            x: 0,
            y: 2,
            text: idle.into(),
            input: "".into(),
            result: None,
        };
        assert_eq!(ready(&p), Some("pi"));

        // Non-empty draft or moved cursor blocks ready().
        p.x = 3;
        assert_eq!(ready(&p), None);
        p.x = 0;
        p.input = "draft".into();
        p.text = idle.replace("\n \n", "\ndraft\n");
        assert_eq!(ready(&p), None);

        // Busy top composer border blocks ready().
        p.input = "".into();
        p.text = "\
pi v1.5.0
── ⠸ Working ───────────────────────────
 
────────────────────────────────────────
~/p/tmux (main)
0.9%/262k (auto)  (abliteration) abliterated-model-large-v2 • medium
"
        .into();
        assert_eq!(ready(&p), None);

        // Native /model overlay blocks ready().
        p.text = "\
╭──────────────────────────────────────╮
│ Select model (all providers)         │
│ ❯ abliteration/abliterated-model     │
╰──────────────────────────────────────╯
~/p/tmux (main)
0.9%/262k (auto)  (abliteration) abliterated-model-large-v2 • medium
"
        .into();
        assert_eq!(ready(&p), None);

        // Active question picker blocks ready().
        p.text = "\
────────────────────────────────────────
 Choose mode
 ❯ 1. Fast
   2. Safe
   3. Type something.
────────────────────────────────────────
 ↑↓ navigate • enter select • esc cancel
~/p/tmux (main)
0.9%/262k (auto)  (abliteration) abliterated-model-large-v2 • medium
"
        .into();
        assert_eq!(ready(&p), None);
    }

    #[test]
    fn builds_pi_provider_model_and_effort_menus_and_pins_openrouter_models() {
        let catalog = PiState {
            session_id: Some("sess-123".into()),
            current_provider: Some("abliteration".into()),
            current_model: Some("abliterated-model-large-v2".into()),
            thinking_level: Some("medium".into()),
            providers: vec![
                PiProvider {
                    id: "abliteration".into(),
                    name: "Abliteration AI".into(),
                    models: vec![PiModel {
                        id: "abliterated-model-large-v2".into(),
                        name: "Abliterated Model Large v2".into(),
                        reasoning: true,
                        efforts: vec!["off".into(), "low".into(), "medium".into(), "high".into()],
                    }],
                },
                PiProvider {
                    id: "openrouter".into(),
                    name: "OpenRouter".into(),
                    models: vec![
                        PiModel {
                            id: "z-ai/glm-5-turbo".into(),
                            name: "GLM 5 Turbo".into(),
                            reasoning: true,
                            efforts: vec!["off".into(), "medium".into(), "high".into()],
                        },
                        PiModel {
                            id: "openrouter/free".into(),
                            name: "Free Models Router".into(),
                            reasoning: false,
                            efforts: vec!["off".into()],
                        },
                        PiModel {
                            id: "openrouter/auto".into(),
                            name: "Auto Router".into(),
                            reasoning: true,
                            efforts: vec!["off".into(), "low".into(), "medium".into(), "high".into()],
                        },
                    ],
                },
                PiProvider {
                    id: "ollama".into(),
                    name: "Ollama (Local)".into(),
                    models: vec![
                        PiModel {
                            id: "cyberstrike:latest".into(),
                            name: "Huihui CyberStrike-OffSec-35B (abliterated · 22.6GB)".into(),
                            reasoning: true,
                            efforts: vec![
                                "off".into(),
                                "minimal".into(),
                                "low".into(),
                                "medium".into(),
                                "high".into(),
                            ],
                        },
                        PiModel {
                            id: "heretic:latest".into(),
                            name: "Qwen3.8-27B-Heretic (abliterated · 17.2GB)".into(),
                            reasoning: true,
                            efforts: vec![
                                "off".into(),
                                "minimal".into(),
                                "low".into(),
                                "medium".into(),
                                "high".into(),
                            ],
                        },
                    ],
                },
                PiProvider {
                    id: "azure".into(),
                    name: "Azure".into(),
                    models: vec![PiModel {
                        id: "gpt-4.1".into(),
                        name: "GPT-4.1".into(),
                        reasoning: false,
                        efforts: vec!["off".into()],
                    }],
                },
                PiProvider {
                    id: "local-qwen".into(),
                    name: "Local Qwen".into(),
                    models: vec![PiModel {
                        id: "qwen3.8-27b".into(),
                        name: "Qwen3.8-27B UD-Q4_K_XL (vision · RTX 4090)".into(),
                        reasoning: true,
                        efforts: vec![
                            "off".into(),
                            "minimal".into(),
                            "low".into(),
                            "medium".into(),
                            "high".into(),
                        ],
                    }],
                },
            ],
        };

        let prov = build_pi_menu(&catalog, &PiPickerState::Provider { cursor: None })
            .expect("provider menu");
        assert_eq!((prov.agent.as_str(), prov.stage.as_str(), prov.cursor), ("pi", "provider", 0));
        assert_eq!(prov.options.len(), 5);
        assert_eq!(
            prov.options.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(),
            vec!["abliteration", "local-qwen", "ollama", "openrouter", "azure"]
        );
        assert_eq!(prov.effort.as_deref(), Some("medium"));

        let qwen_models = build_pi_menu(
            &catalog,
            &PiPickerState::Model {
                provider: "local-qwen".into(),
                cursor: None,
            },
        )
        .expect("local-qwen models");
        assert_eq!(qwen_models.options.len(), 1);
        assert_eq!(qwen_models.options[0].id, "qwen3.8-27b");
        assert_eq!(
            qwen_models.options[0].description,
            "Qwen3.8-27B UD-Q4_K_XL (vision · RTX 4090)"
        );

        let ollama_models = build_pi_menu(
            &catalog,
            &PiPickerState::Model {
                provider: "ollama".into(),
                cursor: None,
            },
        )
        .expect("ollama models");
        assert_eq!(
            ollama_models.options.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(),
            vec!["cyberstrike:latest", "heretic:latest"]
        );

        let models = build_pi_menu(
            &catalog,
            &PiPickerState::Model {
                provider: "openrouter".into(),
                cursor: None,
            },
        )
        .expect("openrouter models");
        assert_eq!(models.stage, "model");
        assert!(models.title.contains("OpenRouter"));
        assert_eq!(
            models.options.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(),
            vec!["openrouter/auto", "openrouter/free", "z-ai/glm-5-turbo"]
        );

        let effort = build_pi_menu(
            &catalog,
            &PiPickerState::Effort {
                provider: "abliteration".into(),
                model: "abliterated-model-large-v2".into(),
                cursor: None,
            },
        )
        .expect("effort menu");
        assert_eq!((effort.stage.as_str(), effort.cursor), ("effort", 2));
        assert_eq!(effort.options[2].id, "medium");
        assert_eq!(effort.options[2].description, "current");
    }

    #[test]
    fn parses_pi_exit_resume_and_validates_pi_restart_readiness() {
        let before = "\
xeb@host:~/p/tmux$ pi --tui-mode regular --approve
Resume this session with:
  pi --session 00000000-0000-0000-0000-000000000000
xeb@host:~/p/tmux$ pi --tui-mode regular --approve
────────────────────────────────────────
 
────────────────────────────────────────
~/p/tmux (main)
0.9%/262k (auto)  (abliteration) abliterated-model-large-v2 • medium
";
        let after_with_turn = format!(
            "{before}\n/quit\nResume this session with:\n  pi --session 8b3a5f12-2d9e-4c11-9f00-123456789abc\nxeb@host:~/p/tmux$ "
        );
        assert_eq!(
            parse_pi_exit_resume(before, &after_with_turn).unwrap(),
            Some("8b3a5f12-2d9e-4c11-9f00-123456789abc".into())
        );

        let after_zero_turns = format!("{before}\n/quit\nxeb@host:~/p/tmux$ ");
        assert_eq!(parse_pi_exit_resume(before, &after_zero_turns).unwrap(), None);

        let injected = after_with_turn.replace(
            "8b3a5f12-2d9e-4c11-9f00-123456789abc",
            "8b3a5f12; touch /tmp/nope",
        );
        assert!(parse_pi_exit_resume(before, &injected).is_err());

        let mut p = Pane {
            target: "%32".into(),
            command: "pi".into(),
            x: 0,
            y: 1,
            text: "────────────────────────────────────────\n \n────────────────────────────────────────\n~/p/tmux (main)\n0.9%/262k (auto)  (abliteration) abliterated-model-large-v2 • medium\n".into(),
            input: "".into(),
            result: None,
        };
        assert!(check_pi_restartable(&p).is_ok());
        p.x = 4;
        p.input = "test".into();
        assert!(check_pi_restartable(&p).is_err());
    }

    #[test]
    fn runtime_switch_validates_target_and_requires_idle_different_agent() {
        use crate::{Agent, AgentKind};
        assert_eq!(parse_runtime_target(Some("agy")), Ok(Agent::Agy));
        assert_eq!(parse_runtime_target(Some(" Claude ")), Ok(Agent::Claude));
        assert_eq!(parse_runtime_target(Some("pi")), Ok(Agent::Pi));
        assert_eq!(parse_runtime_target(Some("PI")), Ok(Agent::Pi));
        assert_eq!(parse_runtime_target(Some("grok")), Ok(Agent::Grok));
        assert_eq!(parse_runtime_target(Some("GROK")), Ok(Agent::Grok));
        assert_eq!(parse_runtime_target(Some("heretic")), Ok(Agent::Heretic));
        assert_eq!(parse_runtime_target(Some("HERETIC")), Ok(Agent::Heretic));
        assert!(parse_runtime_target(None).is_err());
        assert!(parse_runtime_target(Some("  ")).is_err());
        assert!(parse_runtime_target(Some("hermes")).is_err());
        assert!(parse_runtime_target(Some("codex")).is_err());
        assert!(parse_runtime_target(Some("eunice")).is_err());
        assert!(parse_runtime_target(Some("unknown")).is_err());

        // Claude -> AGY succeeds when idle, refuses same runtime or busy/draft.
        let mut claude = Pane {
            target: "%11".into(),
            command: "claude".into(),
            x: 2,
            y: 0,
            text: "Claude Code v2.1.310\n❯\n  ⏵⏵ bypass permissions on\n".into(),
            input: "❯".into(),
            result: None,
        };
        assert_eq!(
            check_runtime_switchable(&claude, Agent::Agy),
            Ok(AgentKind::Claude)
        );
        assert!(check_runtime_switchable(&claude, Agent::Claude).is_err());
        claude.input = "❯ draft".into();
        claude.x = 7;
        assert!(check_runtime_switchable(&claude, Agent::Agy).is_err());

        // AGY -> Claude succeeds when idle (including node-wrapped AGY).
        let mut agy = Pane {
            target: "%12".into(),
            command: "agy".into(),
            x: 2,
            y: 0,
            text: ">\n? for shortcuts                      Gemini 3.8 Flash · high\n".into(),
            input: ">".into(),
            result: None,
        };
        assert_eq!(
            check_runtime_switchable(&agy, Agent::Claude),
            Ok(AgentKind::Agy)
        );
        assert!(check_runtime_switchable(&agy, Agent::Agy).is_err());
        agy.command = "node".into();
        assert_eq!(
            check_runtime_switchable(&agy, Agent::Claude),
            Ok(AgentKind::Agy)
        );

        // Legacy Hermes / Heretic panes can switch out to Pi, while distinguishing active runtime.
        let hermes = Pane {
            target: "%13".into(),
            command: "python3".into(),
            x: 2,
            y: 0,
            text: " ☤ glm-5.3-flash │ ctx --\n❯ Ask anything\n".into(),
            input: "❯ Ask anything".into(),
            result: None,
        };
        assert_eq!(
            check_runtime_switchable(&hermes, Agent::Pi),
            Ok(AgentKind::Hermes)
        );
        assert_eq!(
            check_runtime_switchable(&hermes, Agent::Heretic),
            Ok(AgentKind::Hermes)
        );
        assert!(check_runtime_switchable(&hermes, Agent::Hermes).is_err());

        let heretic = Pane {
            target: "%14".into(),
            command: "python3".into(),
            x: 2,
            y: 0,
            text: " ☤ heretic:latest │ ctx --\n❯ Ask anything\n".into(),
            input: "❯ Ask anything".into(),
            result: None,
        };
        assert_eq!(
            check_runtime_switchable(&heretic, Agent::Pi),
            Ok(AgentKind::Heretic)
        );
        assert!(check_runtime_switchable(&heretic, Agent::Heretic).is_err());

        for status_model in ["cyberstrike:latest", "qwen3.8-27b"] {
            let pane = Pane {
                target: "%15".into(),
                command: "python3".into(),
                x: 2,
                y: 0,
                text: format!(" ☤ {status_model} │ ctx --\n❯ Ask anything\n"),
                input: "❯ Ask anything".into(),
                result: None,
            };
            assert_eq!(
                check_runtime_switchable(&pane, Agent::Pi),
                Ok(AgentKind::Heretic)
            );
            assert!(check_runtime_switchable(&pane, Agent::Heretic).is_err());
        }

        // Pi exits via /quit and can switch to AGY or Claude.
        let pi = Pane {
            target: "%17".into(),
            command: "pi".into(),
            x: 0,
            y: 1,
            text: "────────────────────────────────────────\n \n────────────────────────────────────────\n~/p/tmux (main)\n0.9%/262k (auto)  (abliteration) abliterated-model-large-v2 • medium\n".into(),
            input: "".into(),
            result: None,
        };
        assert_eq!(
            check_runtime_switchable(&pi, Agent::Agy),
            Ok(AgentKind::Pi)
        );
        assert!(check_runtime_switchable(&pi, Agent::Pi).is_err());

        // Grok exits via /exit, supports `/model ` menu parsing, and can switch runtimes.
        let grok = Pane {
            target: "%18".into(),
            command: "grok".into(),
            x: 2,
            y: 1,
            text: "minimal · /help\n❯\ngrok-4.6 · always-approve · 1.3K / 500K (0%) · ctrl+o transcript\n".into(),
            input: "❯".into(),
            result: None,
        };
        assert_eq!(
            check_runtime_switchable(&grok, Agent::Pi),
            Ok(AgentKind::Grok)
        );
        assert!(check_runtime_switchable(&grok, Agent::Grok).is_err());
        let grok_menu = parse(
            "minimal · /help\n❯ /model <model> [window] [effort]\n────────────────────────────────────────\n❯ grok-4.6 (current)\n  grok-4.5\n ↑/↓ navigate · enter confirm · esc cancel\n",
        )
        .unwrap();
        assert_eq!(grok_menu.agent, "grok");
        assert_eq!(grok_menu.cursor, 0);
        assert_eq!(grok_menu.options.len(), 2);
        assert_eq!(grok_menu.options[0].label, "grok-4.6");
        assert_eq!(grok_menu.options[0].description, "current");
        assert_eq!(grok_menu.options[1].label, "grok-4.5");

        // Eunice exits via /quit and can switch to AGY.
        let eunice = Pane {
            target: "%15".into(),
            command: "eunice".into(),
            x: 2,
            y: 0,
            text: "─── eunice\n›\n↵ send · esc clear · /quit or Ctrl+D to exit\n".into(),
            input: "›".into(),
            result: None,
        };
        assert_eq!(
            check_runtime_switchable(&eunice, Agent::Agy),
            Ok(AgentKind::Eunice)
        );
        assert_eq!(exit_slash_command(AgentKind::Eunice), "/quit");
        assert_eq!(exit_slash_command(AgentKind::Pi), "/quit");
        assert_eq!(exit_slash_command(AgentKind::Claude), "/exit");

        // Plain shell cannot be switched via change_runtime.
        let shell = Pane {
            target: "%16".into(),
            command: "bash".into(),
            x: 2,
            y: 0,
            text: "$ \n".into(),
            input: "$".into(),
            result: None,
        };
        assert!(check_runtime_switchable(&shell, Agent::Agy).is_err());

        assert!(has_pending_exit_input("❯ /exit", "/exit"));
        assert!(has_pending_exit_input("> /exit", "/exit"));
        assert!(has_pending_exit_input("profile ❯ /exit", "/exit"));
        assert!(has_pending_exit_input("› /quit", "/quit"));
        assert!(has_pending_exit_input("/quit", "/quit"));
        assert!(!has_pending_exit_input("❯ /exit now", "/exit"));
    }
}

