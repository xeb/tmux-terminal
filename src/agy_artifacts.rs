//! Antigravity CLI (`agy`) artifact detection, brain reader, and native review
//! submission.
//!
//! Empirically verified against `agy 1.5.21`:
//! - Each active `agy` tmux pane spawns a child process holding an open FD to
//!   `~/.gemini/antigravity-cli/presence/<conversation_id>.lock`.
//! - Conversation artifacts live in `~/.gemini/antigravity-cli/brain/<id>/`
//!   alongside optional `<name>.metadata.json` sidecars (`summary`, `updatedAt`,
//!   `requestFeedback`, `userFacing`), plus generated media files.
//! - While reviewable artifacts exist, AGY prints a bold-yellow right-aligned
//!   line `<N> artifact(s) · /artifact to review` immediately above the
//!   composer's top horizontal rule.
//! - AGY's native `/artifact` panel submits reviews as standard user turns in
//!   two formats:
//!     `[Approved] <name>` / `[Rejected] <name>`
//!     `[<name>]\nL<line>: <comment>`
//! - Inside AGY's composer, raw `\n` submits immediately while `C-j` inserts a
//!   newline (`prompt.insert_newline`), so multi-line reviews are sent line by
//!   line separated by `C-j`, followed by a single `Enter`.

use axum::{http::StatusCode, response::IntoResponse, Json};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime},
};

use crate::{hosts, AgentKind};

