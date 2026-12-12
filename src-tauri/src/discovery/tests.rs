use super::*;
use serde_json::json;

fn write_lines(path: &Path, lines: &[Value]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let body: String = lines.iter().map(|l| l.to_string() + "\n").collect();
    std::fs::write(path, body).unwrap();
}

#[test]
fn parses_documented_claude_agents_output() {
    let out = r#"[
      {"pid":22308,"cwd":"C:\\Dev\\App","kind":"interactive","startedAt":1795886049622,
       "sessionId":"aa629967-8d85-42fe-8004-78a6ff9b31ea","name":"App","status":"idle"},
      {"pid":1,"cwd":"/x","kind":"background","sessionId":"bad id with spaces"},
      {"cwd":"/y"}
    ]"#;
    let v = parse_claude_agents(out);
    assert_eq!(v.len(), 1);
    assert_eq!(
        v[0].provider_session_id,
        "aa629967-8d85-42fe-8004-78a6ff9b31ea"
    );
    assert!(v[0].active);
    assert_eq!(v[0].pid, Some(22308));
    assert_eq!(v[0].kind.as_deref(), Some("interactive"));
    assert_eq!(v[0].status.as_deref(), Some("idle"));
    assert_eq!(v[0].confidence, "documented");
    assert!(v[0].updated_at.as_deref().unwrap().starts_with("2026-"));
    assert!(parse_claude_agents("not json").is_empty());
}

#[test]
fn reads_claude_transcript_heads_best_effort() {
    let dir = tempfile::tempdir().unwrap();
    let id = "4b6f0a43-8a7b-4f5e-9d61-1d7f8d9b2c11";
    let p = dir
        .path()
        .join("projects")
        .join("C--x")
        .join(format!("{id}.jsonl"));
    write_lines(
        &p,
        &[
            json!({"type":"custom-title","customTitle":"Auth refactor","sessionId":id}),
            json!({"type":"user","isSidechain":true,"cwd":"C:\\x","message":{"role":"user","content":"sub-agent task"}}),
            json!({"type":"user","cwd":"C:\\x","message":{"role":"user","content":"<command-name>/clear</command-name>"}}),
            json!({"type":"user","cwd":"C:\\x","message":{"role":"user","content":[{"type":"text","text":"Refactor   the auth\nmiddleware"}]}}),
        ],
    );
    // Not a session transcript (name is not a UUID) and an empty one: ignored.
    write_lines(
        &dir.path().join("projects").join("C--x").join("notes.jsonl"),
        &[json!({"cwd":"C:\\x"})],
    );
    write_lines(
        &dir.path()
            .join("projects")
            .join("C--y")
            .join("5b6f0a43-8a7b-4f5e-9d61-1d7f8d9b2c11.jsonl"),
        &[json!({"type":"mode"})],
    );
    let s = read_claude_transcript(&p).unwrap();
    assert_eq!(s.title.as_deref(), Some("Auth refactor"));
    assert_eq!(s.cwd.as_deref(), Some("C:\\x"));
    assert_eq!(
        s.first_prompt.as_deref(),
        Some("Refactor the auth middleware")
    );
    assert_eq!(s.confidence, "best-effort");
    let all = claude_history(dir.path(), 10);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].provider_session_id, id);
}

#[test]
fn walks_codex_rollouts_newest_first() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("sessions");
    let mk = |day: &str, id: &str, prompt: &str| {
        write_lines(
            &root
                .join("2026")
                .join("11")
                .join(day)
                .join(format!("rollout-2026-11-{day}T10-00-00-{id}.jsonl")),
            &[
                json!({"type":"session_meta","payload":{"id":id,"cwd":"/repo"}}),
                json!({"type":"response_item","payload":{"role":"user","content":[{"type":"input_text","text":"<environment_context>…</environment_context>"}]}}),
                json!({"type":"event_msg","payload":{"type":"user_message","message":prompt}}),
            ],
        );
    };
    mk("27", "019a-old", "older task");
    mk("28", "019a-new", "fix the build");
    let v = codex_history(&root, 10);
    assert_eq!(
        v.iter()
            .map(|s| s.provider_session_id.as_str())
            .collect::<Vec<_>>(),
        ["019a-new", "019a-old"]
    );
    assert_eq!(v[0].first_prompt.as_deref(), Some("fix the build"));
    assert_eq!(v[0].cwd.as_deref(), Some("/repo"));
    assert_eq!(codex_history(&root, 1).len(), 1);
}

