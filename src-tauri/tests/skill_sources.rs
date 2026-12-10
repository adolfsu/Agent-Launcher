use app_lib::skill_commands::{
    cmd_import_skill_translations, cmd_open_skill_folder, cmd_scan_skill_library,
};
use serde_json::{json, Value};
use std::{env, fs, path::Path};

fn manifest(dir: &Path, name: &str, description: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {description}\n---"),
    )
    .unwrap();
}

async fn scan() -> Vec<Value> {
    let library = cmd_scan_skill_library().await.unwrap();
    assert!(library.translation_error.is_none());
    library
        .skills
        .into_iter()
        .map(|skill| serde_json::to_value(skill).unwrap())
        .collect()
}

#[test]
fn relocated_homes_installed_plugins_and_same_id_translations() {
    let tmp = tempfile::tempdir().unwrap();
    let profile = tmp.path().join("profile");
    let roaming = tmp.path().join("roaming");
    let work = tmp.path().join("workbuddy data");
    let dsh = tmp.path().join("harness data");
    fs::create_dir_all(&roaming).unwrap();
    manifest(
        &profile.join(r".codex\skills\.system\shared"),
        "shared",
        "Create images.",
    );
    manifest(&work.join(r"skills\shared"), "shared", "Edit documents.");
    manifest(&dsh.join(r"skills\shared"), "shared", "Edit documents.");
    manifest(
        &profile.join(r".workbuddy-ai\skills\intl"),
        "intl",
        "International edition.",
    );
    manifest(
        &profile.join(r".dsh\skills\unused"),
        "unused",
        "Inactive default home.",
    );
    let linked = profile.join("redirected-workbuddy");
    junction::create(&work, &linked).unwrap();
    let cache = work.join(r"plugins\cache\official\writer\1.0");
    manifest(&cache, "write-report", "Write a report.");
    manifest(&cache.join(r"skills\charts"), "charts", "Plot charts.");
    manifest(
        &work.join(r"plugins\marketplaces\shop\uninstalled"),
        "uninstalled",
        "Marketplace entry.",
    );
    fs::write(
        work.join(r"plugins\installed_plugins.json"),
        json!({"version": 2, "plugins": {
            "writer@official": [{"scope": "user", "installPath": cache}]
        }})
        .to_string(),
    )
    .unwrap();
    env::set_var("USERPROFILE", &profile);
    env::set_var("APPDATA", &roaming);
    env::set_var("WORKBUDDY_CONFIG_DIR", &linked);
    env::set_var("DSH_HOME", &dsh);
    env::remove_var("CODEBUDDY_CONFIG_DIR");

    tauri::async_runtime::block_on(async {
        let items = scan().await;
        assert_eq!(items.len(), 5);
        assert!(items
            .iter()
            .any(|s| s["id"] == "write-report" && s["sources"][0]["agent_name"] == "WorkBuddy"));
        assert!(items.iter().any(|s| s["id"] == "charts"));
        assert!(items
            .iter()
            .any(|s| s["id"] == "intl" && s["sources"][0]["agent_name"] == "WorkBuddy AI"));
        let documents = items
            .iter()
            .find(|s| s["description"] == "Edit documents.")
            .unwrap();
        let origins = documents["sources"].as_array().unwrap();
        assert_eq!(origins.len(), 2);
        assert!(origins
            .iter()
            .any(|o| o["agent_name"] == "DeepSeek Harness"));
        assert!(origins.iter().any(|o| o["agent_name"] == "WorkBuddy"));
        assert!(cmd_open_skill_folder(
            "shared".into(),
            Some(roaming.to_string_lossy().into_owned())
        )
        .await
        .is_err());

        let translate = |description: &str, zh: &str| {
            json!({"version": 1, "skills": [
                {"id": "shared", "description": description, "description_zh": zh}
            ]})
            .to_string()
        };
        assert_eq!(
            cmd_import_skill_translations(translate("Create images.", "创建图片。"))
                .await
                .unwrap()
                .imported,
            1
        );
        let items = scan().await;
        assert!(
            items
                .iter()
                .any(|s| s["description"] == "Edit documents."
                    && s["translation_status"] == "pending")
        );
        assert_eq!(
            cmd_import_skill_translations(translate("Edit documents.", "编辑文档。"))
                .await
                .unwrap()
                .imported,
            1
        );
        let items = scan().await;
        assert!(items
            .iter()
            .any(|s| s["description"] == "Create images." && s["description_zh"] == "创建图片。"));
        assert!(items
            .iter()
            .any(|s| s["description"] == "Edit documents." && s["description_zh"] == "编辑文档。"));
    });
}