const MAX_INLINE_TEXT_BYTES: u64 = 512 * 1024;
const MAX_SINGLE_CONTENT_BYTES: u64 = 2 * 1024 * 1024;
const MAX_REVIEW_BYTES: usize = 16 * 1024;
const SUMMARY_CACHE_TTL: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AgyArtifactsHint {
    pub count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    pub fingerprint: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgyArtifactItem {
    pub name: String,
    pub kind: String,
    pub path: String,
    pub size_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub request_feedback: bool,
    #[serde(default)]
    pub user_facing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AgyArtifactsRequest {
    pub target: String,
    #[serde(default = "default_true")]
    pub include_content: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Serialize)]
pub struct AgyArtifactsResponse {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    pub pane_busy: bool,
    pub tui_artifact_open: bool,
    pub artifacts: Vec<AgyArtifactItem>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ArtifactDecision {
    pub name: String,
    pub verdict: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ArtifactComment {
    pub name: String,
    #[serde(default)]
    pub line: Option<usize>,
    pub text: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AgyArtifactReviewRequest {
    pub target: String,
    #[serde(default)]
    pub conversation_id: Option<String>,
    #[serde(default)]
    pub decisions: Vec<ArtifactDecision>,
    #[serde(default)]
    pub comments: Vec<ArtifactComment>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub allow_queue: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgyArtifactReviewResponse {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub busy: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub queued: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Clone, Debug)]
struct BrainSummary {
    conversation_id: String,
    primary_name: Option<String>,
    updated_at: Option<String>,
}

#[derive(Deserialize)]
struct RawArtifactMeta {
    #[serde(default)]
    summary: Option<String>,
    #[serde(default, rename = "updatedAt")]
    updated_at: Option<String>,
    #[serde(default, rename = "requestFeedback")]
    request_feedback: bool,
    #[serde(default, rename = "userFacing")]
    user_facing: bool,
}

#[derive(Clone, Debug)]
struct PaneInfo {
    pane_id: String,
    pane_pid: Option<u32>,
    command: String,
    alternate_on: bool,
}

fn summary_cache() -> &'static Mutex<HashMap<String, (Instant, Option<BrainSummary>)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, Option<BrainSummary>)>>> =
        OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn is_valid_uuid(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 36 {
        return false;
    }
    for (i, &c) in b.iter().enumerate() {
        if matches!(i, 8 | 13 | 18 | 23) {
            if c != b'-' {
                return false;
            }
        } else if !c.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

fn is_safe_artifact_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed == name
        && trimmed.len() <= 200
        && trimmed != "."
        && trimmed != ".."
        && !trimmed.contains(['/', '\\', '\0'])
        && !trimmed.chars().any(|c| c.is_control())
}

fn short_hash(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    format!("{:x}", digest)[..12].to_string()
}

fn brain_root() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("AGY_BRAIN_ROOT") {
        if !custom.trim().is_empty() {
            return Some(PathBuf::from(custom));
        }
    }
    let home = std::env::var("HOME").ok()?;
    Some(PathBuf::from(home).join(".gemini/antigravity-cli/brain"))
}

fn display_path(path: &Path) -> String {
    if let Ok(home) = std::env::var("HOME") {
        let home_path = Path::new(&home);
        if let Ok(rel) = path.strip_prefix(home_path) {
            return format!("~/{}", rel.display());
        }
    }
    path.display().to_string()
}

fn is_image_ext(ext: &str) -> bool {
    matches!(
        ext,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "tif" | "tiff"
    )
}

fn is_agy_composer_anchor(non_empty: &[&str]) -> Option<(usize, usize, usize)> {
    if non_empty.len() < 4 {
        return None;
    }
    let last = *non_empty.last()?;
    let footer_start = if crate::agy_footer(last).is_some() || crate::is_agy_queued_footer(last) {
        non_empty.len() - 1
    } else {
        let prev = non_empty[non_empty.len() - 2];
        if !crate::is_agy_rule(prev) && !crate::is_agy_rule(last) {
            let joined = format!("{} {}", prev.trim(), last.trim());
            if crate::agy_footer(&joined).is_some() || crate::is_agy_queued_footer(&joined) {
                non_empty.len() - 2
            } else {
                return None;
            }
        } else {
            return None;
        }
    };

    let before_bg = crate::strip_agy_below_composer(&non_empty[..footer_start]);
    if before_bg < 3 || !crate::is_agy_rule(non_empty[before_bg - 1]) {
        return None;
    }
    let bottom_rule = before_bg - 1;
    let composer_min = bottom_rule.saturating_sub(17);
    let top_rule = (composer_min..bottom_rule)
        .rev()
        .find(|&i| crate::is_agy_rule(non_empty[i]))?;
    let composer = &non_empty[top_rule + 1..bottom_rule];
    if composer.is_empty() || !composer.iter().any(|l| l.trim_start().starts_with('>')) {
        return None;
    }
    Some((top_rule, bottom_rule, footer_start))
}

fn match_artifact_banner_text(text: &str) -> Option<usize> {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"(?i)^\s*(\d{1,4})\s+artifacts?\s*[·•]\s*/artifact\s+to\s+review\s*$")
            .expect("static regex")
    });
    let caps = re.captures(text)?;
    let count: usize = caps.get(1)?.as_str().parse().ok()?;
    (count > 0).then_some(count)
}

/// Strictly detect AGY's live artifact review indicator directly above the
/// composer's top horizontal rule:
///
///     1 artifact · /artifact to review
///     ────────────────────────────────────────────────────
///     >
///     ────────────────────────────────────────────────────
///     ? for shortcuts          auto · Gemini 4 Neon · xhigh
///
/// Allows coexistence with queued-send rows (`▸ ... (alt+m to send immediately)`)
/// or `└ Tip:` lines between the banner and the top rule, and tolerates narrow
/// terminal wraps of the banner across two lines. Never matches quoted text in
/// transcripts, shells, or inside the composer.
pub fn parse_agy_artifact_count(pane: &str) -> Option<usize> {
    let non_empty: Vec<&str> = pane.lines().filter(|l| !l.trim().is_empty()).collect();
    let (top_rule, _bottom_rule, _footer_start) = is_agy_composer_anchor(&non_empty)?;
    if top_rule == 0 {
        return None;
    }

    // Walk upward from top_rule skipping queued-message strips and tip lines.
    // The banner sits right above the composer (or right above queued items).
    let scan_start = top_rule.saturating_sub(8);
    let mut idx = top_rule;
    let mut skipped_non_banner = 0usize;
    while idx > scan_start {
        let i = idx - 1;
        let line = non_empty[i];
        if let Some(count) = match_artifact_banner_text(line) {
            return Some(count);
        }
        // Check 2-line narrow wrap (both space-joined and col-0 hard-wrap).
        if i > scan_start {
            let prev = non_empty[i - 1];
            let spaced = format!("{} {}", prev.trim(), line.trim());
            if let Some(count) = match_artifact_banner_text(&spaced) {
                return Some(count);
            }
            if !line.starts_with(' ') && !line.starts_with('\t') {
                let tight = format!("{}{}", prev.trim(), line.trim_end());
                if let Some(count) = match_artifact_banner_text(&tight) {
                    return Some(count);
                }
            }
        }
        // Only continue past lines that AGY legitimately draws between the
        // artifact banner and the composer top rule (queued follow-ups or tips).
        let trimmed = line.trim_start();
        let trimmed_full = line.trim();
        let can_skip = trimmed.starts_with("▸ ")
            || trimmed.starts_with("└ Tip:")
            || trimmed.contains("to send immediately)")
            || (skipped_non_banner == 0
                && matches!(
                    trimmed_full.to_ascii_lowercase().as_str(),
                    "review" | "to review" | "/artifact to review"
                ));
        if can_skip && skipped_non_banner < 5 {
            skipped_non_banner += 1;
            idx -= 1;
            continue;
        }
        break;
    }
    None
}

/// Detect whether AGY's native `/artifact` picker or full-screen detail viewer
/// is currently open in the tmux pane.
pub fn is_agy_tui_artifact_open(pane: &str, alternate_on: bool) -> bool {
    if alternate_on {
        return true;
    }
    let tail: Vec<&str> = pane
        .lines()
        .filter(|l| !l.trim().is_empty())
        .rev()
        .take(25)
        .collect();
    let has_picker_keys = tail.iter().any(|l| {
        (l.contains("Approve/reject") && l.contains("Approve all"))
            || (l.contains("Keyboard:") && l.contains("open in editor") && l.contains("esc"))
    });
    let has_action_hdr = tail.iter().any(|l| {
        let t = l.trim_start();
        t.starts_with("Action required (") || t == "Artifacts"
    });
    has_picker_keys && has_action_hdr
}

fn is_agy_composer_empty(pane: &str) -> Result<(), String> {
    let non_empty: Vec<&str> = pane.lines().filter(|l| !l.trim().is_empty()).collect();
    let Some((top_rule, bottom_rule, _)) = is_agy_composer_anchor(&non_empty) else {
        return Err("AGY's prompt box is not ready to receive a review".to_string());
    };
    let composer = &non_empty[top_rule + 1..bottom_rule];
    if composer.len() > 1 {
        return Err("AGY's terminal prompt already has draft text".to_string());
    }
    let line = composer[0].trim();
    if line == ">" {
        return Ok(());
    }
    if let Some(rest) = line.strip_prefix("> ") {
        let is_placeholder = rest.starts_with("Auto mode:")
            || rest.starts_with("Plan mode:")
            || rest.starts_with("Accept-edits mode:")
            || rest.starts_with("Best-of-N mode:")
            || rest.ends_with("(shift+tab to cycle)");
        if is_placeholder {
            return Ok(());
        }
    }
    Err("AGY's terminal prompt already has draft text".to_string())
}

fn is_agy_pane_busy(pane: &str) -> bool {
    pane.lines()
        .filter(|l| !l.trim().is_empty())
        .rev()
        .take(4)
        .any(|l| crate::agy_footer(l) == Some("esc to cancel"))
}

/// Extract the most recent conversation UUID mentioned in a brain path on the
/// pane (rejoining col-0 line wraps). Used only as a fallback when PID lock FD
/// inspection is unavailable.
pub fn extract_conversation_id_from_pane(pane: &str) -> Option<String> {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(
            r"antigravity-cli/brain/([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})/",
        )
        .expect("static regex")
    });
    // Join col-0 hard wraps so a UUID split across terminal lines still matches.
    let mut joined = String::with_capacity(pane.len());
    for (idx, line) in pane.lines().enumerate() {
        let trimmed_end = line.trim_end();
        if idx > 0 {
            if line.starts_with(' ') || line.starts_with('\t') || trimmed_end.is_empty() {
                joined.push('\n');
                joined.push_str(trimmed_end.trim_start());
            } else {
                joined.push_str(trimmed_end);
            }
        } else {
            joined.push_str(trimmed_end);
        }
    }
    re.captures_iter(&joined)
        .last()
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .filter(|id| is_valid_uuid(id))
}

