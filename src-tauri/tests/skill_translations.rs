use app_lib::skill_commands::{cmd_import_skill_translations, cmd_scan_skill_library};
use serde_json::{json, Value};
use std::{env, fs, path::Path};

fn write_skill(root: &Path, id: &str, description: &str) {
    let dir = root.join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!(
            "---\nname: {id}\ndescription: {}\n---\nBody",
            json!(description)
        ),
    )
    .unwrap();
}

async fn scan() -> Vec<Value> {
    let library = cmd_scan_skill_library().await.unwrap();
    assert!(library.translation_error.is_none());
    library
        .skills
        .into_iter()
        .map(|item| serde_json::to_value(item).unwrap())
        .collect()
}

// This test executable has its own environment. Exercise the same commands and JSON as the UI.
#[test]
fn translate_six_skills_in_batches_and_reuse_saved_revisions() {
    let tmp = tempfile::tempdir().unwrap();
    let profile = tmp.path().join("profile");
    let roaming = tmp.path().join("roaming");
    let root = profile.join(r".codex\skills\.system");
    let cache = roaming.join(r"AgentLauncher\skill-translations.json");
    fs::create_dir_all(&roaming).unwrap();
    env::set_var("USERPROFILE", &profile);
    env::set_var("APPDATA", &roaming);
    for name in ["DSH_HOME", "WORKBUDDY_CONFIG_DIR", "CODEBUDDY_CONFIG_DIR"] {
        env::remove_var(name);
    }
    for n in 0..6 {
        write_skill(
            &root,
            &format!("skill-{n}"),
            &format!("Read document {n}.\nPreserve the layout."),
        );
    }
    write_skill(&root, "original-zh", "用 Codex 生成 PDF 文档。");
    write_skill(&root, "empty", "");
    let manifest = root.join(r"skill-0\SKILL.md");
    let original_md = fs::read(&manifest).unwrap();

    tauri::async_runtime::block_on(async {
        let items = scan().await;
        assert_eq!(
            items
                .iter()
                .filter(|s| s["translation_status"] == "original")
                .count(),
            2
        );
        let mut rows: Vec<_> = items.iter().filter(|s| s["translation_status"] == "pending").map(|s| {
            json!({"id": s["id"], "description": s["description"], "description_zh": "读取文档并保留版式。"})
        }).collect();
        assert_eq!(rows.len(), 6);
        assert!(cmd_import_skill_translations("invalid".into())
            .await
            .is_err());
        assert!(
            cmd_import_skill_translations(json!({"version": 2, "skills": rows}).to_string())
                .await
                .is_err()
        );
        assert!(!cache.exists());

        rows[0]["id"] = json!("SKILL-0");
        rows[0]["description"] = json!(rows[0]["description"]
            .as_str()
            .unwrap()
            .replace('\n', "\r\n"));
        let mut first = rows[..4].to_vec();
        first.reverse();
        first.push(rows[0].clone());
        first.push(json!({"id": "unknown", "description": "x", "description_zh": "译文"}));
        first.push(Value::Null);
        rows[5]["description_zh"] = json!("");
        first.extend_from_slice(&rows[4..]);
        write_skill(
            &root,
            "skill-4",
            "The source changed while the batch was away.",
        );
        let payload = format!(
            "翻译结果如下\n```json\n{}\n```",
            json!({"version": 1, "skills": first})
        );
        let result = cmd_import_skill_translations(payload.clone())
            .await
            .unwrap();
        assert_eq!(
            (
                result.imported,
                result.already_translated,
                result.issues.len()
            ),
            (4, 1, 4)
        );
        assert!(result.issues.iter().any(|s| s.contains("skill-4")));
        assert!(result.issues.iter().any(|s| s.contains("skill-5")));
        let first_save = fs::read(&cache).unwrap();
        let repeat = cmd_import_skill_translations(payload).await.unwrap();
        assert_eq!((repeat.imported, repeat.already_translated), (0, 5));
        assert_eq!(fs::read(&cache).unwrap(), first_save);
        let items = scan().await;
        assert_eq!(
            items
                .iter()
                .filter(|s| s["translation_status"] == "pending")
                .count(),
            2
        );
        assert_eq!(
            items
                .iter()
                .filter(|s| s["description_zh"] == "读取文档并保留版式。")
                .count(),
            4
        );
        assert_eq!(fs::read(&manifest).unwrap(), original_md);

        write_skill(&root, "skill-0", "Export the document.");
        let updated = scan()
            .await
            .into_iter()
            .find(|s| s["id"] == "skill-0")
            .unwrap();
        assert_eq!(updated["translation_status"], "outdated");
        assert!(updated.get("description_zh").is_none());
        let revision = json!({"id": "skill-0", "description": updated["description"], "description_zh": "导出文档。"});
        assert_eq!(
            cmd_import_skill_translations(json!({"version": 1, "skills": [revision]}).to_string())
                .await
                .unwrap()
                .imported,
            1
        );
        fs::write(&manifest, &original_md).unwrap();
        let restored = scan()
            .await
            .into_iter()
            .find(|s| s["id"] == "skill-0")
            .unwrap();
        assert_eq!(restored["description_zh"], "读取文档并保留版式。");

        fs::write(&cache, "{broken").unwrap();
        let library = cmd_scan_skill_library().await.unwrap();
        assert_eq!(library.skills.len(), 8);
        assert!(library.translation_error.is_some());
        assert!(
            cmd_import_skill_translations(json!({"version": 1, "skills": rows}).to_string())
                .await
                .is_err()
        );
        assert_eq!(fs::read(&cache).unwrap(), b"{broken");
    });
}
