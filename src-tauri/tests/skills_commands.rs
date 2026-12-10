use app_lib::{skill_commands::*, skills::models::SkillMountStatus};
use std::{env, fs};

// This integration-test executable owns its environment and never writes to the real profile.
#[test]
fn commands_detect_an_agent_before_its_skills_directory_exists() {
    let fixture = tempfile::tempdir().unwrap();
    let profile = fixture.path().join("profile");
    let roaming = fixture.path().join("roaming");
    let config = roaming.join(r"AgentLauncher\config.json");
    let programs = fixture.path().join("custom-installations");
    let source = profile.join(r".agents\skills\example");
    fs::create_dir_all(programs.join("Cursor")).unwrap();
    fs::write(programs.join(r"Cursor\cursor.exe"), b"discovery fixture").unwrap();
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    let stored =
        serde_json::json!({"agents": [], "scan_dirs": [programs], "recent_dirs": []}).to_string();
    fs::write(&config, &stored).unwrap();
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("SKILL.md"), "---\nname: example\n---").unwrap();
    env::set_var("USERPROFILE", &profile);
    env::set_var("APPDATA", &roaming);
    for name in ["DSH_HOME", "WORKBUDDY_CONFIG_DIR", "CODEBUDDY_CONFIG_DIR"] {
        env::remove_var(name);
    }

    tauri::async_runtime::block_on(async {
        let items = cmd_scan_skills().await.unwrap();
        assert_eq!(items.len(), 1);
        let cursor = items[0]
            .targets
            .iter()
            .find(|t| t.agent_signature_id == "cursor")
            .unwrap();
        assert!(cursor.is_agent_detected);
        assert_eq!(cursor.mount_status, SkillMountStatus::NotInstalled);
        assert!(!profile.join(".cursor").exists());
        let results = cmd_inject_all_skills().await.unwrap();
        assert!(
            results
                .iter()
                .any(|r| r.agent_signature_id == "cursor" && r.success),
            "{results:?}"
        );
        let ids = vec!["cursor".into()];
        assert!(
            cmd_inject_skill("example".into(), ids.clone())
                .await
                .unwrap()[0]
                .success
        );
        assert!(cmd_unlink_skill("example".into(), ids).await.unwrap()[0].success);
        assert!(cmd_open_skill_folder(r"..\outside".into(), None)
            .await
            .is_err());
    });
    assert!(source.join("SKILL.md").is_file());
    assert_eq!(fs::read_to_string(config).unwrap(), stored);
}
