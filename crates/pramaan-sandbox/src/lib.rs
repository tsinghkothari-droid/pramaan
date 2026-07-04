use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

pub const SANDBOX_EVIDENCE_SCHEMA_VERSION: &str = "pramaan.sandbox_evidence.v1";
pub const SANDBOX_POLICY_EVIDENCE_SCHEMA_VERSION: &str = "pramaan.sandbox_policy_evidence.v1";

/// Default env-var allowlist for scrubbed child processes: the minimum a
/// Python/Node/Rust interpreter needs to start and locate itself. Callers
/// may extend this with a small number of interpreter-specific extras
/// (e.g. `PYTHONPATH`, `NODE_PATH`) — never with secrets or credentials.
/// Locale vars are the enumerated POSIX `LC_` set, not a `LC_` prefix match —
/// a prefix match would let an attacker smuggle arbitrary values through
/// names like `LC_PAYLOAD`.
const BASE_ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "HOME",
    "LANG",
    "TMPDIR",
    "TEMP",
    "TMP",
    "LC_ALL",
    "LC_CTYPE",
    "LC_COLLATE",
    "LC_MESSAGES",
    "LC_MONETARY",
    "LC_NUMERIC",
    "LC_TIME",
];

fn is_allowlisted(key: &str, extra_allowlist: &[&str]) -> bool {
    BASE_ENV_ALLOWLIST.contains(&key) || extra_allowlist.contains(&key)
}

/// Describes the hardened process-level sandbox boundary applied to a child
/// process: a scrubbed environment allowlist and an isolated scratch working
/// directory. This is process-level isolation only (env + cwd) — it is not an
/// OS-level container or seccomp boundary (that is separate, larger-scoped
/// future work).
pub struct SandboxPolicy {
    extra_allowlist: Vec<String>,
    sandbox_root: PathBuf,
}

/// Evidence proving the sandbox boundary was applied to a child process.
/// Fail-closed: if any part of the boundary could not be enforced, the
/// corresponding field must honestly say so rather than silently reporting
/// success.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxPolicyEvidence {
    pub schema_version: String,
    pub env_scrubbed: bool,
    pub vars_removed_count: usize,
    pub allowlisted_vars: Vec<String>,
    pub sandbox_root: String,
    pub cleanup_status: SandboxCleanupStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleanup_error: Option<String>,
    pub enforced: bool,
    pub limitations: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxCleanupStatus {
    Success,
    Failed,
    NotAttempted,
}

impl SandboxCleanupStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failed => "failed",
            Self::NotAttempted => "not_attempted",
        }
    }
}

impl SandboxPolicyEvidence {
    /// Fail-closed evidence for when the sandbox boundary could not be set
    /// up at all (e.g. the scratch root could not be created). Never claim
    /// `env_scrubbed: true` in this path.
    pub fn unenforced(sandbox_root_attempt: &str, reason: String) -> Self {
        Self {
            schema_version: SANDBOX_POLICY_EVIDENCE_SCHEMA_VERSION.to_string(),
            env_scrubbed: false,
            vars_removed_count: 0,
            allowlisted_vars: Vec::new(),
            sandbox_root: sandbox_root_attempt.to_string(),
            cleanup_status: SandboxCleanupStatus::NotAttempted,
            cleanup_error: None,
            enforced: false,
            limitations: vec![format!("Sandbox policy could not be enforced: {reason}")],
        }
    }
}

impl SandboxPolicy {
    /// Creates a per-run scratch root under `parent_dir` and a policy bound
    /// to it. `extra_allowlist` names additional env vars the interpreter
    /// needs (e.g. `PYTHONPATH`, `NODE_PATH`) beyond the base allowlist
    /// (PATH, HOME, LANG, the enumerated POSIX LC_ set, TMPDIR/TEMP/TMP).
    pub fn create(parent_dir: &Path, run_label: &str, extra_allowlist: &[&str]) -> std::io::Result<Self> {
        let sandbox_root = parent_dir.join(unique_dir_name(&format!("sandbox-{run_label}")));
        fs::create_dir_all(&sandbox_root)?;
        Ok(Self {
            extra_allowlist: extra_allowlist.iter().map(|item| item.to_string()).collect(),
            sandbox_root,
        })
    }

    /// Binds a policy to a scratch root the caller already created and
    /// uniquely named (e.g. a per-probe-id directory). Creates the directory
    /// if it does not already exist.
    pub fn for_existing_root(
        sandbox_root: impl Into<PathBuf>,
        extra_allowlist: &[&str],
    ) -> std::io::Result<Self> {
        let sandbox_root = sandbox_root.into();
        fs::create_dir_all(&sandbox_root)?;
        Ok(Self {
            extra_allowlist: extra_allowlist.iter().map(|item| item.to_string()).collect(),
            sandbox_root,
        })
    }

    pub fn sandbox_root(&self) -> &Path {
        &self.sandbox_root
    }

    /// Applies the hardened boundary to `command`: clears the entire parent
    /// environment, re-adds only allowlisted variables, and pins the child's
    /// working directory inside the sandbox root. Returns the resolved child
    /// cwd, how many parent env vars were removed, and the vars that were
    /// kept (sorted, for stable receipt evidence).
    pub fn apply(&self, command: &mut Command, relative_cwd: &Path) -> AppliedSandbox {
        let child_cwd = self.sandbox_root.join(relative_cwd);
        let extra_allowlist: Vec<&str> = self.extra_allowlist.iter().map(String::as_str).collect();
        let parent_vars: Vec<(String, String)> = std::env::vars().collect();
        let mut removed_count = 0usize;
        let mut kept_vars = Vec::new();

        command.env_clear();
        for (key, value) in &parent_vars {
            if is_allowlisted(key, &extra_allowlist) {
                command.env(key, value);
                kept_vars.push(key.clone());
            } else {
                removed_count += 1;
            }
        }
        command.current_dir(&child_cwd);
        kept_vars.sort();

        AppliedSandbox {
            child_cwd,
            vars_removed_count: removed_count,
            allowlisted_vars: kept_vars,
        }
    }

