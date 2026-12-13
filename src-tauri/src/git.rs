//! Git integration through the user's `git` CLI (TD-009). Argv only, never a shell.
//!
//! Write operations (TD-024) exist only as explicit, single-purpose functions called after the
//! user confirmed them in the UI: stage / unstage, commit of what is staged (the repository's
//! hooks run, never `--no-verify`), discard of one tracked file, `--no-ff` merge of a worktree
//! branch into its base (aborted and reported on conflict, never resolved automatically), and
//! `git branch -d` (git refuses unmerged branches; `-D` is never used). Nothing is pushed, nothing
//! is forced, nothing runs by itself.

use crate::error::{AppError, AppResult};
use serde::Serialize;
use std::path::Path;
use std::process::{Command, Stdio};

const MAX_DIFF: usize = 2 * 1024 * 1024;

fn git(repo: &Path, args: &[&str]) -> AppResult<String> {
    let (ok, out, err) = git_raw(repo, args)?;
    if !ok {
        return Err(AppError::Git(err.trim().to_string()));
    }
    Ok(out)
}

/// Runs git and returns (success, stdout, stderr) without turning a failure into an error.
fn git_raw(repo: &Path, args: &[&str]) -> AppResult<(bool, String, String)> {
    let mut cmd = Command::new("git");
    // A repository's own config must not run programs when DevCorePilot only reads it (B.7):
    // `core.fsmonitor` would run on every `git status`. Commit hooks still run (TD-024).
    cmd.args(["-c", "core.fsmonitor=false"]);
    cmd.arg("-C").arg(repo).args(args);
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C");
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd
        .output()
        .map_err(|e| AppError::Git(format!("cannot run git: {e}")))?;
    Ok((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    ))
}

pub fn version() -> Option<String> {
    git(Path::new("."), &["--version"])
        .ok()
        .map(|s| s.trim().to_string())
}

pub fn is_repo(path: &Path) -> bool {
    git(path, &["rev-parse", "--is-inside-work-tree"])
        .map(|s| s.trim() == "true")
        .unwrap_or(false)
}

#[derive(Debug, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub path: String,
    pub orig_path: Option<String>,
    /// Index (staged) status letter, '.' if unchanged.
    pub staged: String,
    /// Working tree status letter, '.' if unchanged.
    pub unstaged: String,
    /// modified | added | deleted | renamed | untracked | conflicted | typechange
    pub kind: String,
}

#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GitStatus {
    pub branch: Option<String>,
    pub head: Option<String>,
    pub upstream: Option<String>,
    pub ahead: i64,
    pub behind: i64,
    pub files: Vec<FileChange>,
    pub clean: bool,
}

pub fn status(repo: &Path) -> AppResult<GitStatus> {
    let out = git(
        repo,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=all",
        ],
    )?;
    Ok(parse_status(&out))
}

pub fn parse_status(out: &str) -> GitStatus {
    let mut st = GitStatus::default();
    let mut it = out.split('\0').peekable();
    while let Some(rec) = it.next() {
        if rec.is_empty() {
            continue;
        }
        if let Some(h) = rec.strip_prefix("# ") {
            if let Some(v) = h.strip_prefix("branch.head ") {
                st.branch = (v != "(detached)").then(|| v.to_string());
            } else if let Some(v) = h.strip_prefix("branch.oid ") {
                st.head = (v != "(initial)").then(|| v.chars().take(12).collect());
            } else if let Some(v) = h.strip_prefix("branch.upstream ") {
                st.upstream = Some(v.to_string());
            } else if let Some(v) = h.strip_prefix("branch.ab ") {
                for p in v.split(' ') {
                    if let Some(n) = p.strip_prefix('+') {
                        st.ahead = n.parse().unwrap_or(0);
                    } else if let Some(n) = p.strip_prefix('-') {
                        st.behind = n.parse().unwrap_or(0);
                    }
                }
            }
            continue;
        }
        let kind_ch = rec.chars().next().unwrap_or(' ');
        match kind_ch {
            '1' | '2' | 'u' => {
                let n_fields = match kind_ch {
                    '1' => 9,
                    '2' => 10,
                    _ => 11,
                };
                let parts: Vec<&str> = rec.splitn(n_fields, ' ').collect();
                let xy = parts.get(1).copied().unwrap_or("..");
                let path = parts.last().copied().unwrap_or("").to_string();
                let orig = if kind_ch == '2' {
                    it.next().map(str::to_string)
                } else {
                    None
                };
                let (x, y) = (
                    xy.chars().next().unwrap_or('.'),
                    xy.chars().nth(1).unwrap_or('.'),
                );
                let kind = if kind_ch == 'u' {
                    "conflicted"
                } else if kind_ch == '2' {
                    "renamed"
                } else if x == 'A' {
                    "added"
                } else if x == 'D' || y == 'D' {
                    "deleted"
                } else if x == 'T' || y == 'T' {
                    "typechange"
                } else {
                    "modified"
                };
                st.files.push(FileChange {
                    path,
                    orig_path: orig,
                    staged: x.to_string(),
                    unstaged: y.to_string(),
                    kind: kind.into(),
                });
            }
            '?' => st.files.push(FileChange {
                path: rec[2..].to_string(),
                orig_path: None,
                staged: ".".into(),
                unstaged: "?".into(),
                kind: "untracked".into(),
            }),
            _ => {}
        }
    }
    st.clean = st.files.is_empty();
    st
}

