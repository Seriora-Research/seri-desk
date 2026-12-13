//! Cooperative Multi-Agent Swarm primitives (`seri-core::swarm`):
//! SwarmPlan parsing, `@handle` normalization, disjoint `owned_paths` ownership validation,
//! and Kahn's topological sort for dependency-respecting parallel execution waves.

use std::collections::{HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

pub const SWARM_MIN_WORKERS: usize = 2;
pub const SWARM_DEFAULT_MAX_WORKERS: usize = 3;
pub const SWARM_MAX_WORKERS: usize = 5;

pub const SWARM_PLANNER_SYSTEM_PROMPT: &str = "\
You are Seri's Swarm Coordinator Planner.
Decompose the user's software engineering task into 2 to 5 parallel, complementary workstreams assigned to specialized workers.
Respond ONLY with strict raw JSON (no markdown fences) matching:
{\"summary\":\"1-sentence coordination strategy\",\"workers\":[{\"handle\":\"backend\",\"role\":\"backend\",\"brief\":\"concrete implementation brief\",\"ownedPaths\":[\"src-tauri/**\"],\"dependsOn\":[]}]}
Rules:
- Choose between 2 and maxWorkers workers with distinct lowercase handles (letters, digits, hyphens, e.g. \"backend\", \"ui\", \"tests\", \"docs\").
- Assign DISJOINT ownedPaths globs/prefixes so workers do not overwrite each other's files.
- Use dependsOn ONLY when a worker truly needs an upstream worker's contract/output first (must be an acyclic DAG).
- Each brief must be self-contained, actionable, and instruct the worker to share key contracts/progress via send_session_message when useful.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SwarmWorkerPlan {
    pub handle: String,
    pub role: String,
    pub brief: String,
    #[serde(default)]
    pub owned_paths: Vec<String>,
    #[serde(default)]
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SwarmPlan {
    #[serde(default)]
    pub summary: String,
    pub workers: Vec<SwarmWorkerPlan>,
    #[serde(default)]
    pub ownership_warnings: Vec<String>,
}

pub fn normalize_worker_handle(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_start_matches('@').to_ascii_lowercase();
    if trimmed.is_empty() || trimmed.len() > 24 {
        return Err(format!(
            "Invalid worker handle '{raw}': must be 1–24 characters."
        ));
    }
    if trimmed == "all" || trimmed == "coordinator" || trimmed.starts_with("coordinator-") {
        return Err(format!(
            "Worker handle '{trimmed}' is reserved for coordinator routing."
        ));
    }
    if !trimmed
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric())
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(format!(
            "Invalid worker handle '{raw}': use lowercase letters, digits, '-' or '_'."
        ));
    }
    Ok(trimmed)
}

pub fn parse_swarm_plan(raw: &str, max_workers: usize) -> Result<SwarmPlan, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Swarm planner returned an empty response.".to_string());
    }
    let slice = extract_json_object(trimmed).unwrap_or(trimmed);
    let parsed: SwarmPlan = serde_json::from_str(slice)
        .map_err(|err| format!("Swarm planner returned invalid JSON: {err}"))?;
    validate_swarm_plan(parsed, max_workers)
}

pub fn validate_swarm_plan(mut plan: SwarmPlan, max_workers: usize) -> Result<SwarmPlan, String> {
    let cap = max_workers.clamp(SWARM_MIN_WORKERS, SWARM_MAX_WORKERS);
    if plan.workers.len() < SWARM_MIN_WORKERS {
        return Err(format!(
            "Swarm plan must define at least {SWARM_MIN_WORKERS} workers (got {}).",
            plan.workers.len()
        ));
    }
    if plan.workers.len() > cap {
        plan.workers.truncate(cap);
    }

    let mut seen_handles = HashSet::new();
    for worker in &mut plan.workers {
        worker.handle = normalize_worker_handle(&worker.handle)?;
        if !seen_handles.insert(worker.handle.clone()) {
            return Err(format!(
                "Duplicate worker handle '@{}' in Swarm plan.",
                worker.handle
            ));
        }
        worker.role = worker.role.trim().to_string();
        if worker.role.is_empty() {
            worker.role = worker.handle.clone();
        }
        worker.brief = worker.brief.trim().to_string();
        if worker.brief.is_empty() {
            return Err(format!(
                "Worker '@{}' must have a non-empty brief.",
                worker.handle
            ));
        }
        worker.owned_paths = worker
            .owned_paths
            .iter()
            .map(|p| normalize_owned_path(p))
            .filter(|p| !p.is_empty())
            .collect();
        let mut normalized_deps = Vec::new();
        for dep in &worker.depends_on {
            if let Ok(clean) = normalize_worker_handle(dep) {
                if clean != worker.handle && !normalized_deps.contains(&clean) {
                    normalized_deps.push(clean);
                }
            }
        }
        worker.depends_on = normalized_deps;
    }

    let valid_handles: HashSet<&str> = plan.workers.iter().map(|w| w.handle.as_str()).collect();
    for worker in &plan.workers {
        for dep in &worker.depends_on {
            if !valid_handles.contains(dep.as_str()) {
                return Err(format!(
                    "Worker '@{}' depends on unknown handle '@{dep}'.",
                    worker.handle
                ));
            }
        }
    }

    // Verify DAG acyclicity via Kahn's topological sort.
    let _waves = compute_execution_waves(&plan)?;

    // Detect overlapping owned_paths prefixes so the integrator knows upfront.
    plan.ownership_warnings = detect_ownership_overlaps(&plan.workers);
    if plan.summary.trim().is_empty() {
        plan.summary = format!("Coordinating {} parallel workstreams.", plan.workers.len());
    } else {
        plan.summary = plan.summary.trim().to_string();
    }

    Ok(plan)
}

