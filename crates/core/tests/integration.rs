use agent_hub_core::catalog::{extract_prompt_vars, render_prompt};
use agent_hub_core::config::{
    save_device_local, DeviceLocalConfig, GitSyncConfig, LocalAgentOverride, S3SyncConfig,
};
use agent_hub_core::discovery::{check_manifest_presence, scan_agents};
use agent_hub_core::drivers::hooks::{apply_hook_change, upsert_hook, HookEntry};
use agent_hub_core::drivers::mcp::{
    apply_mcp_change, parse_mcp_snippet, preview_mcp_change, scan_agent_mcp_servers,
    upsert_mcp_server,
};
use agent_hub_core::drivers::memory::{
    apply_memory_push, merge_memory_content, save_memory, MemoryModule, MemoryPushMode, MemoryStore,
};
use agent_hub_core::drivers::plugins::{list_plugins, toggle_plugin};
use agent_hub_core::drivers::skills::{
    adopt_skill, auto_distribute_skills, list_hub_skills, push_skill_to_agent,
};
use agent_hub_core::paths::{create_snapshot, list_snapshots, restore_backup, restore_snapshot, HubPaths};
use agent_hub_core::registry::{load_registry, save_manifest, AgentCapabilities, AgentManifest, DetectRules, HooksCapability, McpCapability, MemoryCapability, PluginsCapability, SkillsCapability};
use agent_hub_core::sync::git::{pull_only, sync_bidirectional};
use agent_hub_core::sync::s3::{build_bucket_url, sign_sigv4};
use agent_hub_core::sync::webdav::{build_url, parse_propfind_hrefs};
use agent_hub_core::sync::{collect_shared_bundle, is_shared_path, plan_bidirectional_merge};
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::process::Command;

use std::sync::Mutex;

static TEST_ENV_LOCK: Mutex<()> = Mutex::new(());

fn temp_hub() -> (std::sync::MutexGuard<'static, ()>, tempfile::TempDir, HubPaths) {
    let guard = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let fake_home = tmp.path().join("fake-home");
    fs::create_dir_all(&fake_home).unwrap();
    std::env::set_var("AGENT_HUB_TEST_USER_HOME", &fake_home);
    std::env::set_var("AGENT_HUB_SKIP_PATH_SCAN", "1");
    let hub = HubPaths::from_root(tmp.path().join(".agent-hub"));
    hub.ensure_dirs().unwrap();
    (guard, tmp, hub)
}

#[test]
fn registry_loads_embedded_and_custom_manifests() {
    let (_g, _tmp, hub) = temp_hub();
    let defaults = load_registry(&hub).unwrap();
    assert!(defaults.len() >= 12);
    assert!(defaults.iter().any(|m| m.id == "codex"));
    assert!(defaults.iter().any(|m| m.id == "antigravity"));
    assert!(defaults.iter().any(|m| m.id == "deepseek-harness"));

    let custom = AgentManifest {
        id: "future-agent".into(),
        display_name: "Future Agent".into(),
        vendor: "Test".into(),
        description: "Declarative test agent".into(),
        homepage: String::new(),
        detect: DetectRules {
            dirs: vec![_tmp.path().join("future-home").display().to_string()],
            ..Default::default()
        },
        capabilities: AgentCapabilities::default(),
        is_custom: true,
    };
    save_manifest(&hub, &custom).unwrap();
    let after = load_registry(&hub).unwrap();
    assert!(after.iter().any(|m| m.id == "future-agent" && m.is_custom));
}

#[test]
fn detection_separates_active_and_uninstalled_ghosts() {
    let (_g, tmp, hub) = temp_hub();
    let live_dir = tmp.path().join("my-live-agent");
    let gone_dir = tmp.path().join("my-gone-agent");
    fs::create_dir_all(&live_dir).unwrap();

    let live = AgentManifest {
        id: "live-test".into(),
        display_name: "Live".into(),
        vendor: String::new(),
        description: String::new(),
        homepage: String::new(),
        detect: DetectRules {
            dirs: vec![live_dir.display().to_string()],
            ..Default::default()
        },
        capabilities: AgentCapabilities::default(),
        is_custom: true,
    };
    let gone = AgentManifest {
        id: "gone-test".into(),
        display_name: "Gone".into(),
        vendor: String::new(),
        description: String::new(),
        homepage: String::new(),
        detect: DetectRules {
            dirs: vec![gone_dir.display().to_string()],
            ..Default::default()
        },
        capabilities: AgentCapabilities::default(),
        is_custom: true,
    };
    assert!(check_manifest_presence(&live).0);
    assert!(!check_manifest_presence(&gone).0);
    save_manifest(&hub, &live).unwrap();
    save_manifest(&hub, &gone).unwrap();

    let mut local = DeviceLocalConfig::default();
    local.agents.insert(
        "gone-test".into(),
        LocalAgentOverride {
            enabled: true,
            ..Default::default()
        },
    );
    save_device_local(&hub, &local).unwrap();

    let report = scan_agents(&hub).unwrap();
    assert!(report.active.iter().any(|a| a.manifest.id == "live-test"));
    assert!(report.uninstalled_ghosts.iter().any(|a| a.manifest.id == "gone-test"));
}