pub fn diff(repo: &Path, file: Option<&str>, staged: bool) -> AppResult<String> {
    let mut args = vec![LITERAL, "diff", "--no-color", "--no-ext-diff"];
    if staged {
        args.push("--cached");
    }
    args.push("--");
    if let Some(f) = file {
        validate_rel_path(f)?;
        args.push(f);
    }
    let mut out = git(repo, &args)?;
    if out.len() > MAX_DIFF {
        let mut end = MAX_DIFF;
        while !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
        out.push_str("\n… diff truncated (larger than 2 MB)\n");
    }
    Ok(out)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Commit {
    pub hash: String,
    pub short: String,
    pub author: String,
    pub date: String,
    pub subject: String,
}

pub fn log(repo: &Path, limit: u32) -> AppResult<Vec<Commit>> {
    let n = format!("-n{}", limit.clamp(1, 500));
    let out = match git(
        repo,
        &[
            "log",
            &n,
            "--pretty=format:%H%x1f%h%x1f%an%x1f%aI%x1f%s%x1e",
        ],
    ) {
        Ok(o) => o,
        // Repository without commits yet.
        Err(AppError::Git(e)) if e.contains("does not have any commits") => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    Ok(parse_commits(&out))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub name: String,
    pub current: bool,
}

pub fn branches(repo: &Path) -> AppResult<Vec<Branch>> {
    let out = git(repo, &["branch", "--format=%(HEAD)%1f%(refname:short)"])?;
    Ok(out
        .lines()
        .filter_map(|l| {
            let (h, n) = l.split_once('\x1f')?;
            Some(Branch {
                name: n.to_string(),
                current: h == "*",
            })
        })
        .collect())
}

pub fn validate_branch(repo: &Path, name: &str) -> AppResult<()> {
    if name.is_empty() || name.starts_with('-') || name.len() > 250 {
        return Err(AppError::Validation("invalid branch name".into()));
    }
    git(repo, &["check-ref-format", "--branch", name])
        .map(|_| ())
        .map_err(|_| AppError::Validation(format!("invalid branch name: {name}")))
}

/// Switch branch only when the working tree is clean (never discards changes).
pub fn checkout(repo: &Path, branch: &str) -> AppResult<()> {
    validate_branch(repo, branch)?;
    let st = status(repo)?;
    if st.files.iter().any(|f| f.kind != "untracked") {
        return Err(AppError::Conflict(
            "the working tree has uncommitted changes; commit or stash them first".into(),
        ));
    }
    git(repo, &["switch", branch]).map(|_| ())
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Worktree {
    pub path: String,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub is_main: bool,
    pub locked: bool,
    pub prunable: bool,
}

pub fn worktrees(repo: &Path) -> AppResult<Vec<Worktree>> {
    Ok(parse_worktrees(&git(
        repo,
        &["worktree", "list", "--porcelain"],
    )?))
}

pub fn parse_worktrees(out: &str) -> Vec<Worktree> {
    let mut v = Vec::new();
    for block in out.split("\n\n").filter(|b| !b.trim().is_empty()) {
        let mut wt = Worktree {
            path: String::new(),
            head: None,
            branch: None,
            is_main: v.is_empty(),
            locked: false,
            prunable: false,
        };
        for line in block.lines() {
            if let Some(p) = line.strip_prefix("worktree ") {
                wt.path = p.to_string();
            } else if let Some(h) = line.strip_prefix("HEAD ") {
                wt.head = Some(h.chars().take(12).collect());
            } else if let Some(b) = line.strip_prefix("branch ") {
                wt.branch = Some(b.trim_start_matches("refs/heads/").to_string());
            } else if line.starts_with("locked") {
                wt.locked = true;
            } else if line.starts_with("prunable") {
                wt.prunable = true;
            }
        }
        if !wt.path.is_empty() {
            v.push(wt);
        }
    }
    v
}

pub fn worktree_add(
    repo: &Path,
    target: &Path,
    branch: &str,
    create_branch: bool,
    base: Option<&str>,
) -> AppResult<()> {
    validate_branch(repo, branch)?;
    if target.exists() {
        return Err(AppError::Conflict(format!(
            "target folder already exists: {}",
            target.display()
        )));
    }
    let t = target.to_string_lossy().into_owned();
    let mut args: Vec<&str> = vec!["worktree", "add"];
    if create_branch {
        args.extend(["-b", branch, &t]);
        if let Some(b) = base {
            validate_branch(repo, b)?;
            args.push(b);
        }
    } else {
        args.extend([t.as_str(), branch]);
    }
    git(repo, &args).map(|_| ())
}

/// The same path written two ways (`\` or `/`, a trailing separator, `\\?\`, letter case on
/// Windows), without touching the disk.
pub fn same_spelling(a: &str, b: &str) -> bool {
    spelled(a) == spelled(b)
}

fn spelled(s: &str) -> String {
    let s = s.replace('\\', "/");
    let s = s.trim_end_matches('/');
    let s = s.strip_prefix("//?/").unwrap_or(s);
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s.to_string()
    }
}

/// Whether two paths name the same folder. Spelling first (separators, trailing slash, case on
/// Windows), then the real location on disk: git reports resolved paths, while the same folder can
/// be reached through a symlink (macOS `/var` → `/private/var`) or an 8.3 short name on Windows
/// (`C:\Users\RUNNER~1`).
pub fn same_location(a: &str, b: &str) -> bool {
    if same_spelling(a, b) {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => spelled(&x.to_string_lossy()) == spelled(&y.to_string_lossy()),
        _ => false,
    }
}

#[cfg(test)]
mod same_location_tests {
    #[test]
    fn same_folder_spelled_differently_or_reached_another_way() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        let p = dir.path().to_string_lossy().into_owned();
        assert!(super::same_location(&p, &format!("{p}/")));
        // Same place on disk, different spelling: resolved through the file system.
        let around = dir.path().join("sub").join("..");
        assert!(super::same_location(&p, &around.to_string_lossy()));
        let real = std::fs::canonicalize(dir.path()).unwrap();
        assert!(super::same_location(&p, &real.to_string_lossy()));
        assert!(!super::same_location(
            &p,
            &dir.path().join("sub").to_string_lossy()
        ));
    }
}

/// Remove a worktree. Git itself refuses when it has modifications; we never pass --force.
pub fn worktree_remove(repo: &Path, target: &Path) -> AppResult<()> {
    let list = worktrees(repo)?;
    let t = target.to_string_lossy();
    match list.iter().find(|w| same_location(&w.path, &t)) {
        None => Err(AppError::NotFound(
            "worktree not found in this repository".into(),
        )),
        Some(w) if w.is_main => Err(AppError::Validation(
            "the main worktree cannot be removed".into(),
        )),
        Some(_) => git(repo, &["worktree", "remove", &target.to_string_lossy()]).map(|_| ()),
    }
}

fn validate_paths(paths: &[String]) -> AppResult<()> {
    if paths.is_empty() {
        return Err(AppError::Validation("no file selected".into()));
    }
    paths.iter().try_for_each(|p| validate_rel_path(p))
}

fn has_head(repo: &Path) -> bool {
    git(repo, &["rev-parse", "--verify", "-q", "HEAD"]).is_ok()
}

fn parse_commits(out: &str) -> Vec<Commit> {
    out.split('\x1e')
        .filter_map(|r| {
            let f: Vec<&str> = r.trim_matches(['\n', '\r']).split('\x1f').collect();
            (f.len() == 5).then(|| Commit {
                hash: f[0].into(),
                short: f[1].into(),
                author: f[2].into(),
                date: f[3].into(),
                subject: f[4].into(),
            })
        })
        .collect()
}

/// Content of an untracked file shown as an added-file diff (git diff ignores untracked files).
pub fn untracked_diff(repo: &Path, file: &str) -> AppResult<String> {
    validate_rel_path(file)?;
    let st = status(repo)?;
    if !st
        .files
        .iter()
        .any(|f| f.path == file && f.kind == "untracked")
    {
        return Err(AppError::Validation("not an untracked file".into()));
    }
    let bytes = std::fs::read(repo.join(file))
        .map_err(|e| AppError::Git(format!("cannot read {file}: {e}")))?;
    if bytes.contains(&0) {
        return Ok(format!("new file {file}\n(binary content not shown)\n"));
    }
    let truncated = bytes.len() > MAX_DIFF;
    let mut text = String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_DIFF)]).into_owned();
    if text.ends_with('\n') {
        text.pop();
    }
    let lines: Vec<&str> = if text.is_empty() {
        vec![]
    } else {
        text.split('\n').collect()
    };
    let mut out = format!(
        "new file {file}\n--- /dev/null\n+++ b/{file}\n@@ -0,0 +1,{} @@\n",
        lines.len()
    );
    for l in lines {
        out.push('+');
        out.push_str(l.trim_end_matches('\r'));
        out.push('\n');
    }
    if truncated {
        out.push_str("\n… file truncated (larger than 2 MB)\n");
    }
    Ok(out)
}