/// Computes dependency-ordered parallel execution waves (`Vec<Vec<worker_index>>`) using Kahn's algorithm.
/// Returns `Err` if the dependency graph contains any cycle.
pub fn compute_execution_waves(plan: &SwarmPlan) -> Result<Vec<Vec<usize>>, String> {
    let n = plan.workers.len();
    let mut index_by_handle: HashMap<&str, usize> = HashMap::with_capacity(n);
    for (i, w) in plan.workers.iter().enumerate() {
        index_by_handle.insert(w.handle.as_str(), i);
    }

    let mut indegree = vec![0usize; n];
    let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, w) in plan.workers.iter().enumerate() {
        for dep in &w.depends_on {
            let Some(&dep_idx) = index_by_handle.get(dep.as_str()) else {
                return Err(format!(
                    "Worker '@{}' depends on unknown handle '@{dep}'.",
                    w.handle
                ));
            };
            dependents[dep_idx].push(i);
            indegree[i] += 1;
        }
    }

    let mut queue: VecDeque<usize> = VecDeque::new();
    for (i, &deg) in indegree.iter().enumerate() {
        if deg == 0 {
            queue.push_back(i);
        }
    }

    let mut waves = Vec::new();
    let mut visited = 0usize;
    while !queue.is_empty() {
        let wave_size = queue.len();
        let mut wave = Vec::with_capacity(wave_size);
        for _ in 0..wave_size {
            if let Some(idx) = queue.pop_front() {
                wave.push(idx);
                visited += 1;
            }
        }
        for &idx in &wave {
            for &next in &dependents[idx] {
                indegree[next] -= 1;
                if indegree[next] == 0 {
                    queue.push_back(next);
                }
            }
        }
        waves.push(wave);
    }

    if visited != n {
        return Err("Swarm plan contains a cyclic dependency in dependsOn.".to_string());
    }
    Ok(waves)
}

fn normalize_owned_path(raw: &str) -> String {
    let cleaned = raw
        .trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_string();
    if cleaned.contains("..") {
        return String::new();
    }
    cleaned
}

fn ownership_prefix(pattern: &str) -> &str {
    pattern
        .split('*')
        .next()
        .unwrap_or(pattern)
        .trim_end_matches('/')
}

fn detect_ownership_overlaps(workers: &[SwarmWorkerPlan]) -> Vec<String> {
    let mut warnings = Vec::new();
    for i in 0..workers.len() {
        for j in (i + 1)..workers.len() {
            for pi in &workers[i].owned_paths {
                let a = ownership_prefix(pi);
                if a.is_empty() {
                    continue;
                }
                for pj in &workers[j].owned_paths {
                    let b = ownership_prefix(pj);
                    if b.is_empty() {
                        continue;
                    }
                    let overlaps = a == b
                        || a.starts_with(&format!("{b}/"))
                        || b.starts_with(&format!("{a}/"));
                    if overlaps {
                        warnings.push(format!(
                            "@{0} ({pi}) and @{1} ({pj}) have overlapping owned paths; Semantic Graft will guard conflicts.",
                            workers[i].handle, workers[j].handle
                        ));
                    }
                }
            }
        }
    }
    warnings
}

fn extract_json_object(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if let Some(fenced) = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(str::trim)
        .and_then(|s| s.strip_suffix("```"))
        .map(str::trim)
    {
        if fenced.starts_with('{') && fenced.ends_with('}') {
            return Some(fenced);
        }
    }
    let start = raw.find('{')?;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, ch) in raw[start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&raw[start..=start + offset]);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swarm_plan_parses_validates_dag_waves_and_detects_overlaps() {
        let raw = r#"```json
        {
          "summary": "Split API and UI in parallel, then integration tests.",
          "workers": [
            { "handle": "@Backend", "role": "backend", "brief": "Implement Rust API", "ownedPaths": ["src-tauri/src/**"], "dependsOn": [] },
            { "handle": "ui", "role": "frontend", "brief": "Build panel UI", "ownedPaths": ["src/features/**"], "dependsOn": [] },
            { "handle": "tests", "role": "qa", "brief": "Add integration tests", "ownedPaths": ["src/features/tests/**"], "dependsOn": ["@backend", "ui"] }
          ]
        }
        ```"#;
        let plan = parse_swarm_plan(raw, 4).expect("valid swarm plan");
        assert_eq!(plan.workers.len(), 3);
        assert_eq!(plan.workers[0].handle, "backend");
        assert_eq!(plan.workers[2].depends_on, vec!["backend", "ui"]);
        assert_eq!(plan.ownership_warnings.len(), 1);

        let waves = compute_execution_waves(&plan).expect("dag waves");
        assert_eq!(waves, vec![vec![0, 1], vec![2]]);
    }

    #[test]
    fn swarm_plan_rejects_cycles_and_reserved_handles() {
        let cyclic = r#"{
          "summary": "bad cycle",
          "workers": [
            { "handle": "a", "role": "a", "brief": "do a", "ownedPaths": ["a/**"], "dependsOn": ["b"] },
            { "handle": "b", "role": "b", "brief": "do b", "ownedPaths": ["b/**"], "dependsOn": ["a"] }
          ]
        }"#;
        let err = parse_swarm_plan(cyclic, 3).unwrap_err();
        assert!(err.contains("cyclic"));

        let reserved = r#"{
          "summary": "bad handle",
          "workers": [
            { "handle": "coordinator", "role": "lead", "brief": "x", "ownedPaths": [], "dependsOn": [] },
            { "handle": "ui", "role": "ui", "brief": "y", "ownedPaths": [], "dependsOn": [] }
          ]
        }"#;
        let err2 = parse_swarm_plan(reserved, 3).unwrap_err();
        assert!(err2.contains("reserved"));
    }
}