    /// Removes the sandbox scratch directory and reports the outcome
    /// honestly. Never silently swallows a cleanup failure.
    pub fn cleanup(self) -> (SandboxCleanupStatus, Option<String>) {
        match fs::remove_dir_all(&self.sandbox_root) {
            Ok(()) => (SandboxCleanupStatus::Success, None),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                (SandboxCleanupStatus::Success, None)
            }
            Err(error) => (
                SandboxCleanupStatus::Failed,
                Some(format!("{}: {error}", self.sandbox_root.display())),
            ),
        }
    }
}

/// Result of applying a [`SandboxPolicy`] to a single [`Command`].
pub struct AppliedSandbox {
    pub child_cwd: PathBuf,
    pub vars_removed_count: usize,
    pub allowlisted_vars: Vec<String>,
}

impl AppliedSandbox {
    /// Records that `names` were explicitly injected into the child's
    /// environment after scrubbing (e.g. a synthesized `NODE_PATH`), so the
    /// evidence's `allowlisted_vars` honestly reflects every variable name
    /// actually present in the child, not just the ones passed through from
    /// the parent process.
    pub fn record_injected_vars(&mut self, names: &[&str]) {
        for name in names {
            if !self.allowlisted_vars.iter().any(|item| item == name) {
                self.allowlisted_vars.push((*name).to_string());
            }
        }
        self.allowlisted_vars.sort();
    }