/// File names the user picked are passed as they are: `*`, `?`, `[` or a leading `:` in a name
/// must not widen the command to other files.
const LITERAL: &str = "--literal-pathspecs";

/// `git add -- <paths>` (files the user selected).
pub fn stage(repo: &Path, paths: &[String]) -> AppResult<()> {
    validate_paths(paths)?;
    let mut args = vec![LITERAL, "add", "--"];
    args.extend(paths.iter().map(String::as_str));
    git(repo, &args).map(|_| ())
}

/// Removes files from the index; the working tree is untouched.
pub fn unstage(repo: &Path, paths: &[String]) -> AppResult<()> {
    validate_paths(paths)?;
    let mut args = if has_head(repo) {
        vec![LITERAL, "restore", "--staged", "--"]
    } else {
        vec![LITERAL, "rm", "--cached", "-q", "--"]
    };
    args.extend(paths.iter().map(String::as_str));
    git(repo, &args).map(|_| ())
}

/// Commits what is staged, nothing else. The repository's hooks run normally.
/// Returns the new commit hash.
pub fn commit(repo: &Path, message: &str) -> AppResult<String> {
    let message = message.trim();
    if message.is_empty() {
        return Err(AppError::Validation("the commit message is empty".into()));
    }
    let st = status(repo)?;
    if st.files.iter().any(|f| f.kind == "conflicted") {
        return Err(AppError::Conflict(
            "resolve the conflicted files first".into(),
        ));
    }
    if !st.files.iter().any(|f| f.staged != ".") {
        return Err(AppError::Validation("nothing is staged".into()));
    }
    git(repo, &["commit", "-q", "-m", message])?;
    Ok(git(repo, &["rev-parse", "HEAD"])?.trim().to_string())
}

