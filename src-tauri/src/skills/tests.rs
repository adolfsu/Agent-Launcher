use super::{
    injector::{inject_all_in, inject_in, publish_install, unlink_in},
    models::{SkillAgentTarget, SkillItem, SkillMountStatus},
    paths::{Layout, Target},
    scanner::{parse_skill_md, scan_in},
};
use std::{
    collections::HashSet,
    fs,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use tempfile::{tempdir, TempDir};

fn fixture() -> (TempDir, Layout) {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("用户 & 100%");
    let appdata = dir.path().join("Roaming");
    fs::create_dir(&profile).unwrap();
    fs::create_dir(&appdata).unwrap();
    (dir, Layout::new(&profile, &appdata).unwrap())
}

fn skill(root: &Path, id: &str, md: &str) -> PathBuf {
    let dir = root.join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("SKILL.md"), md).unwrap();
    dir
}

fn target<'a>(layout: &'a Layout, id: &str) -> &'a Target {
    layout.targets.iter().find(|t| t.id == id).unwrap()
}

fn mount<'a>(item: &'a SkillItem, id: &str) -> &'a SkillAgentTarget {
    item.targets
        .iter()
        .find(|t| t.agent_signature_id == id)
        .unwrap()
}

#[test]
fn frontmatter_reads_yaml_quotes_lists_bom_and_multiline_descriptions() {
    let dir = tempdir().unwrap();
    let source = skill(dir.path(), "folder", "\u{feff}---\r\nname: '日历: #1'\r\ndescription: >-\r\n  first line\r\n  next line\r\ntags: [\"a,b\", 'two words'] # list\r\n---\r\nname: body\r\n");
    let (name, description, tags) = parse_skill_md(&source).unwrap();
    assert_eq!(name, "日历: #1");
    assert_eq!(description, "first line next line");
    assert_eq!(tags, ["a,b", "two words"]);
    fs::write(
        source.join("SKILL.md"),
        "---\ndescription: |\n  x\n  ---\n  y\ntags:\n  - A\n  - B\n---\n",
    )
    .unwrap();
    let (name, description, tags) = parse_skill_md(&source).unwrap();
    assert_eq!(name, "folder");
    assert_eq!(description, "x\n---\ny");
    assert_eq!(tags, ["A", "B"]);
}

#[test]
fn missing_or_malformed_headers_fall_back_and_body_fields_are_ignored() {
    let dir = tempdir().unwrap();
    for md in [
        "# text\n---\nname: body\n---",
        "---\nname: incomplete",
        "---\ntags: [broken\n---",
        "---\n- a sequence\n---",
    ] {
        let source = skill(dir.path(), "fallback", md);
        assert_eq!(
            parse_skill_md(&source),
            Some(("fallback".into(), String::new(), vec![]))
        );
    }
    let source = skill(
        dir.path(),
        "fallback",
        "---\nname: 42\ntags: [null, 'ok']\ndescription: preserved\n---",
    );
    assert_eq!(
        parse_skill_md(&source),
        Some(("fallback".into(), "preserved".into(), vec!["ok".into()]))
    );
    assert!(parse_skill_md(dir.path()).is_none());
}

#[test]
fn scan_merges_all_roots_prefers_global_and_includes_agent_only_skills() {
    let (_tmp, layout) = fixture();
    let global = skill(&layout.central[0], "Shared", "---\nname: primary\n---");
    skill(&layout.central[1], "shared", "---\nname: shadowed\n---");
    skill(&layout.central[1], "reserved", "local library");
    let cursor = target(&layout, "cursor");
    skill(&cursor.dir, "SHARED", "independent");
    let native = skill(&cursor.dir, "native", "native");
    fs::create_dir(cursor.dir.join("not-a-skill")).unwrap();
    let items = scan_in(&layout, &HashSet::from(["cursor".into()])).unwrap();
    assert_eq!(
        items.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
        ["native", "reserved", "Shared"]
    );
    let shared = &items[2];
    assert_eq!(shared.targets.len(), 6);
    assert!(shared.is_central && shared.name == "primary");
    assert_eq!(
        Path::new(&shared.path),
        dunce::canonicalize(global).unwrap()
    );
    assert_eq!(
        mount(shared, "cursor").mount_status,
        SkillMountStatus::Copied
    );
    assert!(mount(shared, "cursor").is_agent_detected);
    assert_eq!(
        mount(shared, "claude-code").mount_status,
        SkillMountStatus::NotInstalled
    );
    assert!(!mount(shared, "claude-code").is_agent_detected);
    assert!(!target(&layout, "claude-code").dir.exists());
    assert!(!items[0].is_central);
    assert_eq!(layout.find_skill("native", false).unwrap(), native);
    assert!(inject_in(&layout, "native", &["cursor".into()]).is_err());
    assert!(!unlink_in(&layout, "native", &["cursor".into()]).unwrap()[0].success);
    assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), b"native");
}

