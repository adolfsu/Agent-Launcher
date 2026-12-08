use crate::models::{AgentFolder, LauncherConfig};
use serde::Deserialize;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum FolderAction {
    Create {
        name: String,
    },
    Rename {
        folder_id: String,
        name: String,
    },
    Dissolve {
        folder_id: String,
    },
    Move {
        agent_id: String,
        // Only an explicit null detaches an agent. An omitted target is an invalid command.
        #[serde(deserialize_with = "Option::deserialize")]
        folder_id: Option<String>,
    },
    Merge {
        target_id: String,
        dragged_id: String,
        name: String,
    },
    Organize,
}

fn new_folder(name: &str, agent_ids: Vec<String>) -> Result<AgentFolder, String> {
    Ok(AgentFolder {
        id: Uuid::new_v4().to_string(),
        name: folder_name(name)?,
        agent_ids,
    })
}

fn folder_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("文件夹名称不能为空".into());
    }
    Ok(name.to_owned())
}

pub(crate) fn apply(cfg: &mut LauncherConfig, action: FolderAction) -> Result<(), String> {
    let require_agent = |id: &str| {
        cfg.agents
            .iter()
            .any(|a| a.id == id)
            .then_some(())
            .ok_or("软件已被移除")
    };
    let index = |id: &str| {
        cfg.folders
            .iter()
            .position(|f| f.id == id)
            .ok_or("文件夹已不存在")
    };
    match action {
        FolderAction::Create { name } => cfg.folders.push(new_folder(&name, vec![])?),
        FolderAction::Rename { folder_id, name } => {
            let i = index(&folder_id)?;
            cfg.folders[i].name = folder_name(&name)?;
        }
        FolderAction::Dissolve { folder_id } => {
            let i = index(&folder_id)?;
            cfg.folders.remove(i);
        }
        FolderAction::Move {
            agent_id,
            folder_id,
        } => {
            require_agent(&agent_id)?;
            let dest = folder_id.as_deref().map(index).transpose()?;
            for f in &mut cfg.folders {
                f.agent_ids.retain(|id| id != &agent_id);
            }
            if let Some(i) = dest {
                cfg.folders[i].agent_ids.push(agent_id);
            }
        }
        FolderAction::Merge {
            target_id,
            dragged_id,
            name,
        } => {
            require_agent(&target_id)?;
            require_agent(&dragged_id)?;
            if target_id == dragged_id {
                return Err("不能将软件与自身合并".into());
            }
            let new = new_folder(&name, vec![target_id, dragged_id])?;
            for f in &mut cfg.folders {
                f.agent_ids.retain(|id| !new.agent_ids.contains(id));
            }
            cfg.folders.push(new);
        }
        FolderAction::Organize => {
            use crate::models::AgentKind::*;
            use std::collections::HashSet;

            let grouped: HashSet<&str> = cfg
                .folders
                .iter()
                .flat_map(|f| f.agent_ids.iter().map(String::as_str))
                .collect();
            let has_ungrouped = cfg
                .agents
                .iter()
                .any(|a| !grouped.contains(a.id.as_str()));
            if !has_ungrouped {
                return Err(if cfg.folders.is_empty() {
                    "暂无可整理的软件".into()
                } else {
                    "所有软件均已归入文件夹，未覆盖现有分组".into()
                });
            }

            let mut additions: Vec<(&str, Vec<String>)> = Vec::new();
            for (kind, name) in [
                (Desktop, "桌面端应用"),
                (Cli, "CLI 命令行"),
                (Router, "中转 / 路由"),
                (Service, "本地服务"),
                (Vpn, "VPN / 代理"),
                (Custom, "自定义软件"),
            ] {
                let ids: Vec<_> = cfg
                    .agents
                    .iter()
                    .filter(|a| a.kind == kind && !grouped.contains(a.id.as_str()))
                    .map(|a| a.id.clone())
                    .collect();
                if !ids.is_empty() {
                    additions.push((name, ids));
                }
            }

            for (name, ids) in additions {
                if let Some(existing) = cfg.folders.iter_mut().find(|f| f.name == name) {
                    existing.agent_ids.extend(ids);
                } else {
                    cfg.folders.push(new_folder(name, ids)?);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn config() -> LauncherConfig {
        let mut cfg = LauncherConfig::default();
        for id in ["A", "B", "C"] {
            cfg.agents.push(serde_json::from_value(json!({
                "id": id, "name": id, "signature_id": null, "kind": "desktop", "launch_mode": "executable",
                "executable_path": "test.exe", "args": "", "working_dir": null, "process_names": [],
                "description": "", "tags": [], "pinned": false, "is_auto_detected": false
            })).unwrap());
        }
        cfg
    }

    fn run(cfg: &mut LauncherConfig, command: Value) -> Result<(), String> {
        apply(
            cfg,
            serde_json::from_value(command).map_err(|e| e.to_string())?,
        )
    }

    #[test]
    fn commands_compose_without_client_snapshots_and_preserve_unrelated_changes() {
        let mut cfg = config();
        run(&mut cfg, json!({"type":"create","name":" tools "})).unwrap();
        let folder = cfg.folders[0].id.clone();
        for id in ["A", "B"] {
            run(
                &mut cfg,
                json!({"type":"move","folder_id":folder,"agent_id":id}),
            )
            .unwrap();
        }
        assert_eq!(cfg.folders[0].agent_ids, ["A", "B"]);
        run(
            &mut cfg,
            json!({"type":"rename","folder_id":folder,"name":"work"}),
        )
        .unwrap();
        run(
            &mut cfg,
            json!({"type":"merge","target_id":"C","dragged_id":"B","name":"pair"}),
        )
        .unwrap();
        assert_eq!(cfg.folders[0].name, "work");
        assert_eq!(cfg.folders[0].agent_ids, ["A"]);
        assert_eq!(cfg.folders[1].agent_ids, ["C", "B"]);
        run(
            &mut cfg,
            json!({"type":"move","folder_id":null,"agent_id":"A"}),
        )
        .unwrap();
        run(&mut cfg, json!({"type":"dissolve","folder_id":folder})).unwrap();
        assert_eq!(cfg.folders.len(), 1);
        assert_eq!(cfg.agents.len(), 3);
    }

    #[test]
    fn stale_targets_and_organize_never_destroy_existing_groups() {
        let mut cfg = config();
        run(&mut cfg, json!({"type":"organize"})).unwrap();
        assert_eq!(cfg.folders[0].agent_ids, ["A", "B", "C"]);
        let original = cfg.folders.clone();
        for action in [
            json!({"type":"organize"}),
            json!({"type":"move","agent_id":"A","folder_id":"gone"}),
            json!({"type":"move","agent_id":"A"}),
            json!({"type":"move","agent_id":"A","folderId":null}),
            json!({"type":"merge","target_id":"A","dragged_id":"gone","name":"new"}),
            json!({"type":"merge","target_id":"A","dragged_id":"A","name":"new"}),
            json!({"type":"rename","folder_id":cfg.folders[0].id,"name":"  "}),
        ] {
            assert!(run(&mut cfg, action).is_err());
            assert_eq!(cfg.folders, original);
        }
    }

    #[test]
    fn organize_incrementally_groups_only_ungrouped_agents() {
        let mut cfg = config();
        // Put A into a custom folder, B into default desktop folder, leave C ungrouped, add a router agent D
        cfg.agents.push(
            serde_json::from_value(json!({
                "id": "D", "name": "D", "signature_id": null, "kind": "router", "launch_mode": "executable",
                "executable_path": "router.exe", "args": "", "working_dir": null, "process_names": [],
                "description": "", "tags": [], "pinned": false, "is_auto_detected": false
            }))
            .unwrap(),
        );
        cfg.folders = vec![
            AgentFolder {
                id: "custom-1".into(),
                name: "我的常用".into(),
                agent_ids: vec!["A".into()],
            },
            AgentFolder {
                id: "desk-1".into(),
                name: "桌面端应用".into(),
                agent_ids: vec!["B".into()],
            },
        ];

        run(&mut cfg, json!({"type":"organize"})).unwrap();

        // Custom folder untouched, C appended to existing 桌面端应用, D placed into new 中转 / 路由
        assert_eq!(cfg.folders.len(), 3);
        assert_eq!(cfg.folders[0].name, "我的常用");
        assert_eq!(cfg.folders[0].agent_ids, ["A"]);
        assert_eq!(cfg.folders[1].name, "桌面端应用");
        assert_eq!(cfg.folders[1].agent_ids, ["B", "C"]);
        assert_eq!(cfg.folders[2].name, "中转 / 路由");
        assert_eq!(cfg.folders[2].agent_ids, ["D"]);

        // Calling organize again now that all agents are grouped fails without changing folders
        let snapshot = cfg.folders.clone();
        assert!(run(&mut cfg, json!({"type":"organize"})).is_err());
        assert_eq!(cfg.folders, snapshot);
    }
}