fn child_pids_linux(root_pid: u32) -> Vec<u32> {
    let mut out = vec![root_pid];
    let mut seen = HashSet::from([root_pid]);
    let mut cursor = 0;
    while cursor < out.len() && out.len() < 64 {
        let pid = out[cursor];
        cursor += 1;
        let task_dir = format!("/proc/{pid}/task");
        let Ok(entries) = std::fs::read_dir(task_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let children_path = entry.path().join("children");
            let Ok(text) = std::fs::read_to_string(children_path) else {
                continue;
            };
            for tok in text.split_whitespace() {
                if let Ok(child) = tok.parse::<u32>() {
                    if seen.insert(child) && out.len() < 64 {
                        out.push(child);
                    }
                }
            }
        }
    }
    out
}

fn resolve_local_conversation_id_from_pid(pane_pid: u32) -> Option<String> {
    for pid in child_pids_linux(pane_pid) {
        let fd_dir = format!("/proc/{pid}/fd");
        let Ok(entries) = std::fs::read_dir(fd_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(target) = std::fs::read_link(entry.path()) else {
                continue;
            };
            let s = target.to_string_lossy();
            if let Some(rest) = s.rsplit_once("presence/").map(|(_, r)| r) {
                if let Some(uuid) = rest.strip_suffix(".lock") {
                    if is_valid_uuid(uuid) {
                        return Some(uuid.to_string());
                    }
                }
            }
        }
    }
    None
}

fn system_time_to_rfc3339(st: SystemTime) -> String {
    let dt: chrono::DateTime<chrono::Utc> = st.into();
    dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn scan_local_brain_artifacts(
    conversation_id: &str,
    include_content: bool,
) -> Result<Vec<AgyArtifactItem>, String> {
    let Some(root) = brain_root() else {
        return Err("HOME is not set".into());
    };
    scan_brain_dir_at(&root, conversation_id, include_content)
}

fn scan_brain_dir_at(
    root: &Path,
    conversation_id: &str,
    include_content: bool,
) -> Result<Vec<AgyArtifactItem>, String> {
    if !is_valid_uuid(conversation_id) {
        return Err("Invalid conversation id".into());
    }
    let conv_dir = root.join(conversation_id);
    if !conv_dir.is_dir() {
        return Ok(vec![]);
    }
    let canonical_dir = conv_dir
        .canonicalize()
        .map_err(|e| format!("Could not open artifact directory: {e}"))?;
    let entries = std::fs::read_dir(&canonical_dir)
        .map_err(|e| format!("Could not read artifact directory: {e}"))?;

    let mut items = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !is_safe_artifact_name(&name)
            || name.starts_with('.')
            || name.ends_with(".metadata.json")
            || name == "scratch"
        {
            continue;
        }
        let path = entry.path();
        let Ok(canonical) = path.canonicalize() else {
            continue;
        };
        if !canonical.starts_with(&canonical_dir) || !canonical.is_file() {
            continue;
        }
        let Ok(meta) = std::fs::metadata(&canonical) else {
            continue;
        };
        let size_bytes = meta.len();
        let ext = canonical
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        let sidecar_path = canonical_dir.join(format!("{name}.metadata.json"));
        let sidecar: Option<RawArtifactMeta> = std::fs::read_to_string(&sidecar_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok());

        let kind = if ext == "md" {
            "markdown"
        } else if is_image_ext(&ext) {
            "image"
        } else if sidecar.is_some()
            || matches!(
                ext.as_str(),
                "txt" | "json" | "yaml" | "yml" | "toml" | "csv" | "log" | "html" | "xml"
                    | "rs" | "py" | "ts" | "tsx" | "js" | "jsx" | "css" | "sh" | "sql"
            )
        {
            "text"
        } else {
            continue;
        };

        let mtime_str = meta.modified().ok().map(system_time_to_rfc3339);
        let (summary, updated_at, request_feedback, user_facing) = match sidecar {
            Some(sc) => (
                sc.summary,
                sc.updated_at.or(mtime_str),
                sc.request_feedback,
                sc.user_facing,
            ),
            None => (None, mtime_str, false, kind == "image" || kind == "markdown"),
        };

        let mut content = None;
        let mut truncated = false;
        if include_content && kind != "image" {
            if size_bytes <= MAX_INLINE_TEXT_BYTES {
                if let Ok(bytes) = std::fs::read(&canonical) {
                    if let Ok(text) = String::from_utf8(bytes) {
                        content = Some(text);
                    }
                }
            } else if size_bytes <= MAX_SINGLE_CONTENT_BYTES {
                if let Ok(bytes) = std::fs::read(&canonical) {
                    if let Ok(text) = String::from_utf8(bytes) {
                        let cut = text
                            .char_indices()
                            .take_while(|(i, _)| *i < MAX_INLINE_TEXT_BYTES as usize)
                            .last()
                            .map(|(i, c)| i + c.len_utf8())
                            .unwrap_or(0);
                        content = Some(text[..cut].to_string());
                        truncated = true;
                    }
                }
            } else {
                truncated = true;
            }
        }

        items.push(AgyArtifactItem {
            name,
            kind: kind.to_string(),
            path: display_path(&canonical),
            size_bytes,
            summary,
            updated_at,
            request_feedback,
            user_facing,
            content,
            truncated,
        });
    }

    sort_artifacts(&mut items);
    Ok(items)
}