#[test]
fn ntfs_junction_round_trip_preserves_live_source_and_deduplicates_codex_aliases() {
    let (_tmp, layout) = fixture();
    let id = "中文 & 50%";
    let source = skill(&layout.central[0], id, "before");
    let ids = [
        "codex".into(),
        "codex-cli".into(),
        "codex-desktop".into(),
        "unknown".into(),
    ];
    let results = inject_in(&layout, id, &ids).unwrap();
    assert_eq!(results.len(), 2);
    assert!(results[0].success && !results[1].success, "{results:?}");
    let dest = target(&layout, "codex-cli").dir.join(id);
    assert!(junction::exists(&dest).unwrap());
    fs::write(source.join("SKILL.md"), "after").unwrap();
    assert_eq!(fs::read(dest.join("SKILL.md")).unwrap(), b"after");
    let item = &scan_in(&layout, &HashSet::new()).unwrap()[0];
    assert_eq!(
        mount(item, "codex-cli").mount_status,
        SkillMountStatus::LinkedJunction
    );
    assert_eq!(
        serde_json::to_value(mount(item, "codex-cli")).unwrap()["mount_status"],
        "linked"
    );
    assert!(inject_in(&layout, id, &ids).unwrap()[0].success);
    for _ in 0..2 {
        let result = unlink_in(&layout, id, &ids).unwrap();
        assert!(result[0].success, "{result:?}");
        assert!(fs::symlink_metadata(&dest).is_err());
        assert_eq!(fs::read(source.join("SKILL.md")).unwrap(), b"after");
    }
}

#[test]
fn broken_library_junction_can_be_unlinked_but_foreign_junction_is_preserved() {
    let (tmp, layout) = fixture();
    let id = "editor";
    let source = skill(&layout.central[1], id, "source");
    let agent = ["claude-code".into()];
    assert!(inject_in(&layout, id, &agent).unwrap()[0].success);
    fs::rename(&source, source.with_file_name("moved")).unwrap();
    let dest = target(&layout, "claude-code").dir.join(id);
    assert!(fs::symlink_metadata(&dest).is_ok() && !dest.exists());
    let result = unlink_in(&layout, id, &agent).unwrap();
    assert!(result[0].success, "{result:?}");
    let foreign = skill(tmp.path(), "other", "keep");
    junction::create(&foreign, &dest).unwrap();
    skill(&layout.central[1], id, "source");
    assert!(!inject_in(&layout, id, &agent).unwrap()[0].success);
    assert!(!unlink_in(&layout, id, &agent).unwrap()[0].success);
    assert!(junction::exists(&dest).unwrap());
    assert_eq!(fs::read(foreign.join("SKILL.md")).unwrap(), b"keep");
}

