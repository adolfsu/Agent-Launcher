use super::*;
use serde_json::{json, Value};
use tauri::Manager;
use windows_sys::Win32::System::StationsAndDesktops::*;

#[tauri::command]
pub fn workspace_active(app: tauri::AppHandle) -> bool {
    let Some(w) = app.get_webview_window("main") else {
        return false;
    };
    if !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(true) {
        return false;
    }
    unsafe {
        let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if desktop.is_null() {
            return false;
        }
        CloseDesktop(desktop);
        true
    }
}

static WRITE: Mutex<()> = Mutex::new(());

fn valid_settings(v: &Value) -> bool {
    let ui = &v["ui"];
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    let groups_ok = ui.get("groups").is_none_or(|value| {
        value.as_array().is_some_and(|groups| {
            groups.iter().all(|group| {
                let (Some(id), Some(name)) = (group["id"].as_str(), group["name"].as_str()) else {
                    return false;
                };
                !id.is_empty()
                    && ids.insert(id)
                    && !name.trim().is_empty()
                    && name.chars().count() <= 32
                    && names.insert(name.trim().to_lowercase())
            })
        })
    });
    (ui.is_null() || ui.is_object())
        && groups_ok
        && ["auto", "background", "allSoftware", "byGroup"]
            .iter()
            .all(|k| ui.get(k).is_none_or(Value::is_boolean))
        && ui
            .get("hidden")
            .is_none_or(|v| v.as_array().is_some_and(|a| a.iter().all(Value::is_string)))
        && ui
            .get("split")
            .is_none_or(|v| v.as_array().is_some_and(|a| a.iter().all(Value::is_string)))
        && ["categories", "renamed", "merged"].iter().all(|k| {
            ui.get(k).is_none_or(|v| {
                v.as_object()
                    .is_some_and(|o| o.values().all(Value::is_string))
            })
        })
        && ui.get("groupByItem").is_none_or(|v| {
            v.as_object().is_some_and(|o| {
                o.values()
                    .all(|id| id.as_str().is_some_and(|s| ids.contains(s)))
            })
        })
}

fn settings() -> Result<Value, String> {
    let path = data("workspace.json");
    if !path.try_exists().map_err(|e| e.to_string())? {
        return Ok(json!({"version":1}));
    }
    let bytes = fs::read(&path).map_err(|e| e.to_string())?;
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(v) if v["version"] == 1 && valid_settings(&v) => Ok(v),
        Ok(v) if v["version"].is_number() && v["version"] != 1 => {
            Err("工作区设置来自其他版本，只读模式".into())
        }
        _ => {
            fs::rename(
                &path,
                path.with_extension(format!("{}.bak", uuid::Uuid::new_v4())),
            )
            .map_err(|e| e.to_string())?;
            Ok(json!({"version":1,"warning":"设置损坏，已备份并恢复默认值"}))
        }
    }
}
#[tauri::command]
pub fn preferences() -> Result<Value, String> {
    let _guard = WRITE.lock().unwrap();
    let v = settings()?;
    Ok(json!({"ui":v["ui"],"warning":v["warning"]}))
}
#[tauri::command]
pub fn save_preferences(ui: Value) -> Result<(), String> {
    let _guard = WRITE.lock().unwrap();
    let mut v = settings()?;
    let Value::Object(patch) = ui else {
        return Err("工作区设置无效".into());
    };
    // Preserve unrelated settings saved by earlier versions.
    if let Some(current) = v["ui"].as_object_mut() {
        current.extend(patch);
    } else {
        v["ui"] = Value::Object(patch);
    }
    if !valid_settings(&v) {
        return Err("工作区设置无效".into());
    }
    v["warning"] = Value::Null;
    save(&data("workspace.json"), &v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_preferences_and_software_groups_are_compatible() {
        let mut v = json!({"version":1, "ui":{"hidden":["x"], "categories":{"x":"办公"}, "cards":["memory"]}});
        assert!(valid_settings(&v));
        v["ui"]["groups"] = json!([{"id":"g1","name":"常用"}]);
        v["ui"]["groupByItem"] = json!({"x":"g1","agent-y":"g1"});
        assert!(valid_settings(&v));
        v["ui"]["groupByItem"]["x"] = json!("missing");
        assert!(!valid_settings(&v));
        v["ui"]["groupByItem"] = json!({});
        for bad in [
            json!({"id":"g1","name":"其他"}),
            json!({"id":"g2","name":" 常用 "}),
            json!({"id":"g3","name":" "}),
        ] {
            v["ui"]["groups"] = json!([{"id":"g1","name":"常用"}, bad]);
            assert!(!valid_settings(&v));
        }
    }
}