fn sort_artifacts(items: &mut [AgyArtifactItem]) {
    items.sort_by(|a, b| {
        let a_doc = a.kind != "image";
        let b_doc = b.kind != "image";
        b.request_feedback
            .cmp(&a.request_feedback)
            .then_with(|| b_doc.cmp(&a_doc))
            .then_with(|| b.updated_at.cmp(&a.updated_at))
            .then_with(|| a.name.cmp(&b.name))
    });
}

async fn resolve_remote_artifacts(
    pane_pid: Option<u32>,
    fallback_conv: Option<&str>,
    include_content: bool,
    only_summary: bool,
) -> Result<(Option<String>, Vec<AgyArtifactItem>), String> {
    let val = hosts::fs_json(
        "agy_artifacts",
        serde_json::json!({
            "pane_pid": pane_pid,
            "conversation_id": fallback_conv,
            "include_content": include_content,
            "only_summary": only_summary,
        }),
    )
    .await?;
    let conv_id = val["conversation_id"]
        .as_str()
        .filter(|s| is_valid_uuid(s))
        .map(str::to_string);
    let mut items: Vec<AgyArtifactItem> =
        serde_json::from_value(val["artifacts"].clone()).unwrap_or_default();
    sort_artifacts(&mut items);
    Ok((conv_id, items))
}

async fn lookup_summary(
    pane_id: Option<&str>,
    pane_pid: Option<u32>,
    pane_text: &str,
) -> Option<BrainSummary> {
    let cache_key = pane_id.map(|id| hosts::key(id));
    if let Some(ref key) = cache_key {
        let map = summary_cache().lock().unwrap();
        if let Some((at, cached)) = map.get(key) {
            if at.elapsed() < SUMMARY_CACHE_TTL {
                return cached.clone();
            }
        }
    }

    let fallback_conv = extract_conversation_id_from_pane(pane_text);
    let resolved = if hosts::remote() {
        match resolve_remote_artifacts(pane_pid, fallback_conv.as_deref(), false, true).await {
            Ok((Some(conv_id), items)) => {
                let primary = items.first();
                Some(BrainSummary {
                    conversation_id: conv_id,
                    primary_name: primary.map(|i| i.name.clone()),
                    updated_at: primary.and_then(|i| i.updated_at.clone()),
                })
            }
            _ => None,
        }
    } else {
        let conv_id = pane_pid
            .and_then(resolve_local_conversation_id_from_pid)
            .or(fallback_conv);
        conv_id.map(|id| {
            let items = scan_local_brain_artifacts(&id, false).unwrap_or_default();
            let primary = items.first();
            BrainSummary {
                conversation_id: id,
                primary_name: primary.map(|i| i.name.clone()),
                updated_at: primary.and_then(|i| i.updated_at.clone()),
            }
        })
    };

    if let Some(key) = cache_key {
        let mut map = summary_cache().lock().unwrap();
        map.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(30));
        map.insert(key, (Instant::now(), resolved.clone()));
    }
    resolved
}

