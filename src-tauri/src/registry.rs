use crate::models::{AgentKind, LaunchMode};

pub(crate) const CLAUDE_DESKTOP_APPX: &str = r"shell:AppsFolder\Claude_pzs8sxrjxfjjc!Claude";
pub(crate) const CODEX_DESKTOP_APPX: &str = r"shell:AppsFolder\OpenAI.Codex_2p2nqsd0c76g0!App";

// Callers already lowercase executable paths for Windows comparisons.
pub(crate) fn is_claude_desktop_image(lower_path: &str) -> bool {
    let mut parts = lower_path.rsplit(['\\', '/']);
    if parts.next() != Some("claude.exe") {
        return false;
    }
    let parent = parts.next().unwrap_or_default();
    let install_dir = parts.next().unwrap_or_default();
    if parent == "anthropicclaude"
        || ((parent.starts_with("app-") || parent == "app") && install_dir == "anthropicclaude")
    {
        return true;
    }
    parent == "app"
        && install_dir.starts_with("claude_")
        && install_dir.ends_with("__pzs8sxrjxfjjc")
        && parts.next() == Some("windowsapps")
}

pub struct AgentSignature {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: AgentKind,
    pub launch_mode: LaunchMode,
    pub exe_names: &'static [&'static str],
    pub cli_cmds: &'static [&'static str],
    pub appx_id: Option<&'static str>,
    pub path_hint: Option<&'static str>,
    pub process_names: &'static [&'static str],
    pub description: &'static str,
    pub tags: &'static [&'static str],
}

pub(crate) fn target_changed(
    old: &crate::models::AgentEntry,
    new: &crate::models::AgentEntry,
) -> bool {
    old.launch_mode != new.launch_mode
        || crate::process::normalized_executable(&old.executable_path)
            != crate::process::normalized_executable(&new.executable_path)
}

pub(crate) fn clear_identity(agent: &mut crate::models::AgentEntry, inherited_names: &[String]) {
    if agent.process_names == inherited_names {
        agent.process_names.clear();
    }
    agent.signature_id = None;
    agent.is_auto_detected = false;
}

// Older versions kept the discovered identity after a user changed the target.
pub(crate) fn repair_identity(agent: &mut crate::models::AgentEntry) {
    let Some(sig) = builtin_signatures()
        .into_iter()
        .find(|sig| Some(sig.id) == agent.signature_id.as_deref())
    else {
        return;
    };
    let path = std::path::Path::new(&agent.executable_path);
    let supported = match agent.launch_mode {
        LaunchMode::Appx => sig
            .appx_id
            .is_some_and(|id| agent.executable_path.eq_ignore_ascii_case(id)),
        _ => {
            agent.launch_mode == sig.launch_mode
                && (sig
                    .exe_names
                    .iter()
                    .any(|n| path.file_name().is_some_and(|v| v.eq_ignore_ascii_case(n)))
                    || sig
                        .cli_cmds
                        .iter()
                        .any(|n| path.file_stem().is_some_and(|v| v.eq_ignore_ascii_case(n))))
        }
    };
    if !supported {
        clear_identity(
            agent,
            &sig.process_names
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>(),
        );
    }
}

