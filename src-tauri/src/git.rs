//! Git integration through the user's `git` CLI (TD-009). Argv only, never a shell.
//! Nothing here commits, merges, deletes branches or discards changes.

use crate::error::{AppError, AppResult};
use serde::Serialize;
use std::path::Path;
use std::process::{Command, Stdio};

const MAX_DIFF: usize = 2 * 1024 * 1024;

fn git(repo: &Path, args: &[&str]) -> AppResult<String> {
    let mut cmd = Command::new("git");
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
    if !out.status.success() {
        return Err(AppError::Git(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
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
    let mut args = vec!["diff", "--no-color", "--no-ext-diff"];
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
    Ok(out
        .split('\x1e')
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
        .collect())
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

/// Remove a worktree. Git itself refuses when it has modifications; we never pass --force.
pub fn worktree_remove(repo: &Path, target: &Path) -> AppResult<()> {
    let list = worktrees(repo)?;
    let norm = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_lowercase();
    let t = norm(&target.to_string_lossy());
    match list.iter().find(|w| norm(&w.path) == t) {
        None => Err(AppError::NotFound(
            "worktree not found in this repository".into(),
        )),
        Some(w) if w.is_main => Err(AppError::Validation(
            "the main worktree cannot be removed".into(),
        )),
        Some(_) => git(repo, &["worktree", "remove", &target.to_string_lossy()]).map(|_| ()),
    }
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