#[test]
fn managed_copy_unlinks_nested_junctions_and_can_retry_after_a_sharing_violation() {
    let (_tmp, layout) = fixture();
    let id = "copy";
    let source = skill(&layout.central[1], id, "original");
    fs::create_dir_all(source.join(r"scripts\empty")).unwrap();
    fs::write(source.join(r"scripts\example"), b"bytes\0\xff").unwrap();
    let cursor = target(&layout, "cursor");
    let ids = [cursor.id.into()];
    fs::create_dir_all(&cursor.dir).unwrap();
    publish_install(&source, cursor, id, false).unwrap();
    let dest = cursor.dir.join(id);
    assert_eq!(
        fs::read(dest.join(r"scripts\example")).unwrap(),
        b"bytes\0\xff"
    );
    assert!(dest.join(r"scripts\empty").is_dir());
    assert!(inject_in(&layout, id, &ids).unwrap()[0].success);
    let item = &scan_in(&layout, &HashSet::new()).unwrap()[0];
    assert_eq!(mount(item, "cursor").mount_status, SkillMountStatus::Copied);
    fs::create_dir_all(&layout.central[0]).unwrap();
    let library_reference = layout.central[0].join(id);
    junction::create(&dest, &library_reference).unwrap();
    assert!(!unlink_in(&layout, id, &ids).unwrap()[0].success);
    fs::remove_dir(library_reference).unwrap();
    fs::write(dest.join("SKILL.md"), "changed copy").unwrap();
    junction::create(&source, dest.join(r"scripts\nested-link")).unwrap();
    junction::create(&source, dest.join("top-link")).unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(dest.join("SKILL.md"))
        .unwrap();
    assert!(!unlink_in(&layout, id, &ids).unwrap()[0].success);
    drop(held);
    let result = unlink_in(&layout, id, &ids).unwrap();
    assert!(result[0].success && !dest.exists(), "{result:?}");
    assert_eq!(fs::read(source.join("SKILL.md")).unwrap(), b"original");
    assert_eq!(
        fs::read(source.join(r"scripts\example")).unwrap(),
        b"bytes\0\xff"
    );
}

#[test]
fn a_receipt_copied_into_a_native_skill_does_not_authorize_deletion() {
    let (tmp, layout) = fixture();
    let source = skill(&layout.central[1], "editor", "central");
    let agent = target(&layout, "cursor");
    fs::create_dir_all(&agent.dir).unwrap();
    publish_install(&source, agent, "editor", false).unwrap();
    let saved = tmp.path().join("old-install");
    fs::rename(agent.dir.join("editor"), &saved).unwrap();
    let native = skill(&agent.dir, "editor", "personal");
    for entry in fs::read_dir(&saved).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name() != "SKILL.md" {
            fs::copy(entry.path(), native.join(entry.file_name())).unwrap();
        }
    }
    let ids = [agent.id.into()];
    assert!(!inject_in(&layout, "editor", &ids).unwrap()[0].success);
    assert!(!unlink_in(&layout, "editor", &ids).unwrap()[0].success);
    assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), b"personal");
}

#[test]
fn copy_errors_and_name_collisions_never_publish_partial_installations() {
    let (tmp, layout) = fixture();
    let id = "package";
    let source = skill(&layout.central[0], id, "central");
    let outside = skill(tmp.path(), "outside", "keep");
    junction::create(&outside, source.join("references")).unwrap();
    let agent = target(&layout, "windsurf");
    fs::create_dir_all(&agent.dir).unwrap();
    assert!(publish_install(&source, agent, id, false).is_err());
    assert_eq!(fs::read_dir(&agent.dir).unwrap().count(), 0);
    fs::remove_dir(source.join("references")).unwrap();
    let native = skill(&agent.dir, id, "personal");
    assert!(publish_install(&source, agent, id, false).is_err());
    assert!(!inject_in(&layout, id, &[agent.id.into()]).unwrap()[0].success);
    assert!(!unlink_in(&layout, id, &[agent.id.into()]).unwrap()[0].success);
    assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), b"personal");
    assert_eq!(fs::read(outside.join("SKILL.md")).unwrap(), b"keep");
    assert_eq!(fs::read_dir(&agent.dir).unwrap().count(), 1);
}