#[test]
fn merge_prefers_running_sessions_skips_managed_ones_and_matches_projects() {
    let mk = |id: &str, active: bool, cwd: &str, at: &str| ExternalSession {
        provider: ProviderId::ClaudeCode,
        provider_session_id: id.into(),
        cwd: Some(cwd.into()),
        title: None,
        first_prompt: if active {
            None
        } else {
            Some(format!("prompt {id}"))
        },
        updated_at: Some(at.into()),
        active,
        pid: active.then_some(42),
        kind: None,
        status: None,
        confidence: if active { "documented" } else { "best-effort" },
        source: "t",
        project_id: None,
        launcher: None,
    };
    let active = vec![mk("a", true, "C:\\Dev\\App", "2026-11-01T00:00:00Z")];
    let history = vec![
        mk("a", false, "C:\\Dev\\App", "2026-11-28T00:00:00Z"),
        mk("b", false, "c:/dev/app/", "2026-11-27T00:00:00Z"),
        mk("managed", false, "/z", "2026-11-29T00:00:00Z"),
    ];
    let known: HashSet<String> = ["managed".to_string()].into();
    let projects = vec![("p1".to_string(), "C:\\Dev\\App".to_string())];
    let v = merge(active, history, &known, &projects);
    assert_eq!(v.len(), 2);
    assert_eq!(v[0].provider_session_id, "a");
    assert!(v[0].active, "running sessions first");
    assert_eq!(
        v[0].first_prompt.as_deref(),
        Some("prompt a"),
        "history fills details"
    );
    assert_eq!(v[0].confidence, "documented");
    if cfg!(windows) {
        assert_eq!(
            v[1].project_id.as_deref(),
            Some("p1"),
            "paths compared case- and slash-insensitively"
        );
    }
}

#[test]
fn combines_claude_list_with_processes_and_leaves_own_sessions_out() {
    let claude = parse_claude_agents(
        r#"[{"pid":11,"cwd":"C:/a","kind":"interactive","sessionId":"aa629967-8d85-42fe-8004-78a6ff9b31ea","status":"busy"},
            {"pid":12,"cwd":"C:/own","kind":"interactive","sessionId":"bb629967-8d85-42fe-8004-78a6ff9b31ea","status":"idle"}]"#,
    );
    let agent = |provider, pid, id: Option<&str>, ancestors: Vec<u32>| processes::RunningAgent {
        provider,
        pid,
        cwd: Some(format!("C:/p{pid}")),
        start: 1_796_000_000,
        launcher: Some(format!("L{pid}")),
        session_id: id.map(String::from),
        ancestors,
        ancestor_exes: vec![],
    };
    let agents = vec![
        agent(ProviderId::ClaudeCode, 11, None, vec![1]),
        agent(ProviderId::Codex, 21, None, vec![1]),
        agent(ProviderId::Codex, 22, None, vec![1]),
        agent(ProviderId::Gemini, 31, Some("g-1"), vec![300, 1]),
        agent(ProviderId::OpenCode, 41, None, vec![1]),
    ];
    // 12: a Claude session this DevCorePilot runs; 300: the shell of one of its sessions.
    let own = Own {
        pids: [12, 300].into(),
        exe: None,
        host_dir: None,
    };
    let v = combine_running(claude, agents, &own);
    let summary: Vec<_> = v
        .iter()
        .map(|s| (s.provider, s.pid, s.launcher.clone(), s.confidence))
        .collect();
    assert_eq!(
        summary,
        vec![
            (
                ProviderId::ClaudeCode,
                Some(11),
                Some("L11".into()),
                "documented"
            ),
            (ProviderId::Codex, Some(21), Some("L21".into()), "process"),
            (ProviderId::Codex, Some(22), Some("L22".into()), "process"),
            (
                ProviderId::OpenCode,
                Some(41),
                Some("L41".into()),
                "process"
            ),
        ]
    );
    assert_eq!(
        v[0].status.as_deref(),
        Some("busy"),
        "Claude keeps its documented status"
    );
    assert_eq!(v[1].status, None, "status unknown for a process");
    // Two sessions without an id stay two entries after the merge.
    let merged = merge(v, Vec::new(), &HashSet::new(), &[]);
    assert_eq!(
        merged
            .iter()
            .filter(|s| s.provider == ProviderId::Codex)
            .count(),
        2
    );
}

#[test]
fn processes_started_by_this_devcorepilot_or_its_host_are_its_own() {
    let a = |pid, exe: &str| processes::RunningAgent {
        provider: ProviderId::OpenCode,
        pid,
        cwd: None,
        start: 0,
        launcher: None,
        session_id: None,
        ancestors: vec![1],
        ancestor_exes: vec![PathBuf::from(exe)],
    };
    let own = Own {
        pids: HashSet::new(),
        exe: Some(PathBuf::from("/apps/devcorepilot")),
        host_dir: Some(PathBuf::from("/data/host")),
    };
    let v = combine_running(
        vec![],
        vec![
            a(1, "/apps/devcorepilot"),
            a(2, "/data/host/bin/devcorepilot-host-abc"),
            a(3, "/other/devcorepilot"),
        ],
        &own,
    );
    assert_eq!(
        v.iter().map(|s| s.pid).collect::<Vec<_>>(),
        vec![Some(3)],
        "another DevCorePilot is not this one"
    );
}