/// Build the additive `agy_artifacts` field for `POST /api/capture`.
/// Returns `None` immediately (zero syscalls) unless AGY is currently showing
/// its live `<N> artifact(s) · /artifact to review` banner.
pub async fn detect_hint(
    pane_text: &str,
    pane_id: Option<&str>,
    pane_pid: Option<u32>,
) -> Option<AgyArtifactsHint> {
    let count = parse_agy_artifact_count(pane_text)?;
    let summary = lookup_summary(pane_id, pane_pid, pane_text).await;
    let conversation_id = summary.as_ref().map(|s| s.conversation_id.clone());
    let primary_name = summary.as_ref().and_then(|s| s.primary_name.clone());
    let updated_at = summary.as_ref().and_then(|s| s.updated_at.clone());
    let fp_src = format!(
        "{}|{}|{}|{}",
        count,
        conversation_id.as_deref().unwrap_or(""),
        primary_name.as_deref().unwrap_or(""),
        updated_at.as_deref().unwrap_or("")
    );
    Some(AgyArtifactsHint {
        count,
        conversation_id,
        primary_name,
        updated_at,
        fingerprint: short_hash(&fp_src),
    })
}

async fn query_pane_info(target: &str) -> Result<PaneInfo, String> {
    let out = hosts::tmux()
        .args([
            "display-message",
            "-p",
            "-t",
            target,
            "#{pane_id}\t#{pane_pid}\t#{pane_current_command}\t#{alternate_on}",
        ])
        .output()
        .await
        .map_err(|e| format!("Failed to inspect pane: {e}"))?;
    if !out.status.success() {
        return Err("Selected tmux window is no longer available".into());
    }
    let line = String::from_utf8_lossy(&out.stdout);
    let parts: Vec<&str> = line.trim_end_matches(['\r', '\n']).split('\t').collect();
    if parts.len() < 4 || !parts[0].starts_with('%') {
        return Err("Unexpected tmux pane metadata".into());
    }
    Ok(PaneInfo {
        pane_id: parts[0].to_string(),
        pane_pid: parts[1].parse::<u32>().ok(),
        command: parts[2].to_string(),
        alternate_on: parts[3] == "1",
    })
}

pub async fn list_artifacts(Json(payload): Json<AgyArtifactsRequest>) -> impl IntoResponse {
    let target = if payload.target.trim().is_empty() {
        "0".to_string()
    } else {
        payload.target.trim().to_string()
    };
    let info = match query_pane_info(&target).await {
        Ok(i) => i,
        Err(error) => {
            return (
                StatusCode::NOT_FOUND,
                Json(AgyArtifactsResponse {
                    success: false,
                    error: Some(error),
                    conversation_id: None,
                    pane_busy: false,
                    tui_artifact_open: false,
                    artifacts: vec![],
                }),
            );
        }
    };
    let pane_text = crate::capture_visible(&info.pane_id)
        .await
        .unwrap_or_default();
    let agent = crate::detect_running_agent(&pane_text, &info.command);
    if agent != Some(AgentKind::Agy) {
        return (
            StatusCode::BAD_REQUEST,
            Json(AgyArtifactsResponse {
                success: false,
                error: Some("Selected window is not running AGY".into()),
                conversation_id: None,
                pane_busy: false,
                tui_artifact_open: false,
                artifacts: vec![],
            }),
        );
    }

    let pane_busy = is_agy_pane_busy(&pane_text);
    let tui_artifact_open = is_agy_tui_artifact_open(&pane_text, info.alternate_on);
    let fallback_conv = extract_conversation_id_from_pane(&pane_text);

    let result = if hosts::remote() {
        resolve_remote_artifacts(
            info.pane_pid,
            fallback_conv.as_deref(),
            payload.include_content,
            false,
        )
        .await
    } else {
        let conv_id = info
            .pane_pid
            .and_then(resolve_local_conversation_id_from_pid)
            .or(fallback_conv);
        match conv_id {
            Some(id) => scan_local_brain_artifacts(&id, payload.include_content)
                .map(|items| (Some(id), items)),
            None => Ok((None, vec![])),
        }
    };

    match result {
        Ok((conversation_id, artifacts)) => (
            StatusCode::OK,
            Json(AgyArtifactsResponse {
                success: true,
                error: None,
                conversation_id,
                pane_busy,
                tui_artifact_open,
                artifacts,
            }),
        ),
        Err(error) => (
            StatusCode::BAD_GATEWAY,
            Json(AgyArtifactsResponse {
                success: false,
                error: Some(error),
                conversation_id: None,
                pane_busy,
                tui_artifact_open,
                artifacts: vec![],
            }),
        ),
    }
}