#[test]
fn traversal_reserved_names_and_redirected_target_parents_are_rejected() {
    let (tmp, layout) = fixture();
    let ids = ["claude-code".into()];
    for id in [
        "",
        ".",
        "..",
        r"..\a",
        "a/b",
        r"C:\a",
        r"\\server\skills",
        "x:stream",
        "a.",
        "a ",
        "nul.txt",
        "COM¹.log",
        "a\0b",
    ] {
        assert!(inject_in(&layout, id, &ids).is_err(), "{id:?}");
        assert!(unlink_in(&layout, id, &ids).is_err(), "{id:?}");
    }
    let source = skill(&layout.central[0], "safe", "source");
    let parent = target(&layout, "claude-code").dir.parent().unwrap();
    junction::create(layout.central[0].parent().unwrap(), parent).unwrap();
    assert!(!inject_in(&layout, "safe", &ids).unwrap()[0].success);
    assert!(!unlink_in(&layout, "safe", &ids).unwrap()[0].success);
    assert_eq!(fs::read(source.join("SKILL.md")).unwrap(), b"source");
    let outside = skill(tmp.path(), "other", "outside");
    junction::create(&outside, layout.central[0].join("escape")).unwrap();
    assert!(inject_in(&layout, "escape", &ids).is_err());
}

#[test]
fn bulk_uses_only_central_skills_and_detected_targets_and_reports_each_conflict() {
    let (_tmp, layout) = fixture();
    skill(&layout.central[0], "one", "1");
    skill(&layout.central[1], "two", "2");
    let cli = target(&layout, "antigravity-cli");
    let desktop = target(&layout, "antigravity-desktop");
    skill(&cli.dir, "two", "personal");
    skill(&cli.dir, "native", "native");
    let detected = HashSet::from([cli.id.into(), "cursor".into()]);
    let results = inject_all_in(&layout, &detected).unwrap();
    assert_eq!(results.len(), 4);
    let conflicts: Vec<_> = results.iter().filter(|r| !r.success).collect();
    assert_eq!(conflicts.len(), 1, "{results:?}");
    assert_eq!(
        (&*conflicts[0].agent_signature_id, &*conflicts[0].skill_id),
        (cli.id, "two")
    );
    assert!(!desktop.dir.exists());
    assert!(!target(&layout, "cursor").dir.join("native").exists());
}

#[test]
fn roaming_library_on_a_different_drive_uses_a_copy() {
    // The build and user temp directories may be on different volumes on Windows.
    let profile = tempdir().unwrap();
    let binary = std::env::current_exe().unwrap();
    let roaming = tempfile::tempdir_in(binary.parent().unwrap()).unwrap();
    let layout = Layout::new(profile.path(), roaming.path()).unwrap();
    let source = skill(&layout.central[1], "roaming", "original");
    let agent = target(&layout, "cursor");
    let ids = [agent.id.into()];
    let result = inject_in(&layout, "roaming", &ids).unwrap();
    assert!(result[0].success, "{result:?}");
    if source.components().next() != agent.dir.components().next() {
        let dest = agent.dir.join("roaming");
        assert!(!fs::symlink_metadata(&dest).unwrap().is_symlink());
        fs::write(dest.join("SKILL.md"), "modified").unwrap();
        assert_eq!(fs::read(source.join("SKILL.md")).unwrap(), b"original");
    }
    assert!(unlink_in(&layout, "roaming", &ids).unwrap()[0].success);
    assert_eq!(fs::read(source.join("SKILL.md")).unwrap(), b"original");
}

#[test]
fn long_mount_paths_survive_scanning_and_unlink_after_the_source_moves() {
    let (_tmp, layout) = fixture();
    let id = "工具".repeat(110);
    let source = skill(&layout.central[0], &id, "long path");
    let ids = ["antigravity-desktop".into()];
    let result = inject_in(&layout, &id, &ids).unwrap();
    assert!(result[0].success, "{result:?}");
    let items = scan_in(&layout, &HashSet::new()).unwrap();
    let mounted = mount(&items[0], &ids[0]);
    assert_eq!(mounted.mount_status, SkillMountStatus::LinkedJunction);
    assert_eq!(fs::canonicalize(&mounted.target_dir).unwrap(), source);
    fs::rename(&source, source.with_file_name("moved")).unwrap();
    let result = unlink_in(&layout, &id, &ids).unwrap();
    assert!(result[0].success, "{result:?}");
    assert!(fs::symlink_metadata(&mounted.target_dir).is_err());
}