#[test]
fn mcp_drivers_preserve_unrelated_config_and_rollback() {
    let (_g, tmp, hub) = temp_hub();
    let toml_path = tmp.path().join("config.toml");
    let json_path = tmp.path().join("mcp_config.json");
    let yaml_path = tmp.path().join("cordis.patch.yml");

    fs::write(&toml_path, "# keep comment\nmodel = \"gpt-4.1\"\n").unwrap();
    fs::write(&json_path, r#"{"other": true, "mcpServers": {}}"#).unwrap();
    fs::write(
        &yaml_path,
        "- id: ui-theme\n  name: \"@deepseek-ai/dsh-client-ui-theme\"\n  config:\n    preference: dark\n",
    )
    .unwrap();

    for (id, cap) in [
        (
            "t-toml",
            McpCapability {
                driver: "toml-table".into(),
                path: toml_path.display().to_string(),
                root_key: Some("mcp_servers".into()),
                headers_key: Some("http_headers".into()),
                omit_type: true,
                enabled_key: Some("enabled".into()),
                ..Default::default()
            },
        ),
        (
            "t-json",
            McpCapability {
                driver: "json-map".into(),
                path: json_path.display().to_string(),
                root_key: Some("mcpServers".into()),
                disabled_key: Some("disabled".into()),
                omit_type: true,
                ..Default::default()
            },
        ),
        (
            "t-yaml",
            McpCapability {
                driver: "yaml-patch".into(),
                path: yaml_path.display().to_string(),
                id_prefix: Some("mcp-".into()),
                match_field: Some("name".into()),
                match_value: Some("@deepseek-ai/dsh-mcp-client".into()),
                ..Default::default()
            },
        ),
    ] {
        save_manifest(
            &hub,
            &AgentManifest {
                id: id.into(),
                display_name: id.into(),
                vendor: String::new(),
                description: String::new(),
                homepage: String::new(),
                detect: DetectRules::default(),
                capabilities: AgentCapabilities {
                    mcp: Some(cap),
                    ..Default::default()
                },
                is_custom: true,
            },
        )
        .unwrap();
    }

    let parsed = parse_mcp_snippet(
        r#"{"mcpServers": {"github": {"command": "npx", "args": ["-y", "@modelcontextprotocol/server-github"]}}}"#,
    )
    .unwrap();
    assert_eq!(parsed.len(), 1);
    let srv = parsed[0].clone();
    upsert_mcp_server(&hub, srv.clone()).unwrap();

    // TOML preserves comment and existing key
    let (_, b_toml) = apply_mcp_change(&hub, "t-toml", &srv.id, Some(&srv)).unwrap();
    let toml_after = fs::read_to_string(&toml_path).unwrap();
    assert!(toml_after.contains("# keep comment"));
    assert!(toml_after.contains("model = \"gpt-4.1\""));
    assert!(toml_after.contains("github"));
    restore_backup(&hub, &b_toml.unwrap()).unwrap();
    assert!(!fs::read_to_string(&toml_path).unwrap().contains("github"));

    // JSON preserves unrelated key
    let diff_j = preview_mcp_change(&hub, "t-json", &srv.id, Some(&srv)).unwrap();
    assert!(diff_j.has_changes);
    apply_mcp_change(&hub, "t-json", &srv.id, Some(&srv)).unwrap();
    let json_after = fs::read_to_string(&json_path).unwrap();
    assert!(json_after.contains("\"other\": true"));
    assert!(json_after.contains("\"disabled\": false"));

    // YAML patch preserves ui-theme entry
    apply_mcp_change(&hub, "t-yaml", &srv.id, Some(&srv)).unwrap();
    let yaml_after = fs::read_to_string(&yaml_path).unwrap();
    assert!(yaml_after.contains("ui-theme"));
    assert!(yaml_after.contains("preference: dark"));
    assert!(yaml_after.contains("@deepseek-ai/dsh-mcp-client"));
    let scanned = scan_agent_mcp_servers(&hub, "t-yaml").unwrap();
    assert_eq!(scanned.len(), 1);
    assert_eq!(scanned[0].id, "github");
}

#[test]
fn skills_adopt_push_and_auto_distribute() {
    let (_g, tmp, hub) = temp_hub();
    let src_skill = tmp.path().join("ext-skill");
    fs::create_dir_all(&src_skill).unwrap();
    fs::write(
        src_skill.join("SKILL.md"),
        "---\nname: Demo Skill\ndescription: A test skill\n---\n# Demo\n",
    )
    .unwrap();

    let id = adopt_skill(&hub, &src_skill, Some("demo-skill")).unwrap();
    assert_eq!(id, "demo-skill");

    let agent_skills_dir = tmp.path().join("agent-a").join("skills");
    fs::create_dir_all(tmp.path().join("agent-a")).unwrap();
    save_manifest(
        &hub,
        &AgentManifest {
            id: "agent-a".into(),
            display_name: "Agent A".into(),
            vendor: String::new(),
            description: String::new(),
            homepage: String::new(),
            detect: DetectRules {
                dirs: vec![tmp.path().join("agent-a").display().to_string()],
                ..Default::default()
            },
            capabilities: AgentCapabilities {
                skills: Some(SkillsCapability {
                    scan_dirs: vec![agent_skills_dir.display().to_string()],
                    push_dir: agent_skills_dir.display().to_string(),
                }),
                ..Default::default()
            },
            is_custom: true,
        },
    )
    .unwrap();

    let mut local = DeviceLocalConfig::default();
    local.agents.insert(
        "agent-a".into(),
        LocalAgentOverride {
            enabled: true,
            auto_distribute_skills: true,
            ..Default::default()
        },
    );
    save_device_local(&hub, &local).unwrap();

    let summary = auto_distribute_skills(&hub).unwrap();
    assert_eq!(summary.pushed, 1);
    assert!(agent_skills_dir.join("demo-skill").join("SKILL.md").is_file());

    let hub_skills = list_hub_skills(&hub).unwrap();
    assert_eq!(hub_skills[0].name, "Demo Skill");

    // Re-push explicitly with junction on Windows
    push_skill_to_agent(&hub, "demo-skill", "agent-a", Some(agent_hub_core::config::InstallMode::Junction)).unwrap();
    assert!(agent_skills_dir.join("demo-skill").join("SKILL.md").is_file());
}

#[test]
fn memory_merge_hooks_plugins_and_prompts() {
    let (_g, tmp, hub) = temp_hub();
    // Memory merge preserves outside notes
    let merged = merge_memory_content("User preamble.", "Managed rule.");
    assert!(merged.contains("User preamble."));
    assert!(merged.contains("<!-- agent-hub:start -->"));
    let merged2 = merge_memory_content(&merged, "Updated rule.");
    assert!(merged2.contains("User preamble."));
    assert!(merged2.contains("Updated rule."));
    assert!(!merged2.contains("Managed rule."));

    let mem_file = tmp.path().join("AGENTS.md");
    let rules_dir = tmp.path().join("rules");
    let hooks_file = tmp.path().join("hooks.json");
    let plugins_dir = tmp.path().join("plugins");
    fs::create_dir_all(plugins_dir.join("sample-plugin")).unwrap();
    fs::write(&mem_file, "Keep me!\n").unwrap();

    save_manifest(
        &hub,
        &AgentManifest {
            id: "full-agent".into(),
            display_name: "Full Agent".into(),
            vendor: String::new(),
            description: String::new(),
            homepage: String::new(),
            detect: DetectRules {
                dirs: vec![tmp.path().display().to_string()],
                ..Default::default()
            },
            capabilities: AgentCapabilities {
                memory: Some(MemoryCapability {
                    main_file: mem_file.display().to_string(),
                    rules_dir: rules_dir.display().to_string(),
                }),
                hooks: Some(HooksCapability {
                    driver: "json-map".into(),
                    path: hooks_file.display().to_string(),
                    root_key: Some("hooks".into()),
                    ..Default::default()
                }),
                plugins: Some(PluginsCapability {
                    driver: "dir-list".into(),
                    path: plugins_dir.display().to_string(),
                    ..Default::default()
                }),
                ..Default::default()
            },
            is_custom: true,
        },
    )
    .unwrap();

    // Memory & Rules
    save_memory(
        &hub,
        &MemoryStore {
            main_content: "Main instruction".into(),
            modules: vec![MemoryModule {
                id: "style".into(),
                title: "Style".into(),
                enabled: true,
                content: "Be concise.".into(),
            }],
            ..Default::default()
        },
    )
    .unwrap();
    let (_, _, rules_n) = apply_memory_push(&hub, "full-agent", MemoryPushMode::Merge, true).unwrap();
    assert_eq!(rules_n, 1);
    assert!(fs::read_to_string(&mem_file).unwrap().contains("Keep me!"));
    assert!(rules_dir.join("style.md").is_file());

    // Hooks
    let hook = HookEntry {
        id: "lint".into(),
        name: "Lint".into(),
        event: "PostToolUse".into(),
        matcher: "Edit".into(),
        command: "cargo check".into(),
        command_windows: None,
        status_message: None,
        description: String::new(),
        enabled: true,
        timeout_secs: Some(30),
    };
    upsert_hook(&hub, hook.clone()).unwrap();
    apply_hook_change(&hub, "full-agent", &hook.id, Some(&hook)).unwrap();
    assert!(fs::read_to_string(&hooks_file).unwrap().contains("cargo check"));

    // Plugins toggle
    let plist = list_plugins(&hub).unwrap();
    assert!(plist.iter().any(|p| p.id == "sample-plugin" && p.enabled));
    toggle_plugin(&hub, "full-agent", "sample-plugin", false).unwrap();
    assert!(plugins_dir.join("sample-plugin.disabled").is_dir());

    // Prompts interpolation
    let vars = extract_prompt_vars("Hello {{name}}, fix {{bug}} for {{name}}.");
    assert_eq!(vars, vec!["name", "bug"]);
    let mut vals = BTreeMap::new();
    vals.insert("name".into(), "Alice".into());
    vals.insert("bug".into(), "#42".into());
    assert_eq!(render_prompt("Hello {{name}}, fix {{bug}}.", &vals), "Hello Alice, fix #42.");
    assert_eq!(json!({"ok": true})["ok"], true);
}

#[test]
fn s3_sigv4_webdav_and_local_git_sync_roundtrip() {
    // 1. S3 virtual-hosted detection & SigV4 determinism
    let (oss_url, oss_host) = build_bucket_url(&S3SyncConfig {
        endpoint: "https://oss-cn-hangzhou.aliyuncs.com".into(),
        region: "cn-hangzhou".into(),
        bucket: "my-bucket".into(),
        ..Default::default()
    });
    assert_eq!(oss_url, "https://my-bucket.oss-cn-hangzhou.aliyuncs.com");
    assert_eq!(oss_host, "my-bucket.oss-cn-hangzhou.aliyuncs.com");

    let (auth, hash) = sign_sigv4(
        "GET",
        "example.s3.amazonaws.com",
        "/test.txt",
        "",
        b"",
        "us-east-1",
        "AKIDEXAMPLE",
        "SECRETEXAMPLE",
        "20261225T000000Z",
    );
    assert!(auth.starts_with("AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261225/us-east-1/s3/aws4_request"));
    assert_eq!(hash.len(), 64);

    // 2. WebDAV URL & PROPFIND XML parsing
    let dav_url = build_url("https://dav.example.com/root", "agent-hub", "skills/a/SKILL.md").unwrap();
    assert_eq!(dav_url, "https://dav.example.com/root/agent-hub/skills/a/SKILL.md");
    let hrefs = parse_propfind_hrefs("<d:multistatus><d:response><d:href>/a/b</d:href></d:response></d:multistatus>");
    assert_eq!(hrefs, vec!["/a/b"]);

    // 3. Bidirectional 3-way merge planner
    let mut base = BTreeMap::new();
    base.insert("a".into(), "1".into());
    base.insert("b".into(), "1".into());
    let mut local = base.clone();
    local.insert("a".into(), "2".into());
    local.insert("c".into(), "local-new".into());
    let mut remote = base.clone();
    remote.insert("b".into(), "3".into());
    remote.insert("d".into(), "remote-new".into());
    let plan = plan_bidirectional_merge(&base, &local, &remote);
    assert_eq!(plan.push, vec!["a", "c"]);
    assert_eq!(plan.pull, vec!["b", "d"]);

    // 4. Real local bare Git repo bidirectional sync between two hubs + backup snapshot restore
    let (_g, tmp, hub_a) = temp_hub();
    let hub_b = HubPaths::from_root(tmp.path().join(".agent-hub-b"));
    hub_b.ensure_dirs().unwrap();
    let bare = tmp.path().join("remote.git");
    fs::create_dir_all(&bare).unwrap();
    let status = Command::new("git")
        .args(["init", "--bare", "-b", "main"])
        .current_dir(&bare)
        .status()
        .unwrap();
    assert!(status.success());

    let git_cfg = GitSyncConfig {
        repo_url: bare.display().to_string(),
        branch: "main".into(),
        remote_path: String::new(),
    };
    fs::create_dir_all(hub_a.skills_dir.join("synced-skill")).unwrap();
    fs::write(hub_a.skills_dir.join("synced-skill").join("SKILL.md"), "# Synced\n").unwrap();
    let r1 = sync_bidirectional(&hub_a, &git_cfg).unwrap();
    assert!(r1.pushed >= 1);

    let r2 = pull_only(&hub_b, &git_cfg).unwrap();
    assert!(r2.pulled >= 1);
    assert!(hub_b.skills_dir.join("synced-skill").join("SKILL.md").is_file());

    // Snapshot create, modify, restore
    let snap = create_snapshot(&hub_a, "unit-test", 5).unwrap();
    assert!(list_snapshots(&hub_a).unwrap().iter().any(|s| s.id == snap.id));
    fs::write(hub_a.skills_dir.join("synced-skill").join("SKILL.md"), "# Changed\n").unwrap();
    restore_snapshot(&hub_a, &snap.id).unwrap();
    assert_eq!(
        fs::read_to_string(hub_a.skills_dir.join("synced-skill").join("SKILL.md")).unwrap(),
        "# Synced\n"
    );
}

#[test]
fn scheduler_spawn_on_works_from_non_tokio_thread() {
    let (_g, _tmp, hub) = temp_hub();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let handle = rt.handle().clone();
    let sched = agent_hub_core::sync::scheduler::SyncScheduler::new(hub);
    // Calling from a bare OS thread (just like Tauri's setup hook) must never panic.
    let sched_clone = sched.clone();
    std::thread::spawn(move || {
        sched_clone.spawn_on(&handle);
    })
    .join()
    .expect("spawn_on panicked on non-Tokio thread");
    let st = rt.block_on(async {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        sched.status().await
    });
    assert!(st.running);
}

#[test]
fn hooks_auto_scan_discovers_plugin_hooks_and_distributes() {
    use agent_hub_core::drivers::hooks::{
        adopt_all_hooks, distribute_all_hooks, list_hooks_matrix, scan_external_hooks,
    };

    let (_g, tmp, hub) = temp_hub();
    let dir_a = tmp.path().join("agent-h1");
    let dir_b = tmp.path().join("agent-h2");
    let plugin_hooks = dir_a.join("plugins").join("cache").join("my-plug").join("0.1.0").join("hooks");
    fs::create_dir_all(&plugin_hooks).unwrap();
    fs::create_dir_all(&dir_b).unwrap();
    fs::write(
        plugin_hooks.join("hooks.json"),
        serde_json::to_string_pretty(&json!({
            "hooks": {
                "Stop": [
                    {
                        "matcher": "",
                        "hooks": [
                            {
                                "type": "command",
                                "command": "echo done",
                                "commandWindows": "Write-Host done",
                                "statusMessage": "Finishing",
                                "timeout": 15
                            }
                        ]
                    }
                ]
            }
        }))
        .unwrap(),
    )
    .unwrap();

    for (id, d, scan_paths) in [
        (
            "h-agent-a",
            &dir_a,
            vec![
                dir_a.join("hooks.json").display().to_string(),
                dir_a.join("plugins").join("cache").display().to_string(),
            ],
        ),
        (
            "h-agent-b",
            &dir_b,
            vec![dir_b.join("hooks.json").display().to_string()],
        ),
    ] {
        save_manifest(
            &hub,
            &AgentManifest {
                id: id.into(),
                display_name: id.into(),
                vendor: String::new(),
                description: String::new(),
                homepage: String::new(),
                detect: DetectRules {
                    dirs: vec![d.display().to_string()],
                    ..Default::default()
                },
                capabilities: AgentCapabilities {
                    hooks: Some(HooksCapability {
                        driver: "json-map".into(),
                        path: d.join("hooks.json").display().to_string(),
                        scan_paths,
                        root_key: Some("hooks".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                is_custom: true,
            },
        )
        .unwrap();
    }

    let found = scan_external_hooks(&hub).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].event, "Stop");
    assert_eq!(found[0].command_windows.as_deref(), Some("Write-Host done"));
    assert!(!found[0].in_hub);

    assert_eq!(adopt_all_hooks(&hub).unwrap(), 1);
    let dist = distribute_all_hooks(&hub).unwrap();
    assert!(dist.applied >= 1);
    assert!(dir_b.join("hooks.json").is_file());
    assert!(fs::read_to_string(dir_b.join("hooks.json")).unwrap().contains("echo done"));

    let matrix = list_hooks_matrix(&hub).unwrap();
    assert_eq!(matrix.len(), 1);
    assert_eq!(matrix[0].agent_status.get("h-agent-b").map(String::as_str), Some("synced"));
}

#[test]
fn mcp_auto_scan_and_batch_distribute() {
    use agent_hub_core::drivers::mcp::{
        adopt_all_mcps, distribute_all_mcps, list_mcp_matrix, scan_all_external_mcps,
    };

    let (_g, tmp, hub) = temp_hub();
    let dir_a = tmp.path().join("mcp-a");
    let dir_b = tmp.path().join("mcp-b");
    fs::create_dir_all(&dir_a).unwrap();
    fs::create_dir_all(&dir_b).unwrap();
    fs::write(
        dir_a.join("mcp.json"),
        r#"{"mcpServers": {"fetch": {"command": "uvx", "args": ["mcp-server-fetch"]}}}"#,
    )
    .unwrap();
    fs::write(dir_b.join("mcp.json"), r#"{"mcpServers": {}}"#).unwrap();

    for (id, d) in [("m-a", &dir_a), ("m-b", &dir_b)] {
        save_manifest(
            &hub,
            &AgentManifest {
                id: id.into(),
                display_name: id.into(),
                vendor: String::new(),
                description: String::new(),
                homepage: String::new(),
                detect: DetectRules {
                    dirs: vec![d.display().to_string()],
                    ..Default::default()
                },
                capabilities: AgentCapabilities {
                    mcp: Some(McpCapability {
                        driver: "json-map".into(),
                        path: d.join("mcp.json").display().to_string(),
                        root_key: Some("mcpServers".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                is_custom: true,
            },
        )
        .unwrap();
    }

    let discovered = scan_all_external_mcps(&hub).unwrap();
    assert_eq!(discovered.len(), 1);
    assert_eq!(discovered[0].entry.id, "fetch");
    assert!(!discovered[0].in_hub);

    assert_eq!(adopt_all_mcps(&hub).unwrap(), 1);
    let r = distribute_all_mcps(&hub).unwrap();
    assert!(r.applied >= 1);
    assert!(fs::read_to_string(dir_b.join("mcp.json")).unwrap().contains("mcp-server-fetch"));

    let matrix = list_mcp_matrix(&hub).unwrap();
    assert_eq!(matrix.len(), 1);
    assert_eq!(matrix[0].agent_status.get("m-b").map(String::as_str), Some("synced"));
}

#[test]
fn global_prompt_profiles_switch_and_append_all() {
    use agent_hub_core::drivers::memory::{
        append_snippet_to_all_agents, list_global_prompt_statuses, switch_and_sync_all_agents,
        GlobalPromptProfile,
    };

    let (_g, tmp, hub) = temp_hub();
    let dir_a = tmp.path().join("mem-a");
    let dir_b = tmp.path().join("mem-b");
    fs::create_dir_all(&dir_a).unwrap();
    fs::create_dir_all(&dir_b).unwrap();

    for (id, d, fname) in [("p-a", &dir_a, "AGENTS.md"), ("p-b", &dir_b, "GEMINI.md")] {
        save_manifest(
            &hub,
            &AgentManifest {
                id: id.into(),
                display_name: id.into(),
                vendor: String::new(),
                description: String::new(),
                homepage: String::new(),
                detect: DetectRules {
                    dirs: vec![d.display().to_string()],
                    ..Default::default()
                },
                capabilities: AgentCapabilities {
                    memory: Some(MemoryCapability {
                        main_file: d.join(fname).display().to_string(),
                        rules_dir: d.join("rules").display().to_string(),
                    }),
                    ..Default::default()
                },
                is_custom: true,
            },
        )
        .unwrap();
    }

    save_memory(
        &hub,
        &MemoryStore {
            profiles: vec![
                GlobalPromptProfile {
                    id: "concise".into(),
                    name: "Concise".into(),
                    content: "Reply briefly.".into(),
                    updated_at: String::new(),
                },
                GlobalPromptProfile {
                    id: "detailed".into(),
                    name: "Detailed".into(),
                    content: "Explain thoroughly.".into(),
                    updated_at: String::new(),
                },
            ],
            active_profile_id: Some("concise".into()),
            ..Default::default()
        },
    )
    .unwrap();

    let r1 = switch_and_sync_all_agents(&hub, "detailed", MemoryPushMode::Merge).unwrap();
    assert_eq!(r1.applied, 2);
    assert!(fs::read_to_string(dir_a.join("AGENTS.md")).unwrap().contains("Explain thoroughly."));
    assert!(fs::read_to_string(dir_b.join("GEMINI.md")).unwrap().contains("Explain thoroughly."));

    let sts = list_global_prompt_statuses(&hub).unwrap();
    assert!(sts.iter().all(|s| s.status == "synced"));

    let r2 = append_snippet_to_all_agents(&hub, "Always run tests before done.").unwrap();
    assert_eq!(r2.applied, 2);
    assert!(fs::read_to_string(dir_a.join("AGENTS.md")).unwrap().contains("Always run tests before done."));
    assert!(fs::read_to_string(dir_b.join("GEMINI.md")).unwrap().contains("Always run tests before done."));
}

#[test]
fn skills_categories_crud_and_sync() {
    use agent_hub_core::drivers::skills::{
        add_skill_category, delete_skill_category, list_skill_categories, rename_skill_category,
        set_skill_category,
    };

    let (_g, tmp, hub) = temp_hub();
    let src_skill = tmp.path().join("cat-skill");
    fs::create_dir_all(&src_skill).unwrap();
    fs::write(
        src_skill.join("SKILL.md"),
        "---\nname: Cat Skill\ndescription: Categorized\n---\n# Cat\n",
    )
    .unwrap();

    adopt_skill(&hub, &src_skill, Some("demo-cat")).unwrap();
    assert_eq!(add_skill_category(&hub, "开发").unwrap(), vec!["开发"]);
    set_skill_category(&hub, "demo-cat", "开发").unwrap();
    let list = list_hub_skills(&hub).unwrap();
    assert_eq!(list[0].category, "开发");

    assert_eq!(rename_skill_category(&hub, "开发", "工程").unwrap(), vec!["工程"]);
    let list2 = list_hub_skills(&hub).unwrap();
    assert_eq!(list2[0].category, "工程");

    // Verify synced bundle includes state/shared_config.json with the category
    let bundle = collect_shared_bundle(&hub).unwrap();
    let shared_bytes = bundle.get("state/shared_config.json").expect("shared_config.json missing");
    assert!(std::str::from_utf8(shared_bytes).unwrap().contains("工程"));

    assert!(delete_skill_category(&hub, "工程").unwrap().is_empty());
    assert!(list_skill_categories(&hub).unwrap().is_empty());
    let list3 = list_hub_skills(&hub).unwrap();
    assert_eq!(list3.len(), 1);
    assert_eq!(list3[0].category, "");
}

#[test]
fn mcp_env_headers_distribution_and_enabled_toggle() {
    use agent_hub_core::drivers::mcp::{
        adopt_all_mcps, distribute_all_mcps, list_mcp_matrix, set_mcp_enabled,
    };

    let (_g, tmp, hub) = temp_hub();
    let dir_a = tmp.path().join("msec-a");
    let dir_b = tmp.path().join("msec-b");
    fs::create_dir_all(&dir_a).unwrap();
    fs::create_dir_all(&dir_b).unwrap();
    fs::write(
        dir_a.join("mcp.json"),
        serde_json::to_string_pretty(&json!({
            "mcpServers": {
                "svc": {
                    "command": "node",
                    "args": ["server.js"],
                    "env": {
                        "API_TOKEN": "tok-value-88",
                        "NODE_ENV": "production"
                    }
                },
                "remote": {
                    "url": "https://example.com/mcp",
                    "headers": {
                        "Authorization": "Bearer xyz-99"
                    }
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();
    fs::write(dir_b.join("mcp.json"), r#"{"mcpServers": {}}"#).unwrap();

    for (id, d) in [("ms-a", &dir_a), ("ms-b", &dir_b)] {
        save_manifest(
            &hub,
            &AgentManifest {
                id: id.into(),
                display_name: id.into(),
                vendor: String::new(),
                description: String::new(),
                homepage: String::new(),
                detect: DetectRules {
                    dirs: vec![d.display().to_string()],
                    ..Default::default()
                },
                capabilities: AgentCapabilities {
                    mcp: Some(McpCapability {
                        driver: "json-map".into(),
                        path: d.join("mcp.json").display().to_string(),
                        root_key: Some("mcpServers".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                is_custom: true,
            },
        )
        .unwrap();
    }

    assert_eq!(adopt_all_mcps(&hub).unwrap(), 2);

    // Matrix reports env & header field metadata directly
    let matrix = list_mcp_matrix(&hub).unwrap();
    let svc = matrix.iter().find(|r| r.entry.id == "svc").unwrap();
    assert!(svc.fields.iter().any(|f| f.key == "API_TOKEN" && f.kind == "env" && f.has_value));
    assert!(svc.fields.iter().any(|f| f.key == "NODE_ENV" && f.kind == "env" && f.has_value));

    // Distribution copies env & headers into agent B
    let dist = distribute_all_mcps(&hub).unwrap();
    assert!(dist.applied >= 2 && dist.errors.is_empty());
    let b_text = fs::read_to_string(dir_b.join("mcp.json")).unwrap();
    assert!(b_text.contains("tok-value-88"));
    assert!(b_text.contains("Bearer xyz-99"));

    // Pausing enabled skips distribution
    set_mcp_enabled(&hub, "svc", false).unwrap();
    let dist2 = distribute_all_mcps(&hub).unwrap();
    assert!(dist2.errors.is_empty());
}

#[test]
fn mcp_server_url_alias_roundtrip() {
    use agent_hub_core::drivers::mcp::{adopt_all_mcps, distribute_all_mcps, list_mcp_matrix};

    let (_g, tmp, hub) = temp_hub();
    let agy_dir = tmp.path().join("agy");
    let std_dir = tmp.path().join("std");
    fs::create_dir_all(&agy_dir).unwrap();
    fs::create_dir_all(&std_dir).unwrap();

    fs::write(
        agy_dir.join("mcp_config.json"),
        serde_json::to_string_pretty(&json!({
            "mcpServers": {
                "cinema4d": {
                    "serverUrl": "http://127.0.0.1:5556/mcp",
                    "headers": { "Authorization": "Bearer test-tok" }
                },
                "kling-official": {
                    "serverUrl": "https://klingai.com/mcp"
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();
    fs::write(std_dir.join("mcp.json"), r#"{"mcpServers": {}}"#).unwrap();

    for (id, d, file, url_key, omit_type) in [
        ("agy-test", &agy_dir, "mcp_config.json", Some("serverUrl".into()), true),
        ("std-test", &std_dir, "mcp.json", None, false),
    ] {
        save_manifest(
            &hub,
            &AgentManifest {
                id: id.into(),
                display_name: id.into(),
                vendor: String::new(),
                description: String::new(),
                homepage: String::new(),
                detect: DetectRules {
                    dirs: vec![d.display().to_string()],
                    ..Default::default()
                },
                capabilities: AgentCapabilities {
                    mcp: Some(McpCapability {
                        driver: "json-map".into(),
                        path: d.join(file).display().to_string(),
                        root_key: Some("mcpServers".into()),
                        url_key,
                        omit_type,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                is_custom: true,
            },
        )
        .unwrap();
    }

    assert_eq!(adopt_all_mcps(&hub).unwrap(), 2);
    let matrix = list_mcp_matrix(&hub).unwrap();
    let c4d = matrix.iter().find(|r| r.entry.id == "cinema4d").unwrap();
    let kling = matrix.iter().find(|r| r.entry.id == "kling-official").unwrap();
    assert_eq!(c4d.transport, "http");
    assert_eq!(c4d.summary, "http://127.0.0.1:5556/mcp");
    assert_eq!(kling.transport, "http");
    assert_eq!(kling.summary, "https://klingai.com/mcp");

    let dist = distribute_all_mcps(&hub).unwrap();
    assert!(dist.applied >= 2 && dist.errors.is_empty());

    let std_text = fs::read_to_string(std_dir.join("mcp.json")).unwrap();
    assert!(std_text.contains("\"url\": \"http://127.0.0.1:5556/mcp\""));
    assert!(std_text.contains("\"url\": \"https://klingai.com/mcp\""));

    let agy_text = fs::read_to_string(agy_dir.join("mcp_config.json")).unwrap();
    assert!(agy_text.contains("\"serverUrl\": \"http://127.0.0.1:5556/mcp\""));
    assert!(agy_text.contains("\"serverUrl\": \"https://klingai.com/mcp\""));
}

#[test]
fn sync_scope_toggles_filter_bundle_and_git() {
    use agent_hub_core::config::{save_sync_config, SyncConfig};

    let (_g, tmp, hub_a) = temp_hub();
    let hub_b = HubPaths::from_root(tmp.path().join(".agent-hub-b"));
    hub_b.ensure_dirs().unwrap();

    fs::create_dir_all(hub_a.skills_dir.join("s1")).unwrap();
    fs::write(hub_a.skills_dir.join("s1").join("SKILL.md"), "# S1\n").unwrap();
    fs::write(hub_a.mcp_file(), r#"{"servers":{}}"#).unwrap();

    assert!(!is_shared_path("state/device_local.json"));
    assert!(!is_shared_path("state/vault.bin"));
    assert!(!is_shared_path("state/sync_config.json"));
    assert!(is_shared_path("state/mcp.json"));
    assert!(is_shared_path("skills/my-skill/SKILL.md"));

    // Default scope enables everything
    let full = collect_shared_bundle(&hub_a).unwrap();
    assert!(full.contains_key("skills/s1/SKILL.md"));
    assert!(full.contains_key("state/mcp.json"));

    let bare = tmp.path().join("scope-remote.git");
    fs::create_dir_all(&bare).unwrap();
    assert!(Command::new("git")
        .args(["init", "--bare", "-b", "main"])
        .current_dir(&bare)
        .status()
        .unwrap()
        .success());

    let mut cfg = SyncConfig::default();
    cfg.scope.mcp = false;
    cfg.git = GitSyncConfig {
        repo_url: bare.display().to_string(),
        branch: "main".into(),
        remote_path: String::new(),
    };
    save_sync_config(&hub_a, &cfg).unwrap();
    save_sync_config(&hub_b, &cfg).unwrap();

    let scoped = collect_shared_bundle(&hub_a).unwrap();
    assert!(scoped.contains_key("skills/s1/SKILL.md"));
    assert!(!scoped.contains_key("state/mcp.json"));

    sync_bidirectional(&hub_a, &cfg.git).unwrap();
    pull_only(&hub_b, &cfg.git).unwrap();
    assert!(hub_b.skills_dir.join("s1").join("SKILL.md").is_file());
    assert!(!hub_b.mcp_file().is_file());
}

#[test]
fn subagents_import_install_uninstall_and_sync_scope() {
    use agent_hub_core::config::{save_sync_config, SyncConfig};
    use agent_hub_core::drivers::subagents::{
        import_subagents_from_dir, install_subagent_to_agent, list_subagents,
        uninstall_subagent_from_agent,
    };
    use agent_hub_core::registry::SubagentsCapability;

    let (_g, tmp, hub) = temp_hub();
    let src = tmp.path().join("sa-src");
    fs::create_dir_all(src.join("engineering")).unwrap();
    fs::create_dir_all(src.join("design")).unwrap();
    fs::write(
        src.join("engineering").join("sec-eng.md"),
        "---\nname: \"🔒 安全工程师\"\ndescription: \"应用安全专家\"\n---\n\n# Security\n",
    )
    .unwrap();
    fs::write(
        src.join("design").join("ui-pro.md"),
        "---\nname: \"UI 专家\"\ndescription: \"界面设计\"\n---\n\n# UI\n",
    )
    .unwrap();

    let (added, updated, unchanged) = import_subagents_from_dir(&hub, &src, "test").unwrap();
    assert_eq!((added, updated, unchanged), (2, 0, 0));

    let agent_dir = tmp.path().join("test-agent-home");
    let agents_out = agent_dir.join("agents");
    fs::create_dir_all(&agent_dir).unwrap();
    save_manifest(
        &hub,
        &AgentManifest {
            id: "sa-agent".into(),
            display_name: "SA Agent".into(),
            vendor: String::new(),
            description: String::new(),
            homepage: String::new(),
            detect: DetectRules {
                dirs: vec![agent_dir.display().to_string()],
                ..Default::default()
            },
            capabilities: AgentCapabilities {
                subagents: Some(SubagentsCapability {
                    dir: agents_out.display().to_string(),
                }),
                ..Default::default()
            },
            is_custom: true,
        },
    )
    .unwrap();

    let list = list_subagents(&hub).unwrap();
    assert_eq!(list.len(), 2);
    let sec = list.iter().find(|x| x.id == "sec-eng").unwrap();
    assert_eq!(sec.name, "安全工程师");
    assert_eq!(sec.category, "engineering");

    install_subagent_to_agent(&hub, "sec-eng", "sa-agent").unwrap();
    assert!(agents_out.join("sec-eng.md").is_file());
    let list2 = list_subagents(&hub).unwrap();
    let sec2 = list2.iter().find(|x| x.id == "sec-eng").unwrap();
    assert!(sec2.installed_agents.contains(&"sa-agent".to_string()));

    uninstall_subagent_from_agent(&hub, "sec-eng", "sa-agent").unwrap();
    assert!(!agents_out.join("sec-eng.md").is_file());

    // SyncScope toggle
    let full = collect_shared_bundle(&hub).unwrap();
    assert!(full.contains_key("subagents/engineering/sec-eng/agent.md"));
    let mut cfg = SyncConfig::default();
    cfg.scope.subagents = false;
    save_sync_config(&hub, &cfg).unwrap();
    let filtered = collect_shared_bundle(&hub).unwrap();
    assert!(!filtered.contains_key("subagents/engineering/sec-eng/agent.md"));
}

#[test]
fn device_local_proxy_presets_and_remote_hosts_roundtrip() {
    use agent_hub_core::config::{load_device_local, ProxySettings, RemoteHostEntry};

    let (_g, _tmp, hub) = temp_hub();
    let mut cfg = DeviceLocalConfig::default();
    assert_eq!(cfg.language, "zh");
    assert_eq!(cfg.theme_preset, "emerald");
    assert_eq!(cfg.proxy.mode, "system");
    assert_eq!(cfg.scan_depth, 5);
    assert!(!cfg.auto_start);
    assert!(cfg.close_to_tray);
    assert_eq!(cfg.update_source, "");
    assert!(cfg.auto_check_update);

    cfg.language = "en".into();
    cfg.theme_preset = "titanium".into();
    cfg.log_level = "error".into();
    cfg.scan_depth = 8;
    cfg.auto_start = true;
    cfg.close_to_tray = false;
    cfg.update_source = "owner/agent-hub".into();
    cfg.auto_check_update = false;
    cfg.proxy = ProxySettings {
        mode: "manual".into(),
        url: "http://127.0.0.1:7897".into(),
    };
    cfg.remote_hosts.push(RemoteHostEntry {
        id: "home-box".into(),
        name: "Home Server".into(),
        host: "192.168.1.20".into(),
        port: 2222,
        user: "admin".into(),
        key_path: String::new(),
        enabled: true,
    });
    save_device_local(&hub, &cfg).unwrap();

    let loaded = load_device_local(&hub).unwrap();
    assert_eq!(loaded.language, "en");
    assert_eq!(loaded.theme_preset, "titanium");
    assert_eq!(loaded.log_level, "error");
    assert_eq!(loaded.scan_depth, 8);
    assert_eq!(loaded.proxy.mode, "manual");
    assert_eq!(loaded.proxy.url, "http://127.0.0.1:7897");
    assert_eq!(loaded.remote_hosts.len(), 1);
    assert_eq!(loaded.remote_hosts[0].port, 2222);
    assert_eq!(loaded.update_source, "owner/agent-hub");
    assert!(!loaded.auto_check_update);
}

#[test]
fn updater_semver_github_release_and_manifest_parsing() {
    use agent_hub_core::updater::{
        effective_update_source, extract_sha256_from_text, is_newer_version,
        normalize_update_endpoint, parse_github_release_json, parse_manifest_json, parse_semver,
        UpdateEndpoint,
    };

    assert_eq!(effective_update_source(""), "Terrytan0707/Agent-Hub");
    assert_eq!(effective_update_source("custom/repo"), "custom/repo");

    assert_eq!(parse_semver("v0.2.4"), Some((0, 2, 4)));
    assert_eq!(parse_semver("1.3"), Some((1, 3, 0)));
    assert_eq!(parse_semver("2.0.0-beta.1"), Some((2, 0, 0)));
    assert!(is_newer_version("0.2.3", "v0.2.4"));
    assert!(!is_newer_version("0.2.4", "0.2.4"));
    assert!(!is_newer_version("0.2.4", "0.2.3"));

    assert_eq!(
        normalize_update_endpoint("alice/agent-hub").unwrap(),
        UpdateEndpoint::GitHubRepo {
            owner: "alice".into(),
            repo: "agent-hub".into(),
        }
    );
    assert_eq!(
        normalize_update_endpoint("https://github.com/alice/agent-hub.git").unwrap(),
        UpdateEndpoint::GitHubRepo {
            owner: "alice".into(),
            repo: "agent-hub".into(),
        }
    );
    assert_eq!(
        normalize_update_endpoint("https://example.com/updates/latest.json").unwrap(),
        UpdateEndpoint::ManifestUrl("https://example.com/updates/latest.json".into())
    );
    assert!(normalize_update_endpoint("   ").is_err());

    let fake_hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    assert_eq!(
        extract_sha256_from_text(&format!("SHA-256: `{fake_hash}`")).as_deref(),
        Some(fake_hash)
    );

    let gh = json!({
        "tag_name": "v0.3.0",
        "body": format!("New features\nSHA-256: {fake_hash}"),
        "published_at": "2026-12-26T00:00:00Z",
        "html_url": "https://github.com/alice/agent-hub/releases/tag/v0.3.0",
        "assets": [
            { "name": "notes.txt", "browser_download_url": "https://example.com/notes.txt", "size": 10 },
            { "name": "Agent-Hub-Setup-0.3.0.exe", "browser_download_url": "https://example.com/Agent-Hub-Setup-0.3.0.exe", "size": 4000000 }
        ]
    });
    let res = parse_github_release_json("0.2.4", "alice/agent-hub", &gh).unwrap();
    assert!(res.has_update);
    assert_eq!(res.latest_version, "0.3.0");
    assert_eq!(res.asset_name, "Agent-Hub-Setup-0.3.0.exe");
    assert_eq!(res.sha256.as_deref(), Some(fake_hash));

    let mf = json!({
        "version": "0.2.5",
        "notes": "Bug fixes",
        "url": "https://example.com/Agent-Hub-Setup-0.2.5.exe",
        "size": 12345,
        "sha256": fake_hash
    });
    let mres = parse_manifest_json("0.2.4", "https://example.com/latest.json", &mf).unwrap();
    assert!(mres.has_update);
    assert_eq!(mres.latest_version, "0.2.5");
    assert_eq!(mres.asset_name, "Agent-Hub-Setup-0.2.5.exe");
}