/// Format verdicts, inline line comments, and an optional overall note into
/// AGY's exact native review syntax.
pub fn format_review_message(
    decisions: &[ArtifactDecision],
    comments: &[ArtifactComment],
    note: &str,
) -> Result<String, String> {
    let mut sections: Vec<String> = Vec::new();

    // 1. Verdicts: `[Approved] <name>` / `[Rejected] <name>`
    let mut verdict_lines = Vec::new();
    for d in decisions {
        if !is_safe_artifact_name(&d.name) {
            return Err(format!("Invalid artifact name: {}", d.name));
        }
        let tag = match d.verdict.trim().to_ascii_lowercase().as_str() {
            "approved" | "approve" => "[Approved]",
            "rejected" | "reject" => "[Rejected]",
            other => return Err(format!("Unknown verdict: {other}")),
        };
        verdict_lines.push(format!("{tag} {}", d.name));
    }
    if !verdict_lines.is_empty() {
        sections.push(verdict_lines.join("\n"));
    }

    // 2. Inline comments grouped by filename, ordered by line number:
    //    [<name>]
    //    L<n>: <text>
    let mut grouped: BTreeMap<&str, Vec<(Option<usize>, String)>> = BTreeMap::new();
    for c in comments {
        if !is_safe_artifact_name(&c.name) {
            return Err(format!("Invalid artifact name: {}", c.name));
        }
        let cleaned = c
            .text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .trim()
            .to_string();
        if cleaned.is_empty() {
            continue;
        }
        if let Some(line) = c.line {
            if line == 0 || line > 1_000_000 {
                return Err(format!("Invalid line number: {line}"));
            }
        }
        grouped
            .entry(c.name.as_str())
            .or_default()
            .push((c.line, cleaned));
    }
    for (name, mut entries) in grouped {
        entries.sort_by_key(|(line, _)| line.unwrap_or(usize::MAX));
        let mut block = Vec::with_capacity(entries.len() + 1);
        block.push(format!("[{name}]"));
        for (line, text) in entries {
            // Collapse internal newlines cleanly on a single line-comment entry
            // with indented continuation so AGY's parser keeps it grouped.
            let formatted = text.replace('\n', "\n  ");
            match line {
                Some(n) => block.push(format!("L{n}: {formatted}")),
                None => block.push(formatted),
            }
        }
        sections.push(block.join("\n"));
    }

    // 3. Optional overall note
    let trimmed_note = note
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_string();
    if !trimmed_note.is_empty() {
        sections.push(trimmed_note);
    }

    if sections.is_empty() {
        return Err("Add at least one approval, rejection, comment, or note before submitting".into());
    }

    let message = sections.join("\n\n");
    if message.len() > MAX_REVIEW_BYTES {
        return Err(format!(
            "Review is too large ({} bytes; max {} bytes)",
            message.len(),
            MAX_REVIEW_BYTES
        ));
    }
    Ok(message)
}

/// Send a multi-line message into AGY's composer without premature Enter
/// submission: literal text per line separated by `C-j` (`prompt.insert_newline`),
/// followed by a single `Enter` (with one confirming retry only if the draft
/// stays unsubmitted in the composer).
async fn send_multiline_to_agy(pane_id: &str, message: &str) -> Result<(), String> {
    let lines: Vec<&str> = message.split('\n').collect();
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            crate::send_keys(pane_id, &["C-j".to_string()]).await?;
        }
        if !line.is_empty() {
            crate::send_keys_literal(pane_id, line).await?;
        }
    }
    tokio::time::sleep(Duration::from_millis(80)).await;
    crate::send_keys(pane_id, &["Enter".to_string()]).await?;

    // Confirm submission gently without double-submitting once a turn starts.
    let first_line = lines.first().copied().unwrap_or("").trim();
    for attempt in 0..8 {
        tokio::time::sleep(Duration::from_millis(120)).await;
        let Some(pane) = crate::capture_visible(pane_id).await else {
            return Ok(());
        };
        if is_agy_pane_busy(&pane) || is_agy_composer_empty(&pane).is_ok() {
            return Ok(());
        }
        if attempt == 3 && !first_line.is_empty() && pane.contains(first_line) {
            crate::send_keys(pane_id, &["Enter".to_string()]).await?;
        }
    }
    Ok(())
}