    /// Builds the final [`SandboxPolicyEvidence`] once cleanup has run.
    /// `enforced` must be `false` (fail-closed) whenever any part of the
    /// boundary — scrubbing, scratch-root isolation, or cleanup — could not
    /// be guaranteed; callers must never construct evidence claiming
    /// `env_scrubbed: true` when scrubbing did not actually happen.
    pub fn into_evidence(
        self,
        sandbox_root: &Path,
        cleanup_status: SandboxCleanupStatus,
        cleanup_error: Option<String>,
    ) -> SandboxPolicyEvidence {
        let mut limitations = vec![
            "Process-level sandbox only: env allowlist and scratch-directory cwd, not an OS container or seccomp boundary (Phase 21 scope).".to_string(),
        ];
        if cleanup_status == SandboxCleanupStatus::Failed {
            limitations.push(format!(
                "Sandbox scratch directory cleanup failed: {}",
                cleanup_error.clone().unwrap_or_else(|| "unknown error".to_string())
            ));
        }
        if cleanup_status == SandboxCleanupStatus::NotAttempted {
            limitations.push(
                "Sandbox scratch directory cleanup was not attempted; the boundary cannot be claimed as fully enforced.".to_string(),
            );
        }
        // Fail closed: only a confirmed successful cleanup counts as a fully
        // enforced boundary. NotAttempted must not silently pass as enforced.
        let enforced = cleanup_status == SandboxCleanupStatus::Success;
        SandboxPolicyEvidence {
            schema_version: SANDBOX_POLICY_EVIDENCE_SCHEMA_VERSION.to_string(),
            env_scrubbed: true,
            vars_removed_count: self.vars_removed_count,
            allowlisted_vars: self.allowlisted_vars,
            sandbox_root: portable_path(sandbox_root),
            cleanup_status,
            cleanup_error,
            enforced,
            limitations,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxPlan {
    pub base_ref: String,
    pub head_ref: String,
    pub mode: SandboxMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxMode {
    SyntheticOnly,
    IsolatedWorktree,
}

impl SandboxPlan {
    pub fn synthetic(base_ref: impl Into<String>, head_ref: impl Into<String>) -> Self {
        Self {
            base_ref: base_ref.into(),
            head_ref: head_ref.into(),
            mode: SandboxMode::SyntheticOnly,
        }
    }

    pub fn isolated_worktree(base_ref: impl Into<String>, head_ref: impl Into<String>) -> Self {
        Self {
            base_ref: base_ref.into(),
            head_ref: head_ref.into(),
            mode: SandboxMode::IsolatedWorktree,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxEvidence {
    pub schema_version: String,
    pub mode: SandboxMode,
    pub base: WorktreeEvidence,
    pub head: WorktreeEvidence,
    pub source_dirty_state: DirtyState,
    pub source_after_setup_dirty_state: DirtyState,
    pub source_changed_after_setup: bool,
    pub repository: RepositoryEvidence,
    pub environment: EnvironmentEvidence,
    pub network_policy: NetworkPolicyEvidence,
    pub hermetic: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_identity_source: Option<String>,
    pub limitations: Vec<String>,
    pub mitigated_risks: Vec<String>,
    pub residual_risks: Vec<String>,
    pub not_applicable_risks: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeEvidence {
    pub requested_ref: String,
    pub commit_sha: String,
    pub path: String,
    pub dirty_state: DirtyState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirtyState {
    pub is_dirty: bool,
    pub entries: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryEvidence {
    pub lockfiles: Vec<FileHash>,
    pub missing_lockfiles: Vec<String>,
    pub lockfile_drift: Vec<LockfileDrift>,
    pub config_files: Vec<FileHash>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockfileDrift {
    pub path: String,
    pub base_digest: Option<String>,
    pub head_digest: Option<String>,
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileHash {
    pub path: String,
    pub digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvironmentEvidence {
    pub os: String,
    pub arch: String,
    pub family: String,
    pub shell: Option<String>,
    pub timezone: Option<String>,
    pub locale: Option<String>,
    pub git_version: String,
    pub rustc_version: Option<String>,
    pub cargo_version: Option<String>,
    pub node_version: Option<String>,
    pub npm_version: Option<String>,
    pub python_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkPolicyEvidence {
    pub policy: String,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerIdentityEvidence {
    pub image_name: Option<String>,
    pub image_digest: Option<String>,
    pub source: String,
}

pub struct SandboxRun {
    pub evidence: SandboxEvidence,
    base_guard: WorktreeGuard,
    head_guard: WorktreeGuard,
}

impl SandboxRun {
    pub fn worktree_paths(&self) -> (&Path, &Path) {
        (&self.base_guard.path, &self.head_guard.path)
    }
}

pub struct SandboxRunner {
    repo_path: PathBuf,
    out_dir: PathBuf,
    image_name: Option<String>,
    image_digest: Option<String>,
    network_policy: Option<String>,
}

impl SandboxRunner {
    pub fn new(repo_path: impl Into<PathBuf>, out_dir: impl Into<PathBuf>) -> Self {
        Self {
            repo_path: repo_path.into(),
            out_dir: out_dir.into(),
            image_name: None,
            image_digest: None,
            network_policy: None,
        }
    }

    pub fn with_image_name(mut self, image_name: impl Into<String>) -> Self {
        self.image_name = Some(image_name.into());
        self
    }

    pub fn with_image_digest(mut self, image_digest: impl Into<String>) -> Self {
        self.image_digest = Some(image_digest.into());
        self
    }

    pub fn with_network_policy(mut self, network_policy: impl Into<String>) -> Self {
        self.network_policy = Some(network_policy.into());
        self
    }

    pub fn prepare(&self, plan: &SandboxPlan) -> Result<SandboxRun, SandboxError> {
        if plan.mode != SandboxMode::IsolatedWorktree {
            return Err(SandboxError::UnsupportedMode);
        }

        let source_dirty_state = dirty_state(&self.repo_path)?;
        let base_sha = resolve_commit(&self.repo_path, &plan.base_ref)?;
        let head_sha = resolve_commit(&self.repo_path, &plan.head_ref)?;

        fs::create_dir_all(&self.out_dir).map_err(|source| SandboxError::Io {
            action: "create sandbox output directory".to_string(),
            path: self.out_dir.clone(),
            source,
        })?;

        let worktree_root = self.out_dir.join(unique_dir_name("worktrees"));
        fs::create_dir_all(&worktree_root).map_err(|source| SandboxError::Io {
            action: "create worktree root".to_string(),
            path: worktree_root.clone(),
            source,
        })?;

        let base_guard = add_worktree(&self.repo_path, worktree_root.join("base"), &plan.base_ref)?;
        let head_guard = add_worktree(&self.repo_path, worktree_root.join("head"), &plan.head_ref)?;

        let repository = repository_evidence(&self.repo_path, &base_guard.path, &head_guard.path)?;
        let environment = environment_evidence()?;
        let network_policy = network_policy_evidence(self.network_policy.as_deref());
        let detected_identity = detect_container_identity_from_env();
        let image_name = self.image_name.clone().or_else(|| {
            detected_identity
                .as_ref()
                .and_then(|identity| identity.image_name.clone())
        });
        let image_digest = self.image_digest.clone().or_else(|| {
            detected_identity
                .as_ref()
                .and_then(|identity| identity.image_digest.clone())
        });
        let image_identity_source = if self.image_name.is_some() || self.image_digest.is_some() {
            Some("explicit_runner_config".to_string())
        } else {
            detected_identity.map(|identity| identity.source)
        };
        let source_after_setup_dirty_state = dirty_state(&self.repo_path)?;
        let source_changed_after_setup =
            relevant_dirty_entries(
                &source_after_setup_dirty_state,
                &self.repo_path,
                &self.out_dir,
            ) != relevant_dirty_entries(&source_dirty_state, &self.repo_path, &self.out_dir);
        let hermetic = image_digest.is_some() && !source_dirty_state.is_dirty;
        let limitations = limitations(
            hermetic,
            image_digest.is_some(),
            &source_dirty_state,
            &repository,
            source_changed_after_setup,
        );
        let (mitigated_risks, residual_risks, not_applicable_risks) = sandbox_risks(
            hermetic,
            image_digest.is_some(),
            &repository,
            source_changed_after_setup,
        );

        let evidence = SandboxEvidence {
            schema_version: SANDBOX_EVIDENCE_SCHEMA_VERSION.to_string(),
            mode: plan.mode.clone(),
            base: WorktreeEvidence {
                requested_ref: plan.base_ref.clone(),
                commit_sha: base_sha,
                path: portable_path(&base_guard.path),
                dirty_state: dirty_state(&base_guard.path)?,
            },
            head: WorktreeEvidence {
                requested_ref: plan.head_ref.clone(),
                commit_sha: head_sha,
                path: portable_path(&head_guard.path),
                dirty_state: dirty_state(&head_guard.path)?,
            },
            source_dirty_state,
            source_after_setup_dirty_state,
            source_changed_after_setup,
            repository,
            environment,
            network_policy,
            hermetic,
            image_name,
            image_digest,
            image_identity_source,
            limitations,
            mitigated_risks,
            residual_risks,
            not_applicable_risks,
        };

        Ok(SandboxRun {
            evidence,
            base_guard,
            head_guard,
        })
    }
}

struct WorktreeGuard {
    repo_path: PathBuf,
    path: PathBuf,
}

impl Drop for WorktreeGuard {
    fn drop(&mut self) {
        let _ = Command::new("git")
            .current_dir(&self.repo_path)
            .args(["worktree", "remove", "--force"])
            .arg(&self.path)
            .output();

        let _ = fs::remove_dir_all(&self.path);
        if let Some(parent) = self.path.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }
}

#[derive(Debug)]
pub enum SandboxError {
    UnsupportedMode,
    Io {
        action: String,
        path: PathBuf,
        source: std::io::Error,
    },
    Command {
        program: String,
        args: Vec<String>,
        status: Option<i32>,
        stderr: String,
    },
}

impl fmt::Display for SandboxError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedMode => {
                write!(formatter, "sandbox runner requires isolated_worktree mode")
            }
            Self::Io {
                action,
                path,
                source,
            } => write!(formatter, "{action} at {}: {source}", path.display()),
            Self::Command {
                program,
                args,
                status,
                stderr,
            } => write!(
                formatter,
                "{program} {} failed with status {:?}: {}",
                args.join(" "),
                status,
                stderr.trim()
            ),
        }
    }
}

impl std::error::Error for SandboxError {}

fn add_worktree(
    repo_path: &Path,
    path: PathBuf,
    git_ref: &str,
) -> Result<WorktreeGuard, SandboxError> {
    run_command(
        repo_path,
        "git",
        &[
            "worktree".to_string(),
            "add".to_string(),
            "--detach".to_string(),
            path.to_string_lossy().to_string(),
            git_ref.to_string(),
        ],
    )?;

    Ok(WorktreeGuard {
        repo_path: repo_path.to_path_buf(),
        path,
    })
}

fn resolve_commit(repo_path: &Path, git_ref: &str) -> Result<String, SandboxError> {
    run_command(
        repo_path,
        "git",
        &[
            "rev-parse".to_string(),
            "--verify".to_string(),
            format!("{git_ref}^{{commit}}"),
        ],
    )
}

fn dirty_state(repo_path: &Path) -> Result<DirtyState, SandboxError> {
    let output = run_command(
        repo_path,
        "git",
        &[
            "status".to_string(),
            "--porcelain=v1".to_string(),
            "--untracked-files=all".to_string(),
        ],
    )?;
    let entries = output
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();

    Ok(DirtyState {
        is_dirty: !entries.is_empty(),
        entries,
    })
}

fn relevant_dirty_entries(
    state: &DirtyState,
    repo_path: &Path,
    ignored_path: &Path,
) -> Vec<String> {
    let ignored_prefix = ignored_path
        .strip_prefix(repo_path)
        .ok()
        .map(portable_path)
        .map(|path| path.trim_end_matches('/').to_string());

    state
        .entries
        .iter()
        .filter(|entry| {
            let Some(prefix) = ignored_prefix.as_deref() else {
                return true;
            };
            let normalized = entry.replace('\\', "/");
            !normalized.contains(prefix)
        })
        .cloned()
        .collect()
}

fn repository_evidence(
    repo_path: &Path,
    base_path: &Path,
    head_path: &Path,
) -> Result<RepositoryEvidence, SandboxError> {
    let lockfile_candidates = [
        "Cargo.lock",
        "package-lock.json",
        "pnpm-lock.yaml",
        "yarn.lock",
        "bun.lockb",
        "poetry.lock",
        "uv.lock",
    ];
    let config_candidates = [
        "Cargo.toml",
        "rust-toolchain.toml",
        ".cargo/config.toml",
        ".cargo/config",
        "package.json",
        "pyproject.toml",
    ];

    let lockfiles = existing_hashes(repo_path, &lockfile_candidates)?;
    let missing_lockfiles = if lockfiles.is_empty() {
        vec!["no recognized lockfile found".to_string()]
    } else {
        Vec::new()
    };

    Ok(RepositoryEvidence {
        lockfiles,
        missing_lockfiles,
        lockfile_drift: lockfile_drift(base_path, head_path, &lockfile_candidates)?,
        config_files: existing_hashes(repo_path, &config_candidates)?,
    })
}

fn lockfile_drift(
    base_path: &Path,
    head_path: &Path,
    candidates: &[&str],
) -> Result<Vec<LockfileDrift>, SandboxError> {
    let mut drift = Vec::new();
    for candidate in candidates {
        let base_digest = file_digest(base_path, candidate)?;
        let head_digest = file_digest(head_path, candidate)?;
        if base_digest.is_some() || head_digest.is_some() {
            let changed = base_digest != head_digest;
            drift.push(LockfileDrift {
                path: candidate.replace('\\', "/"),
                base_digest,
                head_digest,
                changed,
            });
        }
    }
    Ok(drift)
}

fn file_digest(repo_path: &Path, relative_path: &str) -> Result<Option<String>, SandboxError> {
    let path = repo_path.join(relative_path);
    if !path.exists() {
        return Ok(None);
    }
    let digest = run_command(
        repo_path,
        "git",
        &[
            "hash-object".to_string(),
            "--".to_string(),
            relative_path.to_string(),
        ],
    )?;
    Ok(Some(format!("git-blob:{digest}")))
}

fn existing_hashes(repo_path: &Path, candidates: &[&str]) -> Result<Vec<FileHash>, SandboxError> {
    let mut hashes = Vec::new();

    for candidate in candidates {
        let path = repo_path.join(candidate);
        if path.exists() {
            let digest = run_command(
                repo_path,
                "git",
                &[
                    "hash-object".to_string(),
                    "--".to_string(),
                    candidate.to_string(),
                ],
            )?;
            hashes.push(FileHash {
                path: candidate.replace('\\', "/"),
                digest: format!("git-blob:{digest}"),
            });
        }
    }

    Ok(hashes)
}

fn environment_evidence() -> Result<EnvironmentEvidence, SandboxError> {
    Ok(EnvironmentEvidence {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        family: std::env::consts::FAMILY.to_string(),
        shell: std::env::var("SHELL")
            .ok()
            .or_else(|| std::env::var("ComSpec").ok()),
        timezone: std::env::var("TZ").ok(),
        locale: std::env::var("LC_ALL")
            .ok()
            .or_else(|| std::env::var("LANG").ok()),
        git_version: run_command(Path::new("."), "git", &["--version".to_string()])?,
        rustc_version: optional_command("rustc", &["--version".to_string()]),
        cargo_version: optional_command("cargo", &["--version".to_string()]),
        node_version: optional_command("node", &["--version".to_string()]),
        npm_version: optional_command("npm", &["--version".to_string()]),
        python_version: optional_command("python", &["--version".to_string()]),
    })
}

fn network_policy_evidence(policy: Option<&str>) -> NetworkPolicyEvidence {
    let policy = policy
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("unknown");
    NetworkPolicyEvidence {
        policy: policy.to_string(),
        source: if policy == "unknown" {
            "default_unknown".to_string()
        } else {
            "PRAMAAN_NETWORK_POLICY".to_string()
        },
    }
}

fn detect_container_identity_from_env() -> Option<ContainerIdentityEvidence> {
    detect_container_identity_from_pairs(std::env::vars())
}

pub fn detect_container_identity_from_pairs<I, K, V>(pairs: I) -> Option<ContainerIdentityEvidence>
where
    I: IntoIterator<Item = (K, V)>,
    K: AsRef<str>,
    V: AsRef<str>,
{
    let mut image_name = None;
    let mut image_digest = None;
    let mut sources = Vec::new();

    for (key, value) in pairs {
        let key = key.as_ref().to_ascii_uppercase();
        let value = value.as_ref().trim();
        if value.is_empty() {
            continue;
        }

        match key.as_str() {
            "CONTAINER_IMAGE"
            | "OCI_IMAGE_NAME"
            | "IMAGE_NAME"
            | "DEVCONTAINER_IMAGE"
            | "GITHUB_ACTIONS_RUNNER_CONTAINER_IMAGE" => {
                if image_name.is_none() {
                    image_name = Some(value.to_string());
                    sources.push(format!("env:{key}"));
                }
            }
            "CONTAINER_IMAGE_DIGEST"
            | "OCI_IMAGE_DIGEST"
            | "IMAGE_DIGEST"
            | "GITHUB_ACTIONS_RUNNER_CONTAINER_DIGEST" => {
                if image_digest.is_none() {
                    image_digest = Some(value.to_string());
                    sources.push(format!("env:{key}"));
                }
            }
            _ => {}
        }
    }

    if image_name.is_some() || image_digest.is_some() {
        Some(ContainerIdentityEvidence {
            image_name,
            image_digest,
            source: sources.join(","),
        })
    } else {
        None
    }
}

fn optional_command(program: &str, args: &[String]) -> Option<String> {
    run_command(Path::new("."), program, args).ok()
}

fn run_command(cwd: &Path, program: &str, args: &[String]) -> Result<String, SandboxError> {
    let output = Command::new(program)
        .current_dir(cwd)
        .args(args)
        .output()
        .map_err(|source| SandboxError::Io {
            action: format!("run {program}"),
            path: cwd.to_path_buf(),
            source,
        })?;

    if !output.status.success() {
        return Err(SandboxError::Command {
            program: program.to_string(),
            args: args.to_vec(),
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        });
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn limitations(
    hermetic: bool,
    has_image_digest: bool,
    source_dirty_state: &DirtyState,
    repository: &RepositoryEvidence,
    source_changed_after_setup: bool,
) -> Vec<String> {
    let mut limitations = Vec::new();

    if !has_image_digest {
        limitations.push(
            "No container or VM image digest was supplied; host runtime may affect results."
                .to_string(),
        );
    }

    if source_dirty_state.is_dirty {
        limitations.push(
            "Source checkout had uncommitted or untracked files when sandbox evidence was captured."
                .to_string(),
        );
    }

    if source_changed_after_setup {
        limitations.push(
            "Source checkout changed while sandbox setup was running; verify stage isolation before trusting downstream evidence."
                .to_string(),
        );
    }

    if !hermetic {
        limitations.push(
            "Sandbox worktrees isolate Git refs, but this run is not fully hermetic.".to_string(),
        );
    }

    if repository.lockfile_drift.iter().any(|entry| entry.changed) {
        limitations.push(
            "One or more dependency lockfiles changed between base and head; dependency drift may affect verification results."
                .to_string(),
        );
    }

    limitations
}

fn sandbox_risks(
    hermetic: bool,
    has_image_digest: bool,
    repository: &RepositoryEvidence,
    source_changed_after_setup: bool,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut mitigated = vec![
        "R-021".to_string(),
        "R-022".to_string(),
        "R-023".to_string(),
        "R-024".to_string(),
        "R-025".to_string(),
        "R-026".to_string(),
        "R-027".to_string(),
    ];
    let mut residual = Vec::new();
    let not_applicable = Vec::new();

    if hermetic {
        mitigated.extend([
            "R-028".to_string(),
            "R-029".to_string(),
            "R-033".to_string(),
        ]);
    } else {
        residual.extend([
            "R-028".to_string(),
            "R-029".to_string(),
            "R-033".to_string(),
        ]);
    }

    let has_lockfile_drift = repository.lockfile_drift.iter().any(|entry| entry.changed);
    if repository.missing_lockfiles.is_empty() && !has_lockfile_drift {
        mitigated.push("R-030".to_string());
    } else {
        residual.push("R-030".to_string());
    }

    if has_image_digest {
        mitigated.extend(["R-031".to_string(), "R-032".to_string()]);
    } else {
        residual.extend(["R-031".to_string(), "R-032".to_string()]);
    }

    if source_changed_after_setup {
        residual.push("R-034".to_string());
    }

    (mitigated, residual, not_applicable)
}

fn unique_dir_name(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    format!("{prefix}-{}-{nanos}", std::process::id())
}

fn portable_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Adversarial: a secret env var set in the parent process must be
    /// provably absent from the child's actual environment (not just
    /// "trust me" evidence), and the evidence's `vars_removed_count` must
    /// match the real number of parent vars that were dropped.
    #[test]
    fn secret_env_var_is_provably_absent_from_sandboxed_child_and_count_is_correct() {
        std::env::set_var("PRAMAAN_FAKE_TOKEN", "super-secret-value-should-not-leak");
        std::env::set_var("PRAMAAN_ANOTHER_SECRET", "also-should-not-leak");
        // Adversarial: the locale allowlist is the enumerated POSIX LC_ set,
        // not a prefix match — an attacker-named LC_ var must NOT pass.
        std::env::set_var("LC_PAYLOAD_SMUGGLE", "lc-prefix-should-not-leak");

        let parent_var_count = std::env::vars().count();
        let sandbox_parent =
            std::env::temp_dir().join(unique_dir_name("pramaan-secret-scrub-test"));
        let policy = SandboxPolicy::create(&sandbox_parent, "secret-test", &[])
            .expect("create sandbox policy");

        let mut command = Command::new(env_dump_program());
        env_dump_args(&mut command);
        let applied = policy.apply(&mut command, Path::new("."));
        fs::create_dir_all(&applied.child_cwd).expect("create sandbox cwd");

        let output = command.output().expect("run env-dumping child process");
        let child_env = String::from_utf8_lossy(&output.stdout);

        assert!(
            !child_env.contains("PRAMAAN_FAKE_TOKEN"),
            "secret env var leaked into sandboxed child:\n{child_env}"
        );
        assert!(
            !child_env.contains("PRAMAAN_ANOTHER_SECRET"),
            "secret env var leaked into sandboxed child:\n{child_env}"
        );
        assert!(
            !child_env.contains("super-secret-value-should-not-leak"),
            "secret value leaked into sandboxed child:\n{child_env}"
        );
        assert!(
            !child_env.contains("LC_PAYLOAD_SMUGGLE") && !child_env.contains("lc-prefix-should-not-leak"),
            "non-POSIX LC_-prefixed var leaked into sandboxed child (prefix-match hole):\n{child_env}"
        );

        // Every var that was NOT allowlisted must count toward vars_removed_count.
        let expected_removed = parent_var_count - applied.allowlisted_vars.len();
        assert_eq!(
            applied.vars_removed_count, expected_removed,
            "vars_removed_count must equal parent_vars - allowlisted_vars"
        );
        assert!(
            applied.vars_removed_count >= 3,
            "expected at least the three injected vars (two secrets + fake LC_ var) to be counted as removed, got {}",
            applied.vars_removed_count
        );
        assert!(!applied.allowlisted_vars.contains(&"PRAMAAN_FAKE_TOKEN".to_string()));
        assert!(!applied.allowlisted_vars.contains(&"PRAMAAN_ANOTHER_SECRET".to_string()));
        assert!(!applied.allowlisted_vars.contains(&"LC_PAYLOAD_SMUGGLE".to_string()));

        let (cleanup_status, cleanup_error) = policy.cleanup();
        let evidence = applied.into_evidence(&sandbox_parent, cleanup_status, cleanup_error);
        assert!(evidence.env_scrubbed);
        assert!(evidence.enforced);
        assert_eq!(evidence.vars_removed_count, expected_removed);

        std::env::remove_var("PRAMAAN_FAKE_TOKEN");
        std::env::remove_var("PRAMAAN_ANOTHER_SECRET");
        std::env::remove_var("LC_PAYLOAD_SMUGGLE");
    }

    /// Adversarial: this is a process-level sandbox (env + cwd), not an OS
    /// filesystem jail. A harness that ignores its assigned cwd and writes to
    /// an absolute path outside the sandbox root is NOT blocked by the OS —
    /// so this must be visibly, honestly recorded as a limitation rather than
    /// silently claiming filesystem containment. This test proves both
    /// halves: (a) a well-behaved relative write lands inside the sandbox
    /// root, and (b) the evidence's limitations honestly disclose that the
    /// boundary is process-level only, so a reviewer is not misled into
    /// believing writes outside the root are prevented.
    #[test]
    fn escape_attempt_outside_sandbox_root_is_not_silently_claimed_as_contained() {
        let sandbox_parent =
            std::env::temp_dir().join(unique_dir_name("pramaan-escape-test"));
        let policy = SandboxPolicy::create(&sandbox_parent, "escape-test", &[])
            .expect("create sandbox policy");
        let sandbox_root = policy.sandbox_root().to_path_buf();

        let escape_target = std::env::temp_dir()
            .join(unique_dir_name("pramaan-escape-target"))
            .join("outside-sandbox.txt");
        assert!(
            !escape_target.starts_with(&sandbox_root),
            "escape target must genuinely be outside the sandbox root for this test to be meaningful"
        );
        if let Some(parent) = escape_target.parent() {
            fs::create_dir_all(parent).expect("create escape target parent");
        }

        let mut command = Command::new(write_file_program());
        write_file_args(&mut command, &escape_target, "escaped");
        let applied = policy.apply(&mut command, Path::new("."));
        fs::create_dir_all(&applied.child_cwd).expect("create sandbox cwd");
        assert!(
            applied.child_cwd.starts_with(&sandbox_root),
            "child cwd must be pinned inside the sandbox root"
        );

        let status = command.status().expect("run escape-attempt child process");
        assert!(status.success(), "escape-attempt child process should run successfully");

        // Process-level sandboxing does not stop an absolute-path write: this
        // is the honest, documented limitation, not a bug being masked.
        assert!(
            escape_target.exists(),
            "this sandbox is process-level (env+cwd) only; an absolute-path write outside \
             the root is expected to succeed at the OS level, which is exactly why the \
             evidence must disclose this limitation rather than claim filesystem containment"
        );

        let (cleanup_status, cleanup_error) = policy.cleanup();
        let evidence = applied.into_evidence(&sandbox_root, cleanup_status, cleanup_error);
        assert!(
            evidence
                .limitations
                .iter()
                .any(|item| item.contains("not an OS container")),
            "evidence must honestly disclose it is not a filesystem containment boundary: {:?}",
            evidence.limitations
        );

        let _ = fs::remove_file(&escape_target);
        let _ = fs::remove_dir_all(escape_target.parent().unwrap());
    }

    /// Adversarial: if the sandbox scratch directory cannot be removed
    /// (e.g. permission denied), that failure must be visibly surfaced in
    /// the evidence (`cleanup_status: Failed`, non-empty `cleanup_error`,
    /// `enforced: false`) — never swallowed into a fake success.
    #[test]
    #[cfg(unix)]
    fn cleanup_failure_is_surfaced_not_swallowed() {
        use std::os::unix::fs::PermissionsExt;

        let sandbox_parent =
            std::env::temp_dir().join(unique_dir_name("pramaan-cleanup-fail-test"));
        let policy = SandboxPolicy::create(&sandbox_parent, "cleanup-fail", &[])
            .expect("create sandbox policy");
        let sandbox_root = policy.sandbox_root().to_path_buf();

        let blocked_dir = sandbox_root.join("blocked");
        fs::create_dir_all(&blocked_dir).expect("create nested dir");
        fs::write(blocked_dir.join("file.txt"), b"cannot be removed").expect("write nested file");
        // Removing directory contents requires write+execute on the parent;
        // read-only strips that, so remove_dir_all on sandbox_root fails.
        fs::set_permissions(&blocked_dir, fs::Permissions::from_mode(0o555))
            .expect("make nested dir read-only");

        let (cleanup_status, cleanup_error) = policy.cleanup();

        // Restore permissions so the outer harness/tempdir cleanup can succeed.
        let _ = fs::set_permissions(&blocked_dir, fs::Permissions::from_mode(0o755));

        if cleanup_status == SandboxCleanupStatus::Success {
            // Running with elevated privileges (e.g. root in some CI images)
            // can bypass the permission check entirely; the boundary this
            // test exercises does not apply in that environment.
            eprintln!(
                "skipping assertions in cleanup_failure_is_surfaced_not_swallowed: \
                 read-only directory did not block removal (likely running as root)"
            );
            let _ = fs::remove_dir_all(&sandbox_root);
            return;
        }

        assert_eq!(
            cleanup_status,
            SandboxCleanupStatus::Failed,
            "cleanup of a read-only nested directory must fail, not silently succeed"
        );
        assert!(
            cleanup_error.is_some() && !cleanup_error.as_ref().unwrap().is_empty(),
            "cleanup failure must carry a non-empty error message"
        );

        let applied = AppliedSandbox {
            child_cwd: sandbox_root.clone(),
            vars_removed_count: 0,
            allowlisted_vars: Vec::new(),
        };
        let evidence = applied.into_evidence(&sandbox_root, cleanup_status, cleanup_error.clone());
        assert!(
            !evidence.enforced,
            "enforced must be false when cleanup failed — never silently claim success"
        );
        assert_eq!(evidence.cleanup_status, SandboxCleanupStatus::Failed);
        assert_eq!(evidence.cleanup_error, cleanup_error);
        assert!(
            evidence
                .limitations
                .iter()
                .any(|item| item.contains("cleanup failed")),
            "cleanup failure must appear in limitations: {:?}",
            evidence.limitations
        );

        let _ = fs::remove_dir_all(&sandbox_root);
    }

    /// Fail-closed: only a confirmed successful cleanup counts as an
    /// enforced boundary. A NotAttempted cleanup must not silently pass as
    /// enforced, and must carry a visible limitation saying so.
    #[test]
    fn not_attempted_cleanup_is_not_claimed_as_enforced() {
        let applied = AppliedSandbox {
            child_cwd: PathBuf::from("unused"),
            vars_removed_count: 5,
            allowlisted_vars: vec!["PATH".to_string()],
        };
        let evidence = applied.into_evidence(
            Path::new("unused-root"),
            SandboxCleanupStatus::NotAttempted,
            None,
        );
        assert!(!evidence.enforced, "NotAttempted cleanup must not count as enforced");
        assert_eq!(evidence.cleanup_status, SandboxCleanupStatus::NotAttempted);
        assert!(
            evidence
                .limitations
                .iter()
                .any(|item| item.contains("not attempted")),
            "NotAttempted cleanup must be visible in limitations: {:?}",
            evidence.limitations
        );
    }

    fn env_dump_program() -> &'static str {
        if cfg!(windows) {
            "cmd"
        } else {
            "env"
        }
    }

    fn env_dump_args(command: &mut Command) {
        if cfg!(windows) {
            command.args(["/C", "set"]);
        }
    }

    fn write_file_program() -> &'static str {
        if cfg!(windows) { "cmd" } else { "sh" }
    }

    fn write_file_args(command: &mut Command, target: &Path, contents: &str) {
        if cfg!(windows) {
            command.args([
                "/C",
                &format!("echo {contents} > \"{}\"", target.display()),
            ]);
        } else {
            command.args(["-c", &format!("printf '%s' '{contents}' > '{}'", target.display())]);
        }
    }

    #[test]
    fn clean_repo_creates_base_and_head_worktrees_then_cleans_them() {
        let repo = FixtureRepo::new("clean");
        repo.write(
            "Cargo.toml",
            "[package]\nname = \"clean\"\nversion = \"0.1.0\"\n",
        );
        repo.write("Cargo.lock", "# lock\n");
        repo.commit("initial");
        repo.write("src/lib.rs", "pub fn answer() -> i32 { 42 }\n");
        repo.commit("head");

        let run = SandboxRunner::new(repo.path(), repo.path().join("target/pramaan-sandbox"))
            .with_image_name("ghcr.io/pramaan/test:latest")
            .with_image_digest("sha256:test-image")
            .with_network_policy("disabled")
            .prepare(&SandboxPlan::isolated_worktree("HEAD~1", "HEAD"))
            .expect("prepare sandbox");
        let (base_path, head_path) = run.worktree_paths();
        let base_path = base_path.to_path_buf();
        let head_path = head_path.to_path_buf();

        assert!(base_path.exists());
        assert!(head_path.exists());
        assert_eq!(run.evidence.base.commit_sha.len(), 40);
        assert_eq!(run.evidence.head.commit_sha.len(), 40);
        assert!(!run.evidence.source_dirty_state.is_dirty);
        assert!(run
            .evidence
            .repository
            .lockfiles
            .iter()
            .any(|file| file.path == "Cargo.lock"));
        assert!(run.evidence.hermetic);
        assert_eq!(
            run.evidence.image_name.as_deref(),
            Some("ghcr.io/pramaan/test:latest")
        );
        assert_eq!(
            run.evidence.image_identity_source.as_deref(),
            Some("explicit_runner_config")
        );
        assert!(!run.evidence.source_changed_after_setup);
        assert_eq!(run.evidence.network_policy.policy, "disabled");
        assert!(run.evidence.environment.shell.is_some());
        assert!(run.evidence.residual_risks.is_empty());

        drop(run);

        assert!(!base_path.exists());
        assert!(!head_path.exists());
    }

    #[test]
    fn dirty_repo_records_source_dirty_state() {
        let repo = FixtureRepo::new("dirty");
        repo.write(
            "Cargo.toml",
            "[package]\nname = \"dirty\"\nversion = \"0.1.0\"\n",
        );
        repo.write("Cargo.lock", "# lock\n");
        repo.commit("initial");
        repo.write("untracked.txt", "dirty\n");

        let run = SandboxRunner::new(repo.path(), repo.path().join("target/pramaan-sandbox"))
            .with_image_digest("sha256:test-image")
            .prepare(&SandboxPlan::isolated_worktree("HEAD", "HEAD"))
            .expect("prepare sandbox");

        assert!(run.evidence.source_dirty_state.is_dirty);
        assert!(run
            .evidence
            .source_dirty_state
            .entries
            .iter()
            .any(|entry| entry.contains("untracked.txt")));
        assert!(!run.evidence.hermetic);
        assert!(run.evidence.residual_risks.contains(&"R-028".to_string()));
    }

    #[test]
    fn missing_lockfile_is_captured_as_residual_risk() {
        let repo = FixtureRepo::new("missing-lockfile");
        repo.write(
            "Cargo.toml",
            "[package]\nname = \"missing\"\nversion = \"0.1.0\"\n",
        );
        repo.commit("initial");

        let run = SandboxRunner::new(repo.path(), repo.path().join("target/pramaan-sandbox"))
            .with_image_digest("sha256:test-image")
            .prepare(&SandboxPlan::isolated_worktree("HEAD", "HEAD"))
            .expect("prepare sandbox");

        assert!(run.evidence.repository.lockfiles.is_empty());
        assert_eq!(
            run.evidence.repository.missing_lockfiles,
            vec!["no recognized lockfile found".to_string()]
        );
        assert!(run.evidence.residual_risks.contains(&"R-030".to_string()));
    }

    #[test]
    fn lockfile_drift_is_captured_between_base_and_head() {
        let repo = FixtureRepo::new("lockfile-drift");
        repo.write(
            "Cargo.toml",
            "[package]\nname = \"lockfile_drift\"\nversion = \"0.1.0\"\n",
        );
        repo.write("Cargo.lock", "# lock v1\n");
        repo.commit("initial");
        repo.write("Cargo.lock", "# lock v2\n");
        repo.commit("head");

        let run = SandboxRunner::new(repo.path(), repo.path().join("target/pramaan-sandbox"))
            .with_image_digest("sha256:test-image")
            .prepare(&SandboxPlan::isolated_worktree("HEAD~1", "HEAD"))
            .expect("prepare sandbox");

        let drift = run
            .evidence
            .repository
            .lockfile_drift
            .iter()
            .find(|entry| entry.path == "Cargo.lock")
            .expect("Cargo.lock drift");
        assert!(drift.changed);
        assert_ne!(drift.base_digest, drift.head_digest);
    }

    #[test]
    fn missing_image_digest_marks_run_non_hermetic() {
        let repo = FixtureRepo::new("non-hermetic");
        repo.write(
            "Cargo.toml",
            "[package]\nname = \"non_hermetic\"\nversion = \"0.1.0\"\n",
        );
        repo.write("Cargo.lock", "# lock\n");
        repo.commit("initial");

        let run = SandboxRunner::new(repo.path(), repo.path().join("target/pramaan-sandbox"))
            .prepare(&SandboxPlan::isolated_worktree("HEAD", "HEAD"))
            .expect("prepare sandbox");

        assert!(!run.evidence.hermetic);
        assert!(run
            .evidence
            .limitations
            .iter()
            .any(|limitation| limitation.contains("No container or VM image digest")));
        assert!(run.evidence.residual_risks.contains(&"R-031".to_string()));
        assert!(run.evidence.residual_risks.contains(&"R-032".to_string()));
    }

    #[test]
    fn container_identity_can_be_detected_from_environment_pairs() {
        let identity = detect_container_identity_from_pairs([
            ("OCI_IMAGE_NAME", "ghcr.io/pramaan/runner:latest"),
            ("OCI_IMAGE_DIGEST", "sha256:abc123"),
        ])
        .expect("container identity");

        assert_eq!(
            identity.image_name.as_deref(),
            Some("ghcr.io/pramaan/runner:latest")
        );
        assert_eq!(identity.image_digest.as_deref(), Some("sha256:abc123"));
        assert!(identity.source.contains("env:OCI_IMAGE_NAME"));
        assert!(identity.source.contains("env:OCI_IMAGE_DIGEST"));
    }

    #[test]
    fn sandbox_example_fixtures_cover_required_cases() {
        let fixtures = [
            include_str!("../../../examples/fixtures/sandbox/clean.json"),
            include_str!("../../../examples/fixtures/sandbox/dirty.json"),
            include_str!("../../../examples/fixtures/sandbox/missing-lockfile.json"),
            include_str!("../../../examples/fixtures/sandbox/non-hermetic.json"),
        ];

        for fixture in fixtures {
            assert!(fixture.contains(SANDBOX_EVIDENCE_SCHEMA_VERSION));
            assert!(fixture.contains("\"R-021\""));
        }

        assert!(fixtures[0].contains("\"hermetic\": true"));
        assert!(fixtures[1].contains("\"source_dirty_state\""));
        assert!(fixtures[2].contains("no recognized lockfile found"));
        assert!(fixtures[3].contains("No container or VM image digest"));
    }

    struct FixtureRepo {
        path: PathBuf,
    }

    impl FixtureRepo {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(unique_dir_name(&format!("pramaan-{name}")));
            fs::create_dir_all(&path).expect("create fixture repo");
            run_fixture_git(&path, &["init"]);
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }

        fn write(&self, relative: &str, content: &str) {
            let path = self.path.join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("create fixture parent");
            }
            fs::write(path, content).expect("write fixture file");
        }

        fn commit(&self, message: &str) {
            run_fixture_git(&self.path, &["add", "."]);
            run_fixture_git(
                &self.path,
                &[
                    "-c",
                    "user.name=Pramaan Test",
                    "-c",
                    "user.email=pramaan@example.invalid",
                    "commit",
                    "-m",
                    message,
                ],
            );
        }
    }

    impl Drop for FixtureRepo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn run_fixture_git(cwd: &Path, args: &[&str]) {
        let output = Command::new("git")
            .current_dir(cwd)
            .args(args)
            .output()
            .expect("run fixture git");
        assert!(
            output.status.success(),
            "git {} failed\nstdout:\n{}\nstderr:\n{}",
            args.join(" "),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