/// Throws away the unstaged changes of one tracked file (`git restore -- <file>`), after the user
/// confirmed it. Untracked files are refused: deleting files is left to the user.
pub fn discard(repo: &Path, file: &str) -> AppResult<()> {
    validate_rel_path(file)?;
    let st = status(repo)?;
    match st.files.iter().find(|f| f.path == file) {
        None => Err(AppError::NotFound("the file has no changes".into())),
        Some(f) if f.kind == "untracked" => Err(AppError::Validation(
            "untracked files are not deleted by DevCorePilot".into(),
        )),
        Some(f) if f.unstaged == "." => Err(AppError::Validation(
            "the file has no unstaged changes".into(),
        )),
        Some(_) => git(repo, &[LITERAL, "restore", "--", file]).map(|_| ()),
    }
}

pub fn branch_exists(repo: &Path, name: &str) -> bool {
    validate_branch(repo, name).is_ok()
        && git(
            repo,
            &["rev-parse", "--verify", "-q", &format!("refs/heads/{name}")],
        )
        .is_ok()
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeInfo {
    pub branch: String,
    pub base: String,
    /// Commits on the branch that are not in the base.
    pub ahead: i64,
    /// Commits on the base that are not in the branch.
    pub behind: i64,
    pub commits: Vec<Commit>,
    pub stat: String,
    pub worktree_clean: bool,
    /// Untracked files in the worktree: they are not part of any commit, so not of the merge.
    pub worktree_untracked: usize,
    pub main_path: String,
    pub main_branch: Option<String>,
    pub main_clean: bool,
    /// Why the merge cannot be proposed right now (empty = it can).
    pub blockers: Vec<String>,
    /// Files git predicts as conflicting for this merge (`git merge-tree`, nothing touched);
    /// `None` when this git cannot tell.
    pub predicted_conflicts: Option<Vec<String>>,
}

/// What merging `branch` (checked out in `worktree`) into `base` would do, as reported by git.
pub fn merge_info(main: &Path, worktree: &Path, branch: &str, base: &str) -> AppResult<MergeInfo> {
    validate_branch(main, branch)?;
    validate_branch(main, base)?;
    let range = format!("{base}...{branch}");
    let counts = git(main, &["rev-list", "--left-right", "--count", &range])?;
    let mut it = counts
        .split_whitespace()
        .map(|n| n.parse::<i64>().unwrap_or(0));
    let behind = it.next().unwrap_or(0);
    let ahead = it.next().unwrap_or(0);
    let commits = parse_commits(&git(
        main,
        &[
            "log",
            "-n200",
            "--pretty=format:%H%x1f%h%x1f%an%x1f%aI%x1f%s%x1e",
            &format!("{base}..{branch}"),
        ],
    )?);
    let stat = git(main, &["diff", "--no-color", "--stat", &range])?;
    let wt = status(worktree)?;
    let mn = status(main)?;
    let tracked_dirty = |s: &GitStatus| s.files.iter().any(|f| f.kind != "untracked");
    let mut blockers = Vec::new();
    if wt.branch.as_deref() != Some(branch) {
        blockers.push(format!("The worktree is no longer on {branch}"));
    }
    if tracked_dirty(&wt) {
        blockers.push("The worktree has uncommitted changes".into());
    }
    if mn.branch.as_deref() != Some(base) {
        blockers.push(format!(
            "The main folder is on {} instead of {base}",
            mn.branch.as_deref().unwrap_or("a detached HEAD")
        ));
    }
    if tracked_dirty(&mn) {
        blockers.push("The main folder has uncommitted changes".into());
    }
    if ahead == 0 {
        blockers.push(format!("{branch} has no commit that {base} does not have"));
    }
    Ok(MergeInfo {
        branch: branch.into(),
        base: base.into(),
        ahead,
        behind,
        commits,
        stat,
        worktree_clean: !tracked_dirty(&wt),
        worktree_untracked: wt.files.iter().filter(|f| f.kind == "untracked").count(),
        main_path: main.to_string_lossy().into_owned(),
        main_branch: mn.branch.clone(),
        main_clean: !tracked_dirty(&mn),
        blockers,
        predicted_conflicts: if ahead > 0 {
            predicted_conflicts(main, base, branch)
        } else {
            Some(vec![])
        },
    })
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(tag = "result", rename_all = "camelCase")]
pub enum MergeOutcome {
    /// Merge commit created.
    Merged { hash: String },
    /// Git reported conflicts: the merge was aborted, the base is unchanged.
    Conflict { files: Vec<String>, message: String },
}

/// Merges `branch` into `base` in the main worktree with `--no-ff`, after re-checking every
/// condition of [`merge_info`]. On conflict the merge is aborted (`git merge --abort`) and the
/// conflicted files are reported; nothing is resolved automatically.
pub fn merge(main: &Path, worktree: &Path, branch: &str, base: &str) -> AppResult<MergeOutcome> {
    let info = merge_info(main, worktree, branch, base)?;
    if let Some(b) = info.blockers.first() {
        return Err(AppError::Conflict(b.clone()));
    }
    let msg = format!("Merge branch '{branch}' into {base}");
    let (ok, out, err) = git_raw(main, &["merge", "--no-ff", "--no-edit", "-m", &msg, branch])?;
    if ok {
        return Ok(MergeOutcome::Merged {
            hash: git(main, &["rev-parse", "HEAD"])?.trim().to_string(),
        });
    }
    let files: Vec<String> = status(main)?
        .files
        .into_iter()
        .filter(|f| f.kind == "conflicted")
        .map(|f| f.path)
        .collect();
    // Only abort a merge that is actually in progress (a refused merge leaves nothing to abort).
    if git(main, &["rev-parse", "--verify", "-q", "MERGE_HEAD"]).is_ok() {
        git(main, &["merge", "--abort"])?;
    }
    if files.is_empty() {
        return Err(AppError::Git(
            format!("{} {}", err.trim(), out.trim()).trim().to_string(),
        ));
    }
    Ok(MergeOutcome::Conflict {
        files,
        message: out.trim().to_string(),
    })
}

// ───────────── Overlaps between worktrees (B.3, TD-032) ─────────────
// Measured by git only: which files two working folders of the same repository both changed since
// their common commit, and which of them git itself predicts as conflicting when their commits are
// merged (`git merge-tree --write-tree`, git 2.38+). No working folder, index or ref is touched;
// merge-tree only adds unreferenced objects to the object store (removed by git's own gc).

/// Most worktrees compared in one pass (n·(n−1)/2 pairs).
const MAX_OVERLAP_WORKTREES: usize = 12;
/// Most shared files reported per pair.
const MAX_SHARED_FILES: usize = 200;

fn full_head(worktree: &Path) -> Option<String> {
    git(worktree, &["rev-parse", "--verify", "-q", "HEAD"])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn merge_base(repo: &Path, a: &str, b: &str) -> Option<String> {
    git(repo, &["merge-base", a, b])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Files of `worktree` that differ from `base`: committed, staged and unstaged changes of tracked
/// files (`git diff <base>` compares the working folder), plus untracked files. Renames count as
/// two paths (old and new).
pub fn changed_since(worktree: &Path, base: &str) -> AppResult<Vec<String>> {
    let out = git(
        worktree,
        &["diff", "--name-only", "--no-renames", "-z", base, "--"],
    )?;
    let mut files: Vec<String> = out
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    files.extend(
        status(worktree)?
            .files
            .into_iter()
            .filter(|f| f.kind == "untracked")
            .map(|f| f.path),
    );
    files.sort();
    files.dedup();
    Ok(files)
}

/// What git predicts when merging two commits, without touching any working folder:
/// `Some(files)` (empty = merges cleanly), `None` when this git cannot tell (older than 2.38).
pub fn predicted_conflicts(repo: &Path, a: &str, b: &str) -> Option<Vec<String>> {
    let (ok, out, _) = git_raw(
        repo,
        &[
            "merge-tree",
            "--write-tree",
            "--name-only",
            "--no-messages",
            "-z",
            a,
            b,
        ],
    )
    .ok()?;
    let mut parts = out.split('\0').filter(|s| !s.is_empty());
    // First the tree id, then one conflicted path per entry.
    let tree = parts.next()?;
    if tree.len() < 40 || !tree.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut files: Vec<String> = parts.map(str::to_string).collect();
    files.sort();
    files.dedup();
    match (ok, files.is_empty()) {
        (true, _) => Some(vec![]),
        (false, false) => Some(files),
        // Failed without naming a file: not a prediction (unknown option, bad revision…).
        (false, true) => None,
    }
}

#[derive(Debug, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OverlapSide {
    pub path: String,
    pub branch: Option<String>,
    pub is_main: bool,
    /// Shared files that are not committed yet in this folder.
    pub uncommitted: Vec<String>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Overlap {
    pub a: OverlapSide,
    pub b: OverlapSide,
    /// Files both folders changed since their common commit (measured, may be truncated).
    pub shared: Vec<String>,
    pub shared_total: usize,
    /// Files git predicts as conflicting when the two folders' commits are merged.
    /// `None`: git cannot predict it (older than 2.38). Uncommitted changes are not covered.
    pub conflicts: Option<Vec<String>>,
}

#[derive(Debug, Serialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct OverlapReport {
    /// Working folders compared (main folder first).
    pub folders: Vec<String>,
    /// Worktrees left out because there were more than the per-pass limit.
    pub skipped: usize,
    pub overlaps: Vec<Overlap>,
}

/// Compares every pair of working folders of the repository (main folder and worktrees).
pub fn overlaps(repo: &Path) -> AppResult<OverlapReport> {
    let all: Vec<Worktree> = worktrees(repo)?
        .into_iter()
        .filter(|w| !w.prunable && Path::new(&w.path).is_dir())
        .collect();
    let skipped = all.len().saturating_sub(MAX_OVERLAP_WORKTREES);
    let list: Vec<(Worktree, String)> = all
        .into_iter()
        .take(MAX_OVERLAP_WORKTREES)
        .filter_map(|w| full_head(Path::new(&w.path)).map(|h| (w, h)))
        .collect();
    // Uncommitted files of each folder (tracked changes and untracked files).
    let dirty: Vec<Vec<String>> = list
        .iter()
        .map(|(w, _)| {
            status(Path::new(&w.path))
                .map(|s| {
                    s.files
                        .into_iter()
                        .flat_map(|f| std::iter::once(f.path).chain(f.orig_path))
                        .collect()
                })
                .unwrap_or_default()
        })
        .collect();
    let mut changed: std::collections::HashMap<(usize, String), Vec<String>> =
        std::collections::HashMap::new();
    let mut get_changed = |i: usize, base: &str| -> AppResult<Vec<String>> {
        if let Some(v) = changed.get(&(i, base.to_string())) {
            return Ok(v.clone());
        }
        let v = changed_since(Path::new(&list[i].0.path), base)?;
        changed.insert((i, base.to_string()), v.clone());
        Ok(v)
    };
    let mut overlaps = Vec::new();
    for i in 0..list.len() {
        for j in i + 1..list.len() {
            let (ha, hb) = (&list[i].1, &list[j].1);
            let Some(base) = merge_base(repo, ha, hb) else {
                continue;
            };
            let fa = get_changed(i, &base)?;
            let fb = get_changed(j, &base)?;
            let shared: Vec<String> = fa
                .iter()
                .filter(|f| fb.binary_search(f).is_ok())
                .cloned()
                .collect();
            if shared.is_empty() {
                continue;
            }
            let side = |k: usize| OverlapSide {
                path: list[k].0.path.clone(),
                branch: list[k].0.branch.clone(),
                is_main: list[k].0.is_main,
                uncommitted: shared
                    .iter()
                    .filter(|f| dirty[k].contains(f))
                    .cloned()
                    .collect(),
            };
            let conflicts = if ha == hb {
                Some(vec![])
            } else {
                predicted_conflicts(repo, ha, hb)
            };
            overlaps.push(Overlap {
                a: side(i),
                b: side(j),
                shared_total: shared.len(),
                shared: shared.into_iter().take(MAX_SHARED_FILES).collect(),
                conflicts,
            });
        }
    }
    Ok(OverlapReport {
        folders: list.iter().map(|(w, _)| w.path.clone()).collect(),
        skipped,
        overlaps,
    })
}

/// `git branch -d`: git refuses when the branch is not merged. Never `-D`.
pub fn branch_delete(repo: &Path, name: &str) -> AppResult<()> {
    validate_branch(repo, name)?;
    git(repo, &["branch", "-d", name]).map(|_| ())
}

fn validate_rel_path(p: &str) -> AppResult<()> {
    let path = Path::new(p);
    if path.is_absolute()
        || p.starts_with('-')
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(AppError::Validation("invalid file path".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_porcelain_v2() {
        let out = "# branch.oid 1234567890abcdef\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\0\
1 .M N... 100644 100644 100644 aaa bbb src/a.rs\0\
1 A. N... 000000 100644 100644 000 bbb new file.ts\0\
2 R. N... 100644 100644 100644 aaa bbb R100 b.rs\0old.rs\0\
? notes.md\0";
        let st = parse_status(out);
        assert_eq!(st.branch.as_deref(), Some("main"));
        assert_eq!((st.ahead, st.behind), (2, 1));
        assert_eq!(st.files.len(), 4);
        assert_eq!(st.files[0].kind, "modified");
        assert_eq!(st.files[1].path, "new file.ts");
        assert_eq!(st.files[1].kind, "added");
        assert_eq!(st.files[2].orig_path.as_deref(), Some("old.rs"));
        assert_eq!(st.files[3].kind, "untracked");
        assert!(!st.clean);
    }

    #[test]
    fn parses_worktrees() {
        let out = "worktree /r/main\nHEAD abc\nbranch refs/heads/main\n\nworktree /r/wt\nHEAD def\nbranch refs/heads/feat\nlocked\n";
        let w = parse_worktrees(out);
        assert_eq!(w.len(), 2);
        assert!(w[0].is_main);
        assert_eq!(w[1].branch.as_deref(), Some("feat"));
        assert!(w[1].locked);
    }

    #[test]
    fn rejects_dangerous_paths() {
        assert!(validate_rel_path("../x").is_err());
        assert!(validate_rel_path("--output=x").is_err());
        assert!(validate_rel_path("src/a.rs").is_ok());
    }

    #[test]
    fn file_names_are_not_patterns() {
        if version().is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let r = &dir.path().join("repo");
        std::fs::create_dir(r).unwrap();
        init_repo(r);
        let all = ["x[ab].txt", "xa.txt", "xb.txt"];
        for n in all {
            std::fs::write(r.join(n), "1\n").unwrap();
        }
        stage(r, &all.map(String::from)).unwrap();
        commit(r, "init").unwrap();
        for n in all {
            std::fs::write(r.join(n), "2\n").unwrap();
        }
        // Only the picked file is restored, staged or unstaged: "[ab]" is not a pattern.
        discard(r, "x[ab].txt").unwrap();
        assert_eq!(
            std::fs::read_to_string(r.join("x[ab].txt")).unwrap().trim(),
            "1"
        );
        assert_eq!(
            std::fs::read_to_string(r.join("xa.txt")).unwrap().trim(),
            "2"
        );
        std::fs::write(r.join("x[ab].txt"), "3\n").unwrap();
        stage(r, &["x[ab].txt".into()]).unwrap();
        let staged = |n: &str| {
            status(r)
                .unwrap()
                .files
                .into_iter()
                .any(|f| f.path == n && f.staged != ".")
        };
        assert!(staged("x[ab].txt") && !staged("xa.txt") && !staged("xb.txt"));
        unstage(r, &["x[ab].txt".into()]).unwrap();
        assert!(!staged("x[ab].txt"));
        // The diff of the picked file shows that file only.
        std::fs::write(r.join("xa.txt"), "other\n").unwrap();
        let d = diff(r, Some("x[ab].txt"), false).unwrap();
        assert!(d.contains("x[ab].txt") && !d.contains("xa.txt"), "{d}");
    }

    fn init_repo(r: &Path) {
        git(r, &["init", "-q", "-b", "main"]).unwrap();
        git(r, &["config", "user.email", "t@example.com"]).unwrap();
        git(r, &["config", "user.name", "T"]).unwrap();
        git(r, &["config", "commit.gpgsign", "false"]).unwrap();
    }

    #[test]
    fn changes_commit_and_merge_workflow() {
        if version().is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let r = &dir.path().join("repo");
        std::fs::create_dir(r).unwrap();
        init_repo(r);
        // Stage / unstage before the first commit (no HEAD yet).
        std::fs::write(
            r.join("a.txt"),
            "1
",
        )
        .unwrap();
        stage(r, &["a.txt".into()]).unwrap();
        unstage(r, &["a.txt".into()]).unwrap();
        assert!(commit(r, "nothing").is_err(), "nothing staged");
        stage(r, &["a.txt".into()]).unwrap();
        assert!(commit(r, "  ").is_err(), "empty message");
        let h = commit(r, "init").unwrap();
        assert_eq!(h.len(), 40);
        assert!(stage(r, &["../x".into()]).is_err());
        assert!(stage(r, &[]).is_err());

        // Untracked file shown as an added file; discard refuses untracked, restores tracked.
        std::fs::write(
            r.join("new.txt"),
            "hello
world
",
        )
        .unwrap();
        let d = untracked_diff(r, "new.txt").unwrap();
        assert!(d.contains("+hello") && d.contains("+world") && d.contains("@@ -0,0 +1,2 @@"));
        assert!(discard(r, "new.txt").is_err());
        assert!(r.join("new.txt").exists());
        std::fs::write(
            r.join("a.txt"),
            "changed
",
        )
        .unwrap();
        discard(r, "a.txt").unwrap();
        assert_eq!(
            std::fs::read_to_string(r.join("a.txt")).unwrap().trim(),
            "1"
        );
        std::fs::remove_file(r.join("new.txt")).unwrap();

        // Worktree on its own branch, a commit there, then the proposed merge.
        let wt = dir.path().join("wt");
        worktree_add(r, &wt, "dcp/feature", true, Some("main")).unwrap();
        let info = merge_info(r, &wt, "dcp/feature", "main").unwrap();
        assert_eq!(info.ahead, 0);
        assert!(!info.blockers.is_empty(), "nothing to merge yet");
        std::fs::write(
            wt.join("b.txt"),
            "b
",
        )
        .unwrap();
        let info = merge_info(r, &wt, "dcp/feature", "main").unwrap();
        assert_eq!(
            info.worktree_untracked, 1,
            "untracked files are reported, not merged"
        );
        stage(&wt, &["b.txt".into()]).unwrap();
        let info = merge_info(r, &wt, "dcp/feature", "main").unwrap();
        assert!(
            info.blockers
                .iter()
                .any(|b| b.contains("worktree has uncommitted"))
        );
        commit(&wt, "add b").unwrap();
        let info = merge_info(r, &wt, "dcp/feature", "main").unwrap();
        assert_eq!((info.ahead, info.behind), (1, 0));
        assert_eq!(info.commits[0].subject, "add b");
        assert!(info.stat.contains("b.txt"));
        assert!(info.blockers.is_empty(), "{:?}", info.blockers);
        // A dirty main folder blocks the merge.
        std::fs::write(
            r.join("a.txt"),
            "dirty
",
        )
        .unwrap();
        assert!(merge(r, &wt, "dcp/feature", "main").is_err());
        discard(r, "a.txt").unwrap();
        match merge(r, &wt, "dcp/feature", "main").unwrap() {
            MergeOutcome::Merged { hash } => assert_eq!(hash.len(), 40),
            o => panic!("{o:?}"),
        }
        assert!(r.join("b.txt").exists());
        assert!(log(r, 1).unwrap()[0].subject.contains("Merge branch"));

        // Conflict: aborted, base unchanged, files reported.
        std::fs::write(
            wt.join("a.txt"),
            "from branch
",
        )
        .unwrap();
        stage(&wt, &["a.txt".into()]).unwrap();
        commit(&wt, "branch edit").unwrap();
        std::fs::write(
            r.join("a.txt"),
            "from main
",
        )
        .unwrap();
        stage(r, &["a.txt".into()]).unwrap();
        commit(r, "main edit").unwrap();
        let before = git(r, &["rev-parse", "HEAD"]).unwrap();
        match merge(r, &wt, "dcp/feature", "main").unwrap() {
            MergeOutcome::Conflict { files, .. } => assert_eq!(files, vec!["a.txt".to_string()]),
            o => panic!("{o:?}"),
        }
        assert_eq!(git(r, &["rev-parse", "HEAD"]).unwrap(), before);
        assert!(
            status(r).unwrap().clean,
            "merge aborted, nothing left behind"
        );
        assert!(git(r, &["rev-parse", "--verify", "-q", "MERGE_HEAD"]).is_err());

        // branch -d refuses an unmerged branch (never -D).
        worktree_remove(r, &wt).unwrap();
        assert!(branch_delete(r, "dcp/feature").is_err());
        assert!(branch_exists(r, "dcp/feature"));
    }

    fn write(p: &Path, s: &str) {
        std::fs::write(p, s).unwrap();
    }

    fn commit_all(r: &Path, msg: &str) {
        git(r, &["add", "-A"]).unwrap();
        git(r, &["commit", "-q", "-m", msg]).unwrap();
    }

    #[test]
    fn overlaps_between_worktrees() {
        if version().is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let r = &dir.path().join("repo");
        std::fs::create_dir(r).unwrap();
        init_repo(r);
        write(&r.join("a.txt"), "1\n2\n3\n4\n5\n6\n7\n8\n");
        write(&r.join("b.txt"), "b\n");
        commit_all(r, "init");
        let w1 = dir.path().join("w1");
        let w2 = dir.path().join("w2");
        worktree_add(r, &w1, "dcp/one", true, Some("main")).unwrap();
        worktree_add(r, &w2, "dcp/two", true, Some("main")).unwrap();
        for w in [&w1, &w2] {
            git(w, &["config", "user.email", "t@example.com"]).unwrap();
            git(w, &["config", "user.name", "T"]).unwrap();
        }
        assert!(
            overlaps(r).unwrap().overlaps.is_empty(),
            "nothing changed yet"
        );
        assert_eq!(overlaps(r).unwrap().folders.len(), 3);

        // Different files: no overlap.
        write(&w1.join("b.txt"), "b1\n");
        write(&w2.join("new.txt"), "n\n");
        assert!(overlaps(r).unwrap().overlaps.is_empty());

        // Same file, uncommitted on both sides: shared, flagged as uncommitted, nothing to predict
        // from the commits (both still on the same commit).
        write(&w1.join("a.txt"), "1 one\n2\n3\n4\n5\n6\n7\n8\n");
        write(&w2.join("a.txt"), "1\n2\n3\n4\n5\n6\n7\n8 two\n");
        let rep = overlaps(r).unwrap();
        assert_eq!(rep.overlaps.len(), 1, "{rep:?}");
        let o = &rep.overlaps[0];
        assert_eq!(o.shared, vec!["a.txt".to_string()]);
        assert_eq!(o.a.uncommitted, vec!["a.txt".to_string()]);
        assert_eq!(o.b.uncommitted, vec!["a.txt".to_string()]);
        assert_eq!(o.conflicts, Some(vec![]));
        assert!(
            o.a.branch.as_deref() == Some("dcp/one") && o.b.branch.as_deref() == Some("dcp/two")
        );

        // Committed, different lines of the same file: shared but git merges it cleanly.
        commit_all(&w1, "one");
        commit_all(&w2, "two");
        let rep = overlaps(r).unwrap();
        let o = &rep.overlaps[0];
        assert_eq!(o.shared, vec!["a.txt".to_string()]);
        assert!(o.a.uncommitted.is_empty() && o.b.uncommitted.is_empty());
        assert_eq!(o.conflicts, Some(vec![]), "different lines merge cleanly");

        // Same line changed on both sides: git predicts the conflict; nothing was touched.
        write(&w1.join("a.txt"), "1 one\n2\n3\n4 ONE\n5\n6\n7\n8\n");
        write(&w2.join("a.txt"), "1\n2\n3\n4 TWO\n5\n6\n7\n8 two\n");
        commit_all(&w1, "one again");
        commit_all(&w2, "two again");
        let heads = (full_head(&w1), full_head(&w2), full_head(r));
        let rep = overlaps(r).unwrap();
        let o = &rep.overlaps[0];
        assert_eq!(o.conflicts, Some(vec!["a.txt".to_string()]));
        assert_eq!(
            heads,
            (full_head(&w1), full_head(&w2), full_head(r)),
            "no ref moved"
        );
        for w in [r.as_path(), &w1, &w2] {
            assert!(status(w).unwrap().clean, "no folder touched");
        }

        // The main folder counts too: an uncommitted edit there overlaps with both branches.
        write(&r.join("a.txt"), "main\n");
        let rep = overlaps(r).unwrap();
        assert_eq!(rep.overlaps.len(), 3);
        assert!(
            rep.overlaps
                .iter()
                .filter(|o| o.a.is_main)
                .all(|o| o.a.uncommitted == vec!["a.txt".to_string()])
        );
        git(r, &["checkout", "--", "a.txt"]).unwrap();

        // The proposed merge shows git's prediction before anything is merged.
        let info = merge_info(r, &w1, "dcp/one", "main").unwrap();
        assert_eq!(info.predicted_conflicts, Some(vec![]));
        git(r, &["merge", "-q", "--no-ff", "--no-edit", "dcp/two"]).unwrap();
        let info = merge_info(r, &w1, "dcp/one", "main").unwrap();
        assert_eq!(info.predicted_conflicts, Some(vec!["a.txt".to_string()]));
    }

    #[test]
    fn predicted_conflicts_rejects_bad_revisions() {
        if version().is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        init_repo(r);
        write(&r.join("a.txt"), "1\n");
        commit_all(r, "init");
        assert_eq!(predicted_conflicts(r, "HEAD", "HEAD"), Some(vec![]));
        assert_eq!(predicted_conflicts(r, "HEAD", "no-such-branch"), None);
    }

    #[test]
    fn real_repo_workflow() {
        if version().is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        git(r, &["init", "-q", "-b", "main"]).unwrap();
        git(r, &["config", "user.email", "t@example.com"]).unwrap();
        git(r, &["config", "user.name", "T"]).unwrap();
        git(r, &["config", "commit.gpgsign", "false"]).unwrap();
        assert!(is_repo(r));
        assert!(log(r, 10).unwrap().is_empty());
        std::fs::write(r.join("a.txt"), "1\n").unwrap();
        git(r, &["add", "."]).unwrap();
        git(r, &["commit", "-q", "-m", "init"]).unwrap();
        assert_eq!(log(r, 10).unwrap()[0].subject, "init");
        std::fs::write(r.join("a.txt"), "2\n").unwrap();
        assert!(diff(r, Some("a.txt"), false).unwrap().contains("+2"));
        let wt = dir
            .path()
            .parent()
            .unwrap()
            .join(format!("wt-{}", uuid::Uuid::new_v4().simple()));
        assert!(checkout(r, "main").is_err(), "dirty tree blocks checkout");
        worktree_add(r, &wt, "feature-x", true, None).unwrap();
        assert_eq!(worktrees(r).unwrap().len(), 2);
        assert!(branches(r).unwrap().iter().any(|b| b.name == "feature-x"));
        worktree_remove(r, &wt).unwrap();
        assert_eq!(worktrees(r).unwrap().len(), 1);
        assert!(validate_branch(r, "bad..name").is_err());
    }
}