pub async fn submit_review(Json(payload): Json<AgyArtifactReviewRequest>) -> impl IntoResponse {
    let target = if payload.target.trim().is_empty() {
        "0".to_string()
    } else {
        payload.target.trim().to_string()
    };
    let message = match format_review_message(&payload.decisions, &payload.comments, &payload.note)
    {
        Ok(m) => m,
        Err(error) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(AgyArtifactReviewResponse {
                    success: false,
                    error: Some(error),
                    busy: false,
                    queued: false,
                    message: None,
                }),
            );
        }
    };

    let (pane_id, _guard) = match crate::lock_pane_action(&target).await {
        Ok(locked) => locked,
        Err(error) => {
            return (
                StatusCode::CONFLICT,
                Json(AgyArtifactReviewResponse {
                    success: false,
                    error: Some(error),
                    busy: false,
                    queued: false,
                    message: None,
                }),
            );
        }
    };

    let info = match query_pane_info(&pane_id).await {
        Ok(i) => i,
        Err(error) => {
            return (
                StatusCode::NOT_FOUND,
                Json(AgyArtifactReviewResponse {
                    success: false,
                    error: Some(error),
                    busy: false,
                    queued: false,
                    message: None,
                }),
            );
        }
    };

    // Dismiss any inline AGY experience survey before reading composer state.
    crate::dismiss_agy_feedback_before_send(&pane_id).await;

    let Some(pane) = crate::capture_visible(&pane_id).await else {
        return (
            StatusCode::NOT_FOUND,
            Json(AgyArtifactReviewResponse {
                success: false,
                error: Some("Window is gone".into()),
                busy: false,
                queued: false,
                message: None,
            }),
        );
    };

    if crate::detect_running_agent(&pane, &info.command) != Some(AgentKind::Agy) {
        return (
            StatusCode::CONFLICT,
            Json(AgyArtifactReviewResponse {
                success: false,
                error: Some("Window is no longer running AGY".into()),
                busy: false,
                queued: false,
                message: None,
            }),
        );
    }

    // If caller pinned a conversation_id, verify it still matches when resolvable.
    if let Some(expected_conv) = payload.conversation_id.as_deref().filter(|s| !s.is_empty()) {
        if !is_valid_uuid(expected_conv) {
            return (
                StatusCode::BAD_REQUEST,
                Json(AgyArtifactReviewResponse {
                    success: false,
                    error: Some("Invalid conversation_id".into()),
                    busy: false,
                    queued: false,
                    message: None,
                }),
            );
        }
        let live_conv = if hosts::remote() {
            resolve_remote_artifacts(info.pane_pid, None, false, true)
                .await
                .ok()
                .and_then(|(id, _)| id)
        } else {
            info.pane_pid
                .and_then(resolve_local_conversation_id_from_pid)
        };
        if let Some(actual) = live_conv {
            if actual != expected_conv {
                return (
                    StatusCode::CONFLICT,
                    Json(AgyArtifactReviewResponse {
                        success: false,
                        error: Some(
                            "AGY switched to a different conversation; reload artifacts first"
                                .into(),
                        ),
                        busy: false,
                        queued: false,
                        message: None,
                    }),
                );
            }
        }
    }

    if is_agy_tui_artifact_open(&pane, info.alternate_on) {
        return (
            StatusCode::CONFLICT,
            Json(AgyArtifactReviewResponse {
                success: false,
                error: Some(
                    "AGY's terminal /artifact view is open; press Esc in the terminal first".into(),
                ),
                busy: false,
                queued: false,
                message: None,
            }),
        );
    }

    let busy = is_agy_pane_busy(&pane);
    if busy && !payload.allow_queue {
        return (
            StatusCode::CONFLICT,
            Json(AgyArtifactReviewResponse {
                success: false,
                error: Some("AGY is currently working; confirm to queue this review".into()),
                busy: true,
                queued: false,
                message: None,
            }),
        );
    }

    if let Err(reason) = is_agy_composer_empty(&pane) {
        return (
            StatusCode::CONFLICT,
            Json(AgyArtifactReviewResponse {
                success: false,
                error: Some(reason),
                busy,
                queued: false,
                message: None,
            }),
        );
    }

    if let Err(error) = send_multiline_to_agy(&pane_id, &message).await {
        return (
            StatusCode::BAD_GATEWAY,
            Json(AgyArtifactReviewResponse {
                success: false,
                error: Some(error),
                busy,
                queued: false,
                message: None,
            }),
        );
    }

    // Invalidate summary cache for this pane so the next poll refreshes promptly.
    summary_cache().lock().unwrap().remove(&hosts::key(&pane_id));

    (
        StatusCode::OK,
        Json(AgyArtifactReviewResponse {
            success: true,
            error: None,
            busy: false,
            queued: busy,
            message: Some(message),
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIVE_SINGLE_ARTIFACT: &str = "\
  Reply with any tweaks (or \"build it\") and I'll implement and test it
  directly.
                                                1 artifact · /artifact to review
────────────────────────────────────────────────────────────────────────────────
>
────────────────────────────────────────────────────────────────────────────────
? for shortcuts                                     auto · Gemini 4 Neon · xhigh
";

    const LIVE_PLURAL_ARTIFACT: &str = "\
  DONE
                                                                   2 artifacts · /artifact to review
────────────────────────────────────────────────────────────────────────────────────────────────────
> Auto mode: edits & safe commands auto-approved (shift+tab to cycle)
────────────────────────────────────────────────────────────────────────────────────────────────────
? for shortcuts                                                       auto · Gemini 4 Hydrogen · low
";

    #[test]
    fn parses_live_single_and_plural_artifact_banners() {
        assert_eq!(parse_agy_artifact_count(LIVE_SINGLE_ARTIFACT), Some(1));
        assert_eq!(parse_agy_artifact_count(LIVE_PLURAL_ARTIFACT), Some(2));
    }

    #[test]
    fn parses_wrapped_narrow_banner_and_coexistence_with_queued_send() {
        let narrow = "\
  Reply with tweaks.
                     2 artifacts · /artifact
to review
──────────────────────────────────────────────
>
──────────────────────────────────────────────
? for shortcuts    auto · Gemini 4 Neon · xhigh
";
        assert_eq!(parse_agy_artifact_count(narrow), Some(2));

        let with_queued = "\
  DONE
                                      1 artifact · /artifact to review
▸ wait, also check OpenAI (alt+m to send immediately)
──────────────────────────────────────────────────────────────────────
>
──────────────────────────────────────────────────────────────────────
  Press up to edit queued messages         auto · Gemini 4 Neon · xhigh
";
        assert_eq!(parse_agy_artifact_count(with_queued), Some(1));

        let with_autocomplete = "\
  DONE
                                      1 artifact · /artifact to review
──────────────────────────────────────────────────────────────────────
>
──────────────────────────────────────────────────────────────────────
  No matches

  ↑/↓ Navigate · enter Select · tab Complete
  Press up to edit queued messages         auto · Gemini 4 Neon · xhigh
";
        assert_eq!(parse_agy_artifact_count(with_autocomplete), Some(1));
    }

    #[test]
    fn rejects_quoted_or_non_anchored_artifact_text() {
        let quoted_in_reply = "\
  When AGY creates a plan it prints:
  1 artifact · /artifact to review
  right above the prompt box.
  Let me know if you want to proceed.
────────────────────────────────────────────────────────────────────────────────
>
────────────────────────────────────────────────────────────────────────────────
? for shortcuts                                     auto · Gemini 4 Neon · xhigh
";
        assert_eq!(parse_agy_artifact_count(quoted_in_reply), None);

        let inside_composer = "\
  Normal output.
────────────────────────────────────────────────────────────────────────────────
> 1 artifact · /artifact to review
────────────────────────────────────────────────────────────────────────────────
? for shortcuts                                     auto · Gemini 4 Neon · xhigh
";
        assert_eq!(parse_agy_artifact_count(inside_composer), None);

        let bash_pane = "$ echo '1 artifact · /artifact to review'\n1 artifact · /artifact to review\n$ ";
        assert_eq!(parse_agy_artifact_count(bash_pane), None);
    }

    #[test]
    fn detects_open_native_tui_artifact_view() {
        let picker = "\
Action required (2 left)
› □ new alpha_plan.md   open  approve reject
  □ new beta_notes.md
Keyboard: ↑/↓ Navigate  y/n Approve/reject  shift+a Approve all  p Preview  ctrl+g open in editor
  esc Done
                                                                      auto · Gemini 4 Hydrogen · low
";
        assert!(is_agy_tui_artifact_open(picker, false));
        assert!(is_agy_tui_artifact_open("plain screen", true));
        assert!(!is_agy_tui_artifact_open(LIVE_SINGLE_ARTIFACT, false));
    }

    #[test]
    fn extracts_wrapped_conversation_id_from_pane() {
        let wrapped = "\
  The full design is written up in
  ~/.gemini/antigravity-cli/brain/b2eccfa0-0be4-43b6-b
cc1-4e8fd00b6819/cost_spike_alert_design.md (review with /artifact).
";
        assert_eq!(
            extract_conversation_id_from_pane(wrapped).as_deref(),
            Some("b2eccfa0-0be4-43b6-bcc1-4e8fd00b6819")
        );
    }

    #[test]
    fn formats_native_agy_review_messages() {
        let approve = format_review_message(
            &[ArtifactDecision {
                name: "cost_spike_alert_design.md".into(),
                verdict: "approved".into(),
            }],
            &[],
            "",
        )
        .unwrap();
        assert_eq!(approve, "[Approved] cost_spike_alert_design.md");

        let combined = format_review_message(
            &[
                ArtifactDecision {
                    name: "a.md".into(),
                    verdict: "approved".into(),
                },
                ArtifactDecision {
                    name: "b.md".into(),
                    verdict: "rejected".into(),
                },
            ],
            &[
                ArtifactComment {
                    name: "b.md".into(),
                    line: Some(12),
                    text: "Split this section".into(),
                },
                ArtifactComment {
                    name: "b.md".into(),
                    line: Some(3),
                    text: "Fix typo".into(),
                },
            ],
            "Please revise b.md and keep a.md as-is.",
        )
        .unwrap();
        assert_eq!(
            combined,
            "[Approved] a.md\n[Rejected] b.md\n\n[b.md]\nL3: Fix typo\nL12: Split this section\n\nPlease revise b.md and keep a.md as-is."
        );

        assert!(format_review_message(&[], &[], "   ").is_err());
        assert!(format_review_message(
            &[ArtifactDecision {
                name: "../secret.md".into(),
                verdict: "approved".into(),
            }],
            &[],
            "",
        )
        .is_err());
    }

    #[test]
    fn composer_empty_check_accepts_blank_and_placeholder_and_rejects_draft() {
        assert!(is_agy_composer_empty(LIVE_SINGLE_ARTIFACT).is_ok());
        assert!(is_agy_composer_empty(LIVE_PLURAL_ARTIFACT).is_ok());
        let with_draft = "\
  DONE
────────────────────────────────────────────────────────────────────────────────
> wait don't send yet
────────────────────────────────────────────────────────────────────────────────
? for shortcuts                                     auto · Gemini 4 Neon · xhigh
";
        assert!(is_agy_composer_empty(with_draft).is_err());
    }

    #[test]
    fn scans_brain_dir_safely_and_sorts_feedback_first() {
        let tmp = tempfile::tempdir().unwrap();
        let conv = "11111111-2222-3333-4444-555555555555";
        let conv_dir = tmp.path().join(conv);
        std::fs::create_dir_all(conv_dir.join("scratch")).unwrap();
        std::fs::create_dir_all(conv_dir.join(".system_generated")).unwrap();
        std::fs::write(conv_dir.join("scratch/tmp.md"), "ignore").unwrap();
        std::fs::write(conv_dir.join("notes.md"), "# Notes\nhello").unwrap();
        std::fs::write(
            conv_dir.join("notes.md.metadata.json"),
            r#"{"summary":"Notes","updatedAt":"2026-12-01T10:00:00Z","requestFeedback":false,"userFacing":true}"#,
        )
        .unwrap();
        std::fs::write(conv_dir.join("plan.md"), "# Plan\nstep 1").unwrap();
        std::fs::write(
            conv_dir.join("plan.md.metadata.json"),
            r#"{"summary":"Main plan","updatedAt":"2026-12-01T09:00:00Z","requestFeedback":true,"userFacing":true}"#,
        )
        .unwrap();
        std::fs::write(conv_dir.join("diagram.png"), b"\x89PNG\r\n\x1a\n").unwrap();

        let items = scan_brain_dir_at(tmp.path(), conv, true).unwrap();

        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["plan.md", "notes.md", "diagram.png"]);
        assert!(items[0].request_feedback);
        assert_eq!(items[0].content.as_deref(), Some("# Plan\nstep 1"));
        assert_eq!(items[2].kind, "image");
        assert!(items[2].content.is_none());
    }
}