pub fn builtin_signatures() -> Vec<AgentSignature> {
    vec![
        AgentSignature {
            id: "cc-switch",
            name: "CC Switch",
            kind: AgentKind::Router,
            launch_mode: LaunchMode::Executable,
            exe_names: &["cc-switch.exe", "ccswitch.exe", "cc switch.exe"],
            cli_cmds: &[],
            appx_id: None,
            path_hint: None,
            process_names: &["cc-switch.exe", "ccswitch.exe", "cc switch.exe"],
            description: "AI 工具供应商切换与本地代理",
            tags: &["Router"],
        },
        AgentSignature {
            id: "magpie",
            name: "Magpie",
            kind: AgentKind::Router,
            launch_mode: LaunchMode::Executable,
            exe_names: &[
                "magpie.exe",
                "magpie-windows-amd64.exe",
                "magpie-windows-arm64.exe",
            ],
            cli_cmds: &[],
            appx_id: None,
            path_hint: None,
            process_names: &[
                "magpie.exe",
                "magpie-windows-amd64.exe",
                "magpie-windows-arm64.exe",
            ],
            description: "多供应商 AI 请求中转与路由",
            tags: &["Router"],
        },
        AgentSignature {
            id: "antigravity-desktop",
            name: "Antigravity",
            kind: AgentKind::Desktop,
            launch_mode: LaunchMode::Executable,
            exe_names: &["antigravity.exe"],
            cli_cmds: &[],
            appx_id: None,
            path_hint: Some("antigravity"),
            process_names: &["Antigravity.exe"],
            description: "Google Antigravity 桌面端 AI IDE",
            tags: &["IDE", "Desktop"],
        },
        AgentSignature {
            id: "antigravity-cli",
            name: "Antigravity CLI (agy)",
            kind: AgentKind::Cli,
            launch_mode: LaunchMode::CliTerminal,
            exe_names: &["agy.exe"],
            cli_cmds: &["agy"],
            appx_id: None,
            path_hint: Some("antigravity cli"),
            process_names: &["agy.exe"],
            description: "Antigravity 命令行 Agent (agy)",
            tags: &["CLI", "Coding"],
        },
        AgentSignature {
            id: "claude-desktop",
            name: "Claude Desktop",
            kind: AgentKind::Desktop,
            launch_mode: LaunchMode::Executable,
            exe_names: &["claude.exe"],
            cli_cmds: &[],
            appx_id: Some(CLAUDE_DESKTOP_APPX),
            path_hint: Some("anthropicclaude"),
            process_names: &["claude.exe"],
            description: "Anthropic Claude 官方桌面客户端",
            tags: &["Desktop", "Chat"],
        },
        AgentSignature {
            id: "claude-code",
            name: "Claude Code CLI",
            kind: AgentKind::Cli,
            launch_mode: LaunchMode::CliTerminal,
            exe_names: &["claude.exe"],
            cli_cmds: &["claude"],
            appx_id: None,
            path_hint: Some("claude code"),
            process_names: &["claude.exe"],
            description: "Anthropic Claude Code 终端编程 Agent",
            tags: &["CLI", "Coding"],
        },
        AgentSignature {
            id: "codex-desktop",
            name: "Codex (OpenAI)",
            kind: AgentKind::Desktop,
            launch_mode: LaunchMode::Appx,
            exe_names: &[],
            cli_cmds: &[],
            appx_id: Some(CODEX_DESKTOP_APPX),
            path_hint: Some("openai.codex"),
            process_names: &["ChatGPT.exe"],
            description: "OpenAI Codex 桌面应用",
            tags: &["Desktop", "Coding"],
        },
        AgentSignature {
            id: "codex-cli",
            name: "Codex CLI",
            kind: AgentKind::Cli,
            launch_mode: LaunchMode::CliTerminal,
            exe_names: &["codex.exe"],
            cli_cmds: &["codex"],
            appx_id: None,
            path_hint: None,
            process_names: &["codex.exe"],
            description: "OpenAI Codex 命令行编程 Agent",
            tags: &["CLI", "Coding"],
        },
        AgentSignature {
            id: "workbuddy",
            name: "WorkBuddy",
            kind: AgentKind::Desktop,
            launch_mode: LaunchMode::Executable,
            exe_names: &["workbuddy.exe"],
            cli_cmds: &[],
            appx_id: None,
            path_hint: Some("workbuddy"),
            process_names: &["WorkBuddy.exe"],
            description: "WorkBuddy 桌面端 AI 助手",
            tags: &["Desktop", "Assistant"],
        },
        AgentSignature {
            id: "deepseek-harness",
            name: "DeepSeek Harness",
            kind: AgentKind::Desktop,
            launch_mode: LaunchMode::Executable,
            exe_names: &["deepseek harness.exe"],
            cli_cmds: &[],
            appx_id: None,
            path_hint: Some("deepseek"),
            process_names: &["DeepSeek Harness.exe"],
            description: "DeepSeek Harness 桌面端 Agent",
            tags: &["Desktop", "Agent"],
        },
        AgentSignature {
            id: "cursor",
            name: "Cursor",
            kind: AgentKind::Desktop,
            launch_mode: LaunchMode::Executable,
            exe_names: &["cursor.exe"],
            cli_cmds: &[],
            appx_id: None,
            path_hint: Some("cursor"),
            process_names: &["Cursor.exe"],
            description: "Cursor AI 代码编辑器",
            tags: &["IDE", "Desktop"],
        },
        AgentSignature {
            id: "windsurf",
            name: "Windsurf",
            kind: AgentKind::Desktop,
            launch_mode: LaunchMode::Executable,
            exe_names: &["windsurf.exe"],
            cli_cmds: &[],
            appx_id: None,
            path_hint: Some("windsurf"),
            process_names: &["Windsurf.exe"],
            description: "Windsurf AI IDE",
            tags: &["IDE", "Desktop"],
        },
        AgentSignature {
            id: "doubao",
            name: "豆包",
            kind: AgentKind::Desktop,
            launch_mode: LaunchMode::Executable,
            exe_names: &["doubao.exe"],
            cli_cmds: &[],
            appx_id: None,
            path_hint: None,
            process_names: &["Doubao.exe"],
            description: "豆包桌面 AI 助手",
            tags: &["Desktop", "Chat", "Doubao"],
        },
        AgentSignature {
            id: "trae",
            name: "Trae",
            kind: AgentKind::Desktop,
            launch_mode: LaunchMode::Executable,
            exe_names: &["trae.exe"],
            cli_cmds: &[],
            appx_id: None,
            path_hint: Some("trae"),
            process_names: &["Trae.exe"],
            description: "Trae AI IDE",
            tags: &["IDE", "Desktop"],
        },
        AgentSignature {
            id: "trae-cn",
            name: "TRAE CN",
            kind: AgentKind::Desktop,
            launch_mode: LaunchMode::Executable,
            exe_names: &["trae cn.exe"],
            cli_cmds: &[],
            appx_id: None,
            path_hint: None,
            process_names: &["Trae CN.exe"],
            description: "TRAE 国内版 AI 代码编辑器",
            tags: &["IDE", "Desktop"],
        },
        AgentSignature {
            id: "kiro",
            name: "Kiro",
            kind: AgentKind::Desktop,
            launch_mode: LaunchMode::Executable,
            exe_names: &["kiro.exe"],
            cli_cmds: &[],
            appx_id: None,
            path_hint: Some("kiro"),
            process_names: &["Kiro.exe"],
            description: "Kiro AI IDE",
            tags: &["IDE", "Desktop"],
        },
        AgentSignature {
            id: "cherry-studio",
            name: "Cherry Studio",
            kind: AgentKind::Desktop,
            launch_mode: LaunchMode::Executable,
            exe_names: &["cherry studio.exe", "cherrystudio.exe"],
            cli_cmds: &[],
            appx_id: None,
            path_hint: Some("cherry"),
            process_names: &["Cherry Studio.exe", "CherryStudio.exe"],
            description: "Cherry Studio 多模型桌面客户端",
            tags: &["Desktop", "Chat"],
        },
        AgentSignature {
            id: "lm-studio",
            name: "LM Studio",
            kind: AgentKind::Desktop,
            launch_mode: LaunchMode::Executable,
            exe_names: &["lm studio.exe"],
            cli_cmds: &[],
            appx_id: None,
            path_hint: Some("lm studio"),
            process_names: &["LM Studio.exe"],
            description: "LM Studio 本地大模型桌面端",
            tags: &["Desktop", "Local LLM"],
        },
        AgentSignature {
            id: "anythingllm",
            name: "AnythingLLM",
            kind: AgentKind::Desktop,
            launch_mode: LaunchMode::Executable,
            exe_names: &["anythingllm.exe"],
            cli_cmds: &[],
            appx_id: None,
            path_hint: Some("anythingllm"),
            process_names: &["AnythingLLM.exe"],
            description: "AnythingLLM 本地知识库 Agent",
            tags: &["Desktop", "RAG"],
        },
        AgentSignature {
            id: "ollama",
            name: "Ollama",
            kind: AgentKind::Service,
            launch_mode: LaunchMode::Executable,
            exe_names: &["ollama app.exe", "ollama.exe"],
            cli_cmds: &["ollama"],
            appx_id: None,
            path_hint: Some("ollama"),
            process_names: &["ollama app.exe", "ollama.exe"],
            description: "Ollama 本地大模型推理服务",
            tags: &["Service", "Local LLM"],
        },
        AgentSignature {
            id: "openclaw",
            name: "OpenClaw",
            kind: AgentKind::Service,
            launch_mode: LaunchMode::CliTerminal,
            exe_names: &["openclaw.exe"],
            cli_cmds: &["openclaw"],
            appx_id: None,
            path_hint: Some("openclaw"),
            process_names: &["openclaw.exe"],
            description: "OpenClaw 本地自动化 Agent",
            tags: &["Service", "Agent"],
        },
        AgentSignature {
            id: "gemini-cli",
            name: "Gemini CLI",
            kind: AgentKind::Cli,
            launch_mode: LaunchMode::CliTerminal,
            exe_names: &["gemini.exe"],
            cli_cmds: &["gemini"],
            appx_id: None,
            path_hint: None,
            process_names: &["gemini.exe"],
            description: "Google Gemini CLI 终端 Agent",
            tags: &["CLI", "Coding"],
        },
        AgentSignature {
            id: "opencode-desktop",
            name: "OpenCode",
            kind: AgentKind::Desktop,
            launch_mode: LaunchMode::Executable,
            exe_names: &["opencode-desktop.exe"],
            cli_cmds: &[],
            appx_id: None,
            path_hint: None,
            process_names: &["opencode-desktop.exe"],
            description: "OpenCode 桌面编程 Agent",
            tags: &["Desktop", "Coding"],
        },
        AgentSignature {
            id: "opencode-cli",
            name: "OpenCode CLI",
            kind: AgentKind::Cli,
            launch_mode: LaunchMode::CliTerminal,
            exe_names: &["opencode.exe"],
            cli_cmds: &["opencode"],
            appx_id: None,
            path_hint: None,
            process_names: &["opencode.exe"],
            description: "OpenCode 开源终端编程 Agent",
            tags: &["CLI", "Coding"],
        },
        AgentSignature {
            id: "aider-cli",
            name: "Aider",
            kind: AgentKind::Cli,
            launch_mode: LaunchMode::CliTerminal,
            exe_names: &["aider.exe"],
            cli_cmds: &["aider"],
            appx_id: None,
            path_hint: None,
            process_names: &["aider.exe"],
            description: "Aider 终端结对编程 Agent",
            tags: &["CLI", "Coding"],
        },
        AgentSignature {
            id: "qwen-cli",
            name: "Qwen Code",
            kind: AgentKind::Cli,
            launch_mode: LaunchMode::CliTerminal,
            exe_names: &["qwen.exe"],
            cli_cmds: &["qwen"],
            appx_id: None,
            path_hint: None,
            process_names: &["qwen.exe"],
            description: "Qwen Code 终端编程 Agent",
            tags: &["CLI", "Coding"],
        },
        AgentSignature {
            id: "clash-verge",
            name: "Clash Verge",
            kind: AgentKind::Vpn,
            launch_mode: LaunchMode::Executable,
            exe_names: &["clash-verge.exe", "Clash Verge.exe"],
            cli_cmds: &[],
            appx_id: None,
            path_hint: None,
            process_names: &["clash-verge.exe", "Clash Verge.exe"],
            description: "Clash Verge Rev 代理客户端（支持系统代理与模式联动）",
            tags: &["VPN", "Proxy"],
        },
    ]
}
