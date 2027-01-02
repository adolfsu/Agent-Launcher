import { useWorkspace } from './hooks/useWorkspace';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  AlertTriangle,
  Bot,
  FolderPlus,
  Folders,
  LayoutGrid,
  Search,
  Wand2,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ActiveQueuePanel } from './components/ActiveQueuePanel';
import { AddEditModal } from './components/AddEditModal';
import { CliLaunchModal } from './components/CliLaunchModal';
import { CommandPalette } from './components/CommandPalette';
import { DockBar } from './components/DockBar';
import { FocusStage } from './components/FocusStage';
import { FolderModal } from './components/FolderModal';
import { FolderTile } from './components/FolderTile';
import { ScanModal } from './components/ScanModal';
import { SettingsModal } from './components/SettingsModal';
import { SpatialTile } from './components/SpatialTile';
import { TitleBar } from './components/TitleBar';
import { UpdateModal } from './components/UpdateModal';
import { WorkspaceView } from './components/WorkspaceView';
import type { SoftwareItem, WorkspacePage } from './types/workspace';
import { useLauncherUpdates } from './hooks/useLauncherUpdates';
import type {
  AgentEntry,
  AgentFolder,
  AgentKind,
  AgentOverview,
  AgentStatus,
  SystemMemory,
  FolderAction,
  LauncherConfig,
  ProxyConfig,
  ProxyStatus,
  ScanReport,
} from './types/agent';
import { resolveNativeIcon } from './utils/agentVisuals';
import { createFolderCoordinator, latestConfig } from './utils/folderController';
import { createProxyController } from './utils/proxyController';
import {
  APP_THEMES,
  applyAmbientSpeed,
  applyWindowTheme,
  getNextTheme,
  readStoredAmbientSpeed,
  readStoredTheme,
  type AppTheme,
} from './utils/theme';
import {
  formatStopIdleSkipDetail,
  planStopIdleAgents,
  resolvePrimaryAction,
  resolveSecondaryAction,
} from './utils/windowActions';

type FilterTab = 'all' | 'desktop' | 'cli' | 'service' | 'router' | 'vpn';

const filterTabs: { id: FilterTab; label: string }[] = [
  { id: 'all', label: '全部' },
  { id: 'desktop', label: '桌面端' },
  { id: 'cli', label: 'CLI' },
  { id: 'service', label: '服务' },
  { id: 'router', label: '中转 / 路由' },
  { id: 'vpn', label: 'VPN / 代理' },
];

const KIND_FOLDER_LABELS: Record<AgentKind, string> = {
  desktop: '桌面端应用',
  cli: 'CLI 命令行',
  router: '中转 / 路由',
  service: '本地服务',
  vpn: 'VPN / 代理',
  custom: '自定义软件',
};

const scanSystem = () => invoke<ScanReport>('scan_system_report');

export function App() {
  const [config, setConfig] = useState<LauncherConfig>({
    revision: -1,
    auto_check_update: true,
    audio_relay: { enabled: false, warn_before_limit: true },
    skipped_version: null,
    agents: [],
    scan_dirs: [],
    recent_dirs: [],
    toggle_shortcut: 'Alt+Shift+A',
    hide_shortcut: 'Ctrl+Alt+H',
    folders: [],
    proxy_config: {
      vpn_agent_id: null,
      proxy_server: '127.0.0.1:7897',
      mihomo_api_url: null,
      has_mihomo_secret: false,
    },
    stop_all_whitelist: [],
  });
  const [statuses, setStatuses] = useState<Record<string, AgentStatus>>({});
  const [proxyStatus, setProxyStatus] = useState<ProxyStatus | null>(null);
  const [proxyReadFailed, setProxyReadFailed] = useState(false);
  const [proxyBusy, setProxyBusy] = useState(false);
  const [icons, setIcons] = useState<Record<string, string>>({});
  const [theme, setTheme] = useState<AppTheme>(() => readStoredTheme());
  const [ambientSpeed, setAmbientSpeed] = useState<number>(() => readStoredAmbientSpeed());
  const [search, setSearch] = useState('');
  const [page, setPage] = useState<WorkspacePage>('agents');
  const [showCommandPalette, setShowCommandPalette] = useState(false);
  const [tab, setTab] = useState<FilterTab>('all');
  const [folderView, setFolderView] = useState<boolean>(() => {
    try {
      return localStorage.getItem('agent-launcher.folder-view') !== 'false';
    } catch {
      return true;
    }
  });
  const searchInputRef = useRef<HTMLInputElement>(null);
  const [busyIds, setBusyIds] = useState<Record<string, boolean>>({});
  const [hidingAll, setHidingAll] = useState(false);
  const [stoppingAll, setStoppingAll] = useState(false);
  const [toast, setToast] = useState<{ msg: string; error?: boolean } | null>(null);

  const [scanRequest, setScanRequest] = useState<{ target?: SoftwareItem } | null>(null);
  const [showSettings, setShowSettings] = useState(false);
  const [configReady, setConfigReady] = useState(false);
  const [configWarning, setConfigWarning] = useState<string | null>(null);
  const [shortcutWarning, setShortcutWarning] = useState<string | null>(null);

  const [editingAgent, setEditingAgent] = useState<AgentEntry | null | undefined>(undefined);
  const [cliTarget, setCliTarget] = useState<{ agent: AgentEntry; admin: boolean } | null>(null);
  const [openFolderId, setOpenFolderId] = useState<string | null>(null);
  const [creatingFolder, setCreatingFolder] = useState(false);
  const [creatingFolderBusy, setCreatingFolderBusy] = useState(false);
  const [newFolderName, setNewFolderName] = useState('');
  const folderCoordinatorRef = useRef(createFolderCoordinator());
  const proxyControllerRef = useRef(createProxyController());
  const pinPendingRef = useRef<Set<string>>(new Set());
  const whitelistPendingRef = useRef<Set<string>>(new Set());

  const showNotice = useCallback((msg: string, error = false) => {
    setToast({ msg, error });
    setTimeout(() => {
      setToast((prev) => (prev?.msg === msg ? null : prev));
    }, 3000);
  }, []);

  const workspace = useWorkspace(showNotice);
  const [systemMemory, setSystemMemory] = useState<SystemMemory | null>(null);
  const previousFocus = useRef<HTMLElement | null>(null);
  const openPalette = () => {
    previousFocus.current = document.activeElement as HTMLElement | null;
    setShowCommandPalette(true);
  };
  const monitorAgents = workspace.active && page === 'agents';
  const statusSequence = useRef(0);
  const [statusFailed, setStatusFailed] = useState(false);
  const refreshStatuses = useCallback(async () => {
    const seq = ++statusSequence.current;
    try {
      const { rows, memory } = await invoke<AgentOverview>('get_statuses');
      const map: Record<string, AgentStatus> = {};
      rows.forEach((s) => {
        map[s.id] = s;
      });
      if (seq !== statusSequence.current) return;
      setStatuses(map);
      setSystemMemory(memory);
      setStatusFailed(false);
    } catch {
      if (seq === statusSequence.current) {
        setStatusFailed(true);
        setSystemMemory(null);
      }
    }
  }, []);

  const runFullConfigMutation = useCallback(
    async (fn: () => Promise<LauncherConfig>) => {
      const cfg = await fn();
      setConfig((prev) => latestConfig(prev, cfg));
      return cfg;
    }, [],
  );
  const updates = useLauncherUpdates(
    config,
    configReady && workspace.ready && workspace.prefs.background,
    runFullConfigMutation,
  );
  useEffect(() => {
    if (configReady) void invoke('confirm_launcher_ready').catch((e) => showNotice(String(e), true));
  }, [configReady, showNotice]);

  useEffect(() => {
    if (!configReady || !workspace.active || showSettings) return;
    let disposed = false;
    const refresh = () => {
      void invoke<string | null>('shortcut_warning')
        .then((value) => { if (!disposed) setShortcutWarning(value); })
        .catch(() => {});
    };
    refresh();
    return () => { disposed = true; };
  }, [configReady, workspace.active, showSettings]);

  const refreshProxyStatus = useCallback(async (periodic = false) => {
    await proxyControllerRef.current.poll(
      () => invoke<ProxyStatus>('get_proxy_status', { periodic }),
      (status) => { setProxyStatus(status); setProxyReadFailed(false); },
      () => { setProxyStatus(null); setProxyReadFailed(true); },
      !periodic,
    );
  }, []);

  const loadConfig = useCallback(async () => {
    try {
      await runFullConfigMutation(
        () => invoke<LauncherConfig>('get_config'),
      );
      setConfigReady(true);
      void invoke<string | null>('get_config_warning')
        .then(setConfigWarning)
        .catch(() => {});
      await refreshProxyStatus();
    } catch (e) {
      showNotice(`加载配置失败: ${String(e)}`, true);
    }
  }, [refreshProxyStatus, runFullConfigMutation, showNotice]);

  useEffect(() => {
    void Promise.resolve().then(loadConfig);
  }, [loadConfig]);

  useEffect(() => {
    void applyWindowTheme(theme);
  }, [theme]);

  useEffect(() => {
    applyAmbientSpeed(ambientSpeed);
  }, [ambientSpeed]);

  const handleCycleTheme = useCallback(() => {
    setTheme((prev) => {
      const next = getNextTheme(prev);
      const meta = APP_THEMES.find((t) => t.id === next);
      if (meta) {
        showNotice(`已切换至「${meta.label}」主题`);
      }
      return next;
    });
  }, [showNotice]);

  const agentIconSignature = useMemo(
    () => config.agents.map((a) => `${a.id}:${a.executable_path}:${a.launch_mode}`).join('|'),
    [config.agents],
  );

  useEffect(() => {
    if (!configReady) return;
    let cancelled = false;
    void invoke<Record<string, string>>('get_agent_icons')
      .then((map) => {
        if (!cancelled) setIcons(map);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [configReady, agentIconSignature]);

  useEffect(() => {
    const unlisten = listen<string>('window-action-error', ({ payload }) => showNotice(payload, true));
    const relay = listen<string>('audio-relay-notice', ({ payload }) => showNotice(payload));
    return () => {
      void relay.then((remove) => remove()).catch(() => {});
      void unlisten.then((remove) => remove()).catch(() => {});
    };
  }, [showNotice]);

  useEffect(() => {
    if (!monitorAgents || !configReady) return;
    // A slow poll must be allowed to finish before the next tick supersedes it.
    let polling = false;
    let disposed = false;
    const poll = () => {
      if (polling || disposed) return;
      polling = true;
      void invoke<boolean>('workspace_active')
        .then((ok) => ok && !disposed ? refreshStatuses() : undefined)
        .catch(() => {})
        .finally(() => { polling = false; });
    };
    poll();
    const timer = setInterval(poll, 2000);
    return () => {
      disposed = true;
      clearInterval(timer);
    };
  }, [refreshStatuses, monitorAgents, configReady]);

  useEffect(() => {
    if (!monitorAgents) return;
    let disposed = false;
    let polling = false;
    const timer = setInterval(() => {
      if (polling) return;
      polling = true;
      void invoke<boolean>('workspace_active')
        .then((ok) => ok && !disposed ? refreshProxyStatus(true) : undefined)
        .catch(() => {})
        .finally(() => { polling = false; });
    }, 5000);
    return () => {
      disposed = true;
      clearInterval(timer);
    };
  }, [refreshProxyStatus, monitorAgents]);

  const anyModalOpen =
    scanRequest !== null ||
    showSettings ||
    editingAgent !== undefined ||
    cliTarget !== null ||
    openFolderId !== null ||
    creatingFolder ||
    showCommandPalette ||
    (updates.promptOpen && Boolean(updates.available));

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (anyModalOpen || document.querySelector('dialog[open]') || e.isComposing || e.keyCode === 229) return;
      const target = e.target as HTMLElement | null;
      const inEditable =
        target instanceof HTMLInputElement ||
        target instanceof HTMLTextAreaElement ||
        target?.isContentEditable;

      if (!inEditable && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        openPalette();
      } else if (!inEditable && e.key === '/' && !e.ctrlKey && !e.metaKey && !e.altKey) {
        e.preventDefault();
        searchInputRef.current?.focus();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [anyModalOpen]);

  const toggleFolderView = () => {
    setFolderView((prev) => {
      const next = !prev;
      try {
        localStorage.setItem('agent-launcher.folder-view', String(next));
      } catch {
        // ignore storage errors
      }
      return next;
    });
  };

  const setAgentBusy = (id: string, val: boolean) => {
    setBusyIds((prev) => ({ ...prev, [id]: val }));
  };

  const handleStart = async (agent: AgentEntry, admin = false) => {
    if (agent.launch_mode === 'cli_terminal') {
      setCliTarget({ agent, admin });
      return;
    }
    setAgentBusy(agent.id, true);
    try {
      await runFullConfigMutation(() =>
        invoke<LauncherConfig>('start_agent', {
          id: agent.id,
          workingDir: null,
          admin,
        }),
      );
      showNotice(`已启动 ${agent.name}`);
      setTimeout(() => void refreshStatuses(), 600);
    } catch (e) {
      showNotice(String(e), true);
    } finally {
      setAgentBusy(agent.id, false);
    }
  };

  const handleCliLaunch = async (agent: AgentEntry, dir: string, admin: boolean) => {
    setAgentBusy(agent.id, true);
    try {
      await runFullConfigMutation(() =>
        invoke<LauncherConfig>('start_agent', {
          id: agent.id,
          workingDir: dir,
          admin,
        }),
      );
      showNotice(`已在终端启动 ${agent.name}`);
      setTimeout(() => void refreshStatuses(), 600);
    } finally {
      setAgentBusy(agent.id, false);
    }
  };

  const handleStop = async (agent: AgentEntry, force: boolean) => {
    setAgentBusy(agent.id, true);
    try {
      const outcome = await invoke<string>('stop_agent', { id: agent.id, force });
      if (outcome === 'Cancelled') showNotice('已取消关闭');
      else showNotice(outcome === 'Forced' ? `已强制结束 ${agent.name}` : `已关闭 ${agent.name}`);
      setTimeout(() => void refreshStatuses(), 500);
    } catch (e) {
      showNotice(String(e), true);
    } finally {
      setAgentBusy(agent.id, false);
    }
  };

  const handleRestart = async (agent: AgentEntry) => {
    setAgentBusy(agent.id, true);
    try {
      const outcome = await invoke<string>('restart_agent', {
        id: agent.id,
        workingDir: null,
      });
      showNotice(outcome === 'Cancelled' ? '已取消重启' : `已重启 ${agent.name}`);
      setTimeout(() => void refreshStatuses(), 800);
    } catch (e) {
      showNotice(String(e), true);
    } finally {
      setAgentBusy(agent.id, false);
    }
  };

  const handleTogglePin = async (agent: AgentEntry) => {
    if (pinPendingRef.current.has(agent.id)) return;
    pinPendingRef.current.add(agent.id);
    setAgentBusy(agent.id, true);
    try {
      await runFullConfigMutation(() => invoke<LauncherConfig>('toggle_pin', { id: agent.id }));
    } catch (e) {
      showNotice(String(e), true);
    } finally {
      pinPendingRef.current.delete(agent.id);
      setAgentBusy(agent.id, false);
    }
  };

  const handleToggleStopWhitelist = async (agent: AgentEntry) => {
    if (whitelistPendingRef.current.has(agent.id)) return;
    whitelistPendingRef.current.add(agent.id);
    setAgentBusy(agent.id, true);
    try {
      const next = await runFullConfigMutation(() =>
        invoke<LauncherConfig>('toggle_stop_whitelist', { id: agent.id }),
      );
      const isNowProtected = next.stop_all_whitelist.includes(agent.id);
      showNotice(
        isNowProtected
          ? `已将 ${agent.name} 加入停空闲白名单`
          : `已将 ${agent.name} 移出停空闲白名单`,
      );
    } catch (e) {
      showNotice(String(e), true);
    } finally {
      whitelistPendingRef.current.delete(agent.id);
      setAgentBusy(agent.id, false);
    }
  };

  const handleWindow = async (agent: AgentEntry, show: boolean) => {
    setAgentBusy(agent.id, true);
    try {
      await invoke('set_agent_window', { id: agent.id, show });
    } catch (e) {
      showNotice(String(e), true);
    } finally {
      await refreshStatuses();
      setAgentBusy(agent.id, false);
    }
  };

  // Left click on icon: prioritize existing window (restore/activate), start only when stopped & no window
  const handlePrimaryIconClick = (agent: AgentEntry) => {
    const action = resolvePrimaryAction(statuses[agent.id]);
    if (action === 'restore' || action === 'activate') {
      void handleWindow(agent, true);
    } else if (action === 'start') {
      void handleStart(agent);
    } else {
      showNotice(`${agent.name} 正在后台运行（无可激活窗口）`);
    }
  };

  // Right click on icon: hide if visible, restore if hidden
  const handleSecondaryIconClick = (agent: AgentEntry) => {
    const action = resolveSecondaryAction(statuses[agent.id]);
    if (action === 'hide') {
      void handleWindow(agent, false);
    } else if (action === 'restore') {
      void handleWindow(agent, true);
    }
  };

  const handleHideAll = async () => {
    setHidingAll(true);
    try {
      const count = await invoke<number>('hide_all_windows');
      showNotice(count ? `已隐藏 ${count} 个窗口` : '没有需要隐藏的窗口');
    } catch (e) {
      showNotice(String(e), true);
    } finally {
      await refreshStatuses();
      setHidingAll(false);
    }
  };

  const handleStopAll = async () => {
    if (statusFailed || stoppingAll || whitelistPendingRef.current.size) return;
    const plan = planStopIdleAgents(config.agents, statuses, config.stop_all_whitelist);
    const skipDetail = formatStopIdleSkipDetail(
      plan.skippedBusy.length,
      plan.skippedWhitelisted.length,
    );
    if (plan.targets.length === 0) {
      showNotice(
        skipDetail
          ? `没有可停止的空闲软件（已跳过 ${skipDetail}）`
          : '当前没有运行中的软件',
      );
      return;
    }
    setStoppingAll(true);
    try {
      const requested = Object.fromEntries(plan.targets.map((a) => [a.id, statuses[a.id].idle_token]));
      const { stopped, skipped, pending } = await invoke<{ stopped: number; skipped: string[]; pending: string[] }>(
        'stop_idle_agents', { revision: config.revision, requested },
      );
      const details = [
        '已停止 ' + stopped + ' 个空闲软件',
        skipDetail && '跳过 ' + skipDetail,
        skipped.length > 0 && '状态变化或受保护，已跳过 ' + skipped.join('、'),
        pending.length > 0 && '未退出，请单独处理 ' + pending.join('、'),
      ];
      showNotice(details.filter(Boolean).join('。'), pending.length > 0);
    } catch (e) {
      showNotice(String(e), true);
    } finally {
      await refreshStatuses();
      setStoppingAll(false);
    }
  };

  const handleDelete = async (agent: AgentEntry) => {
    try {
      await runFullConfigMutation(() => invoke<LauncherConfig>('delete_agent', { id: agent.id }));
      showNotice(`已移除 ${agent.name}`);
    } catch (e) {
      showNotice(String(e), true);
    }
  };

  const handleOpenFolder = async (agent: AgentEntry) => {
    try {
      await invoke('open_agent_folder', { id: agent.id });
    } catch (e) {
      showNotice(String(e), true);
    }
  };

  const handleSaveAgent = async (agent: AgentEntry) => {
    if (editingAgent && editingAgent.executable_path !== agent.executable_path) {
      const confirmed = window.confirm([
        agent.name, '原路径  ' + editingAgent.executable_path, '新路径  ' + agent.executable_path,
        '原参数  ' + editingAgent.args, '新参数  ' + agent.args, '确认改址？',
      ].join('\n'));
      if (!confirmed) throw new Error('已取消改址');
    }
    await runFullConfigMutation(() => invoke<LauncherConfig>('upsert_agent', { agent }));
    showNotice(`已保存 ${agent.name}`);
    void refreshStatuses();
    void refreshProxyStatus();
  };

  // Atomic folder actions executed serially via apply_folder_action
  const runFolderAction = useCallback(
    async (
      action: FolderAction,
      successNotice?: string | ((folders: AgentFolder[]) => string),
    ): Promise<boolean> => {
      try {
        const { folders } = await folderCoordinatorRef.current.enqueue(() =>
          runFullConfigMutation(() => invoke<LauncherConfig>('apply_folder_action_config', { action })),
        );
        if (successNotice) {
          const msg =
            typeof successNotice === 'function' ? successNotice(folders) : successNotice;
          if (msg) showNotice(msg);
        }
        return true;
      } catch (e) {
        showNotice(`文件夹操作失败: ${String(e)}`, true);
        return false;
      }
    },
    [showNotice, runFullConfigMutation],
  );

  const handleCreateFolder = async () => {
    const name = newFolderName.trim();
    if (!name || creatingFolderBusy) return;
    setCreatingFolderBusy(true);
    try {
      const ok = await runFolderAction({ type: 'create', name }, `已创建文件夹「${name}」`);
      if (ok) {
        setNewFolderName('');
        setCreatingFolder(false);
      }
    } finally {
      setCreatingFolderBusy(false);
    }
  };

  const handleAutoOrganizeFolders = async () => {
    await runFolderAction(
      { type: 'organize' },
      (folders) => `已按类型整理完成（共 ${folders.length} 个文件夹）`,
    );
  };

  const handleMoveToFolder = (agentId: string, targetFolderId: string | null) => {
    void runFolderAction({
      type: 'move',
      agent_id: agentId,
      folder_id: targetFolderId,
    });
  };

  const handleDropOnAgent = (draggedId: string, targetId: string) => {
    if (draggedId === targetId) return;
    const targetAgent = config.agents.find((a) => a.id === targetId);
    const folderName = targetAgent ? KIND_FOLDER_LABELS[targetAgent.kind] : '新建分组';
    void runFolderAction(
      {
        type: 'merge',
        target_id: targetId,
        dragged_id: draggedId,
        name: folderName,
      },
      `已合并创建文件夹「${folderName}」`,
    );
  };

  const handleRenameFolder = (folderId: string, nextName: string) => {
    const trimmed = nextName.trim();
    return runFolderAction(
      { type: 'rename', folder_id: folderId, name: trimmed },
      `已重命名为「${trimmed}」`,
    );
  };

  const handleDissolveFolder = (folderId: string) =>
    runFolderAction({ type: 'dissolve', folder_id: folderId }, '已解散文件夹');

  // Proxy handlers
  const handleToggleProxy = async (enable: boolean) => {
    if (!proxyStatus) return;
    await proxyControllerRef.current.runAction(
      () => invoke<ProxyStatus>('set_system_proxy', { enabled: enable, expectedEnabled: proxyStatus.enabled }),
      setProxyBusy,
      (st) => {
        setProxyStatus(st);
        showNotice(enable ? `系统代理已开启 (${st.server})` : '系统代理已关闭');
        void refreshStatuses();
      },
      (e) => {
        showNotice(String(e), true);
        void Promise.resolve().then(() => refreshProxyStatus());
      },
    );
  };

  const handleChangeProxyMode = async (mode: 'rule' | 'global' | 'direct') => {
    await proxyControllerRef.current.runAction(
      () => invoke<ProxyStatus>('set_proxy_mode', { mode }),
      setProxyBusy,
      (st) => {
        setProxyStatus(st);
        const label = mode === 'rule' ? '规则' : mode === 'global' ? '全局' : '直连';
        showNotice(`Clash Verge 已切换至「${label}」模式`);
      },
      (e) => {
        showNotice(String(e), true);
        void Promise.resolve().then(() => refreshProxyStatus());
      },
    );
  };

  const handleOpenVpnApp = () => {
    if (!proxyStatus?.vpn_agent_id) return;
    const vpnAgent = config.agents.find((a) => a.id === proxyStatus.vpn_agent_id);
    if (vpnAgent) {
      handlePrimaryIconClick(vpnAgent);
    }
  };

  const sortAgents = useCallback(
    (list: AgentEntry[]) =>
      [...list].sort((a, b) => {
        const ra = statuses[a.id]?.running ?? false;
        const rb = statuses[b.id]?.running ?? false;
        if (ra !== rb) return ra ? -1 : 1;
        const ba = ra && statuses[a.id]?.activity === 'busy';
        const bb = rb && statuses[b.id]?.activity === 'busy';
        if (ba !== bb) return ba ? -1 : 1;
        return a.name.localeCompare(b.name, 'zh-CN');
      }),
    [statuses],
  );

  const pinnedAgents = useMemo(
    () => sortAgents(config.agents.filter((a) => a.pinned)),
    [config.agents, sortAgents],
  );

  const filteredAgents = useMemo(() => {
    const q = search.trim().toLowerCase();
    const list = config.agents.filter((a) => {
      if (tab === 'desktop' && a.kind !== 'desktop') return false;
      if (tab === 'cli' && a.kind !== 'cli') return false;
      if (tab === 'service' && a.kind !== 'service') return false;
      if (tab === 'router' && a.kind !== 'router') return false;
      if (tab === 'vpn' && a.kind !== 'vpn') return false;

      if (!q) return true;
      return (
        a.name.toLowerCase().includes(q) ||
        a.description.toLowerCase().includes(q) ||
        a.executable_path.toLowerCase().includes(q) ||
        a.tags.some((t) => t.toLowerCase().includes(q))
      );
    });
    return sortAgents(list);
  }, [config.agents, search, tab, sortAgents]);

  const useFolders = tab === 'all' && !search.trim() && folderView;

  const agentMap = useMemo(() => {
    const map = new Map<string, AgentEntry>();
    config.agents.forEach((a) => map.set(a.id, a));
    return map;
  }, [config.agents]);

  const groupedAgentIds = useMemo(() => {
    const set = new Set<string>();
    config.folders.forEach((f) => f.agent_ids.forEach((id) => set.add(id)));
    return set;
  }, [config.folders]);

  const ungroupedAgents = useMemo(
    () => sortAgents(config.agents.filter((a) => !groupedAgentIds.has(a.id))),
    [config.agents, groupedAgentIds, sortAgents],
  );

  const runningCount = useMemo(
    () => config.agents.filter((a) => statuses[a.id]?.running).length,
    [config.agents, statuses],
  );

  const busyCount = useMemo(
    () =>
      config.agents.filter(
        (a) => statuses[a.id]?.running && statuses[a.id]?.activity === 'busy',
      ).length,
    [config.agents, statuses],
  );

  const getIcon = useCallback(
    (agent: AgentEntry) => resolveNativeIcon(agent, config.agents, icons),
    [config.agents, icons],
  );

  const activeFolder = useMemo(
    () => (openFolderId ? config.folders.find((f) => f.id === openFolderId) ?? null : null),
    [config.folders, openFolderId],
  );

  const runningAgents = useMemo(
    () => sortAgents(config.agents.filter((a) => statuses[a.id]?.running)),
    [config.agents, statuses, sortAgents],
  );

  const totalRunningMemoryMb = useMemo(
    () => runningAgents.reduce((sum, a) => sum + (statuses[a.id]?.memory_mb ?? 0), 0),
    [runningAgents, statuses],
  );

  const whitelistIds = useMemo(
    () => new Set(config.stop_all_whitelist),
    [config.stop_all_whitelist],
  );

  const stopIdlePlan = useMemo(
    () => planStopIdleAgents(config.agents, statuses, config.stop_all_whitelist),
    [config.agents, statuses, config.stop_all_whitelist],
  );

  const renderTile = (agent: AgentEntry, draggable = false) => (
    <SpatialTile
      key={agent.id}
      agent={agent}
      status={statuses[agent.id]}
      icon={getIcon(agent)}
      busy={Boolean(busyIds[agent.id])}
      whitelisted={whitelistIds.has(agent.id)}
      folders={config.folders}
      draggable={draggable}
      onDropOnAgent={draggable ? handleDropOnAgent : undefined}
      onPrimaryClick={handlePrimaryIconClick}
      onSecondaryClick={handleSecondaryIconClick}
      onStart={handleStart}
      onStop={handleStop}
      onRestart={handleRestart}
      onWindow={handleWindow}
      onTogglePin={handleTogglePin}
      onToggleWhitelist={(a) => void handleToggleStopWhitelist(a)}
      onEdit={(a) => setEditingAgent(a)}
      onDelete={handleDelete}
      onOpenFolder={handleOpenFolder}
      onMoveToFolder={handleMoveToFolder}
    />
  );

  return (
    <div
      data-paused={!workspace.active} data-static={page !== 'agents'}
      className="spatial-shell relative flex h-screen flex-col overflow-hidden select-none"
      style={{ boxShadow: 'inset 0 0 0 1px var(--shell-border)' }}
    >
      {/* Animated Ambient Liquid Glass Backdrop */}
      <div className="ambient-backdrop" aria-hidden="true">
        <div className="ambient-cloud ambient-cloud-1" />
        <div className="ambient-cloud ambient-cloud-2" />
        <div className="ambient-cloud ambient-cloud-3" />
        <div className="ambient-ribbon" />
      </div>

      {/* Seamless Integrated Frameless TitleBar */}
      <TitleBar
        version={updates.version}
        availableUpdateVersion={updates.available?.version ?? null}
        configReady={configReady}
        showAgentActions={page === 'agents'}
        theme={theme}
        proxyStatus={proxyStatus}
        proxyReadFailed={proxyReadFailed}
        proxyBusy={proxyBusy}
        onCycleTheme={handleCycleTheme}
        onOpenScan={() => setScanRequest({})}
        onOpenAdd={() => setEditingAgent(null)}
        onOpenSettings={() => setShowSettings(true)}
        onOpenUpdate={updates.openPrompt}
        onToggleProxy={(enable) => void handleToggleProxy(enable)}
        onChangeProxyMode={(mode) => void handleChangeProxyMode(mode)}
        onOpenVpnApp={handleOpenVpnApp}
      />

      <nav className="relative z-10 mx-auto flex w-full max-w-[1440px] shrink-0 items-center gap-1 px-5 pt-1" aria-label="工作区">
        {([
          ['agents', 'Agent 工作台'],
          ['software', '软件'],
        ] as const).map(([id, label]) => (
          <button
            type="button"
            key={id}
            onClick={() => setPage(id)}
            aria-pressed={page === id}
            className={`rounded-full px-3 py-1.5 text-xs font-medium transition ${page === id ? 'spatial-pill-active' : 'spatial-pill'}`}
          >
            {label}
          </button>
        ))}
        <button type="button" onClick={openPalette} className="spatial-pill ml-auto rounded-full px-3 py-1.5 text-xs">
          命令面板 <kbd className="ml-1 font-mono text-[10px]">Ctrl+K</kbd>
        </button>
      </nav>

      {/* Hero Spotlight Search */}
      {page === 'agents' && <div className="relative z-10 mx-auto w-full max-w-2xl shrink-0 px-5 pt-1.5 pb-2">
        <div className="spatial-hero-search relative flex items-center rounded-2xl px-3.5 py-2">
          <Search
            className="mr-2.5 h-4 w-4 shrink-0"
            style={{ color: 'var(--text-subtle)' }}
          />
          <input
            ref={searchInputRef}
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape' && search) {
                e.preventDefault();
                setSearch('');
              }
            }}
            placeholder="快速检索 Agent 名称、备注、路径或标签..."
            className="w-full bg-transparent text-sm outline-none placeholder:opacity-60"
            style={{ color: 'var(--text-primary)' }}
          />
          {search ? (
            <button
              type="button"
              onClick={() => setSearch('')}
              aria-label="清空搜索"
              className="ml-2 rounded-lg p-1 transition hover:bg-white/10"
              style={{ color: 'var(--text-muted)' }}
            >
              <X className="h-3.5 w-3.5" />
            </button>
          ) : (
            <kbd
              className="ml-2 shrink-0 rounded-md px-1.5 py-0.5 font-mono text-[10px]"
              style={{
                background: 'var(--pill-bg)',
                border: '1px solid var(--pill-border)',
                color: 'var(--text-subtle)',
              }}
            >
              Ctrl+K
            </kbd>
          )}
        </div>
      </div>}

      {/* Config Warning Banner */}
      {(configWarning || shortcutWarning) && (
        <div className="relative z-10 mx-auto w-full max-w-[1440px] shrink-0 px-5 pb-2">
          <div
            role="alert"
            className="flex items-start gap-2.5 rounded-xl border border-amber-500/35 bg-amber-500/12 px-4 py-2.5 text-xs text-amber-500"
          >
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            <div className="flex-1 space-y-1 leading-relaxed break-words">
              {configWarning && <p>{configWarning}</p>}
              {shortcutWarning && <p>{shortcutWarning} <button className="underline" onClick={() => setShowSettings(true)}>改键</button></p>}
            </div>
            <button
              type="button"
              hidden={!configWarning} onClick={() => setConfigWarning(null)}
              aria-label="忽略提示"
              className="rounded-lg p-1 transition hover:bg-amber-500/20"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      )}

      {/* 2x2 Spatial Bento Stage (Left: Live Running Center, Right: Minimal Pinned Dock + Launchpad Library) */}
      {page === 'agents' ? <main className="relative z-10 mx-auto grid min-h-0 w-full max-w-[1440px] flex-1 grid-cols-1 gap-4 px-5 py-2 md:grid-cols-12">
        {/* Left Column: Running Overview Strip + Dedicated Active Queue */}
        <section className="flex min-h-0 flex-col gap-3 md:col-span-5 lg:col-span-4">
          <FocusStage
            runningCount={runningCount}
            confirmationKey={statusFailed ? '' : JSON.stringify([config.revision, ...stopIdlePlan.targets.map((a) => statuses[a.id].idle_token)])}
            statusFailed={statusFailed}
            stoppableCount={statusFailed ? 0 : stopIdlePlan.targets.length}
            skippedBusyCount={stopIdlePlan.skippedBusy.length}
            skippedWhitelistCount={stopIdlePlan.skippedWhitelisted.length}
            totalMemoryMb={totalRunningMemoryMb}
            systemMemory={systemMemory}
            hideShortcut={config.hide_shortcut}
            hidingAll={hidingAll}
            stoppingAll={stoppingAll}
            onHideAll={() => void handleHideAll()}
            onStopAll={() => void handleStopAll()}
          />
          <ActiveQueuePanel
            runningAgents={runningAgents}
            whitelistIds={whitelistIds}
            statuses={statuses}
            getIcon={getIcon}
            busyIds={busyIds}
            onPrimaryClick={handlePrimaryIconClick}
            onSecondaryClick={handleSecondaryIconClick}
            onWindow={handleWindow}
            onRestart={handleRestart}
            onStop={handleStop}
          />
        </section>

        {/* Right Column: Minimal Icon-Only Pinned Dock + Wide Launchpad Matrix */}
        <section className="flex min-h-0 flex-col gap-3 md:col-span-7 lg:col-span-8">
          <DockBar
            agents={pinnedAgents}
            statuses={statuses}
            getIcon={getIcon}
            busyIds={busyIds}
            onPrimaryClick={handlePrimaryIconClick}
            onSecondaryClick={handleSecondaryIconClick}
            onTogglePin={handleTogglePin}
          />

          <div className="spatial-bento flex min-h-0 flex-1 flex-col rounded-[22px] p-4">
            {/* Filter Tabs & View Controls */}
            <div className="mb-3 flex flex-wrap items-center gap-1.5">
              <div className="flex flex-wrap items-center gap-1">
                {filterTabs.map((t) => (
                  <button
                    key={t.id}
                    type="button"
                    onClick={() => setTab(t.id)}
                    className={`cursor-pointer rounded-full px-2.5 py-1 text-xs font-medium transition ${
                      tab === t.id ? 'spatial-pill-active' : 'spatial-pill'
                    }`}
                  >
                    {t.label}
                  </button>
                ))}
              </div>

            <div className="ml-auto flex shrink-0 items-center gap-1">
              {tab === 'all' && !search.trim() && (
                <>
                  {folderView && (
                    <>
                      <button
                        type="button"
                        onClick={() => setCreatingFolder(true)}
                        title="新建文件夹"
                        className="spatial-pill inline-flex cursor-pointer items-center gap-1 rounded-full px-2.5 py-1 text-xs transition"
                      >
                        <FolderPlus className="h-3.5 w-3.5" />
                        <span>新建</span>
                      </button>
                      {ungroupedAgents.length > 0 && (
                        <button
                          type="button"
                          onClick={() => void handleAutoOrganizeFolders()}
                          title={
                            config.folders.length === 0
                              ? '按软件类型自动创建文件夹'
                              : `将 ${ungroupedAgents.length} 个未分组软件按类型归入文件夹，不覆盖现有分组`
                          }
                          className="inline-flex cursor-pointer items-center gap-1 rounded-full border border-indigo-500/35 bg-indigo-500/15 px-2.5 py-1 text-xs font-medium text-indigo-400 transition hover:bg-indigo-500/25"
                        >
                          <Wand2 className="h-3.5 w-3.5" />
                          <span>{config.folders.length === 0 ? '按类型整理' : '整理未分组'}</span>
                        </button>
                      )}
                    </>
                  )}
                  <button
                    type="button"
                    onClick={toggleFolderView}
                    title={folderView ? '切换为紧凑平铺视图' : '切换为文件夹分组视图'}
                    className={`inline-flex cursor-pointer items-center gap-1 rounded-full px-2.5 py-1 text-xs font-medium transition ${
                      folderView ? 'spatial-pill-active' : 'spatial-pill'
                    }`}
                  >
                    {folderView ? (
                      <Folders className="h-3.5 w-3.5" />
                    ) : (
                      <LayoutGrid className="h-3.5 w-3.5" />
                    )}
                    <span>{folderView ? '文件夹' : '平铺'}</span>
                  </button>
                </>
              )}
            </div>
          </div>

          {/* Launchpad Scrollable Grid */}
          <div className="min-h-0 flex-1 overflow-y-auto pr-1">
            {filteredAgents.length === 0 ? (
              <div
                className="flex h-full min-h-[240px] flex-col items-center justify-center rounded-2xl border border-dashed py-12 text-center"
                style={{ borderColor: 'var(--divider)' }}
              >
                <Bot className="h-10 w-10 opacity-40" style={{ color: 'var(--text-subtle)' }} />
                <p className="mt-3 text-sm font-medium" style={{ color: 'var(--text-secondary)' }}>
                  当前筛选下没有软件
                </p>
                <p className="mt-1 text-xs" style={{ color: 'var(--text-subtle)' }}>
                  点击顶部“雷达扫描”自动发现，或“添加”任意本地程序
                </p>
              </div>
            ) : useFolders ? (
              <div className="space-y-4">
                {/* Win11-style Folder Grid */}
                {config.folders.length > 0 && (
                  <section aria-label="文件夹">
                    <div className="mb-2 flex items-center gap-2">
                      <h2
                        className="text-xs font-semibold tracking-wide"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        文件夹
                      </h2>
                      <span
                        className="rounded-md px-1.5 py-0.5 font-mono text-[10px]"
                        style={{ background: 'var(--pill-bg)', color: 'var(--text-muted)' }}
                      >
                        {config.folders.length}
                      </span>
                      <div className="h-px flex-1" style={{ background: 'var(--divider)' }} />
                    </div>
                    <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2 xl:grid-cols-3">
                      {config.folders.map((folder) => {
                        const members = folder.agent_ids
                          .map((id) => agentMap.get(id))
                          .filter((a): a is AgentEntry => Boolean(a));
                        return (
                          <FolderTile
                            key={folder.id}
                            folder={folder}
                            agents={members}
                            statuses={statuses}
                            getIcon={getIcon}
                            onOpen={(f) => setOpenFolderId(f.id)}
                            onDropAgent={(agentId, folderId) =>
                              handleMoveToFolder(agentId, folderId)
                            }
                          />
                        );
                      })}
                    </div>
                  </section>
                )}

                {/* Ungrouped 3D Spatial Tiles */}
                {ungroupedAgents.length > 0 && (
                  <section aria-label="全部应用">
                    {config.folders.length > 0 && (
                      <div className="mb-2 flex items-center gap-2">
                        <h2
                          className="text-xs font-semibold tracking-wide"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          未分组应用
                        </h2>
                        <span
                          className="rounded-md px-1.5 py-0.5 font-mono text-[10px]"
                          style={{ background: 'var(--pill-bg)', color: 'var(--text-muted)' }}
                        >
                          {ungroupedAgents.length}
                        </span>
                        <span
                          className="hidden text-[11px] sm:inline"
                          style={{ color: 'var(--text-subtle)' }}
                        >
                          拖拽到文件夹或另一应用上合并建组
                        </span>
                        <div className="h-px flex-1" style={{ background: 'var(--divider)' }} />
                      </div>
                    )}
                    <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3 xl:grid-cols-4">
                      {ungroupedAgents.map((a) => renderTile(a, true))}
                    </div>
                  </section>
                )}
              </div>
            ) : (
              <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3 xl:grid-cols-4">
                {filteredAgents.map((a) => renderTile(a, false))}
              </div>
            )}
          </div>
          </div>
        </section>
      </main> : (
        <main className="relative z-10 mx-auto flex min-h-0 w-full max-w-[1440px] flex-1 flex-col px-5 py-2">
          {workspace.ready && (
            <WorkspaceView
              {...workspace}
              searchRef={searchInputRef}
              getIcon={getIcon}
              onStart={handleStart}
              onScan={(target) => setScanRequest({ target })}
              agents={config.agents}
              onNotice={showNotice}
              onConfigUpdated={(next) => setConfig((prev) => latestConfig(prev, next))}
            />
          )}
        </main>
      )}

      {/* Compact Bottom Status & Shortcut Footer */}
      <footer
        className="relative z-10 flex h-8 shrink-0 items-center justify-between bg-transparent px-5 text-[11px]"
        style={{ color: 'var(--text-subtle)' }}
      >
        <div className="flex items-center gap-3 overflow-hidden">
          {config.toggle_shortcut && (
            <span className="truncate">
              唤起 <strong className="font-mono opacity-90">{config.toggle_shortcut}</strong>
            </span>
          )}
          {config.hide_shortcut && (
            <span className="hidden truncate sm:inline">
              隐藏全部 <strong className="font-mono opacity-90">{config.hide_shortcut}</strong>
            </span>
          )}
          <span className="hidden truncate md:inline">
            {page === 'software'
              ? '单击启动 · 右键管理 · 拖到左侧分组'
              : '常用区单击即启 · 卡片双击启/唤 · 右键隐藏/恢复'}
          </span>
        </div>

        {page === 'agents' && <div className="flex shrink-0 items-center gap-2">
          <span>
            纳管 <strong style={{ color: 'var(--text-secondary)' }}>{config.agents.length}</strong>
          </span>
          <span>·</span>
          <span className="font-medium" style={{ color: 'var(--status-running)' }}>
            {runningCount} 运行中
          </span>
          {busyCount > 0 && (
            <>
              <span>·</span>
              <span className="font-medium" style={{ color: 'var(--status-busy)' }}>
                {busyCount} 忙碌
              </span>
            </>
          )}
        </div>}
      </footer>

      {/* Toast */}
      {toast && (
        <div
          className={`fixed right-5 bottom-11 z-50 rounded-xl border px-4 py-2.5 text-xs font-medium shadow-xl backdrop-blur ${
            toast.error
              ? 'border-rose-500/40 bg-rose-950/90 text-rose-200'
              : 'theme-modal-surface border-slate-700 bg-slate-900/95 text-slate-100'
          }`}
        >
          {toast.msg}
        </div>
      )}

      {/* New Folder Dialog */}
      {creatingFolder && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-sm"
          onClick={() => setCreatingFolder(false)}
        >
          <div
            className="theme-modal-surface animate-modal-spring w-full max-w-sm rounded-2xl border border-slate-800 bg-slate-900 p-5 shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <h3 className="text-sm font-semibold text-slate-100">新建文件夹</h3>
            <input
              autoFocus
              value={newFolderName}
              onChange={(e) => setNewFolderName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void handleCreateFolder();
                if (e.key === 'Escape') setCreatingFolder(false);
              }}
              placeholder="例如：编程 Agent / 代理工具"
              className="mt-3 w-full rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-slate-100 outline-none focus:border-indigo-500"
            />
            <div className="mt-4 flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setCreatingFolder(false)}
                className="rounded-xl border border-slate-700 px-3.5 py-1.5 text-xs text-slate-300 hover:bg-slate-800"
              >
                取消
              </button>
              <button
                type="button"
                onClick={() => void handleCreateFolder()}
                disabled={!newFolderName.trim() || creatingFolderBusy}
                className="rounded-xl bg-indigo-600 px-4 py-1.5 text-xs font-medium text-white hover:bg-indigo-500 disabled:opacity-50"
              >
                {creatingFolderBusy ? '创建中...' : '创建'}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Expanded Folder Popover */}
      {activeFolder && (
        <FolderModal
          folder={activeFolder}
          folderAgents={sortAgents(
            activeFolder.agent_ids
              .map((id) => agentMap.get(id))
              .filter((a): a is AgentEntry => Boolean(a)),
          )}
          ungroupedAgents={ungroupedAgents}
          allFolders={config.folders}
          statuses={statuses}
          whitelistIds={whitelistIds}
          getIcon={getIcon}
          busyIds={busyIds}
          onClose={() => setOpenFolderId(null)}
          onRename={handleRenameFolder}
          onDissolve={handleDissolveFolder}
          onMoveToFolder={handleMoveToFolder}
          onPrimaryClick={handlePrimaryIconClick}
          onSecondaryClick={handleSecondaryIconClick}
          onStart={handleStart}
          onStop={handleStop}
          onRestart={handleRestart}
          onWindow={handleWindow}
          onTogglePin={handleTogglePin}
          onToggleWhitelist={(a) => void handleToggleStopWhitelist(a)}
          onEdit={(a) => setEditingAgent(a)}
          onDelete={handleDelete}
          onOpenFolder={handleOpenFolder}
        />
      )}

      {/* Modals */}
      {scanRequest && (
        <ScanModal
          preferredPath={scanRequest.target?.path}
          scanDirs={config.scan_dirs}
          onUpdateScanDirs={async (dirs) => {
            await runFullConfigMutation(() =>
              invoke<LauncherConfig>('update_scan_dirs', { scanDirs: dirs }),
            );
          }}
          onScan={scanSystem}
          onImport={async (cands) => {
            const next = await runFullConfigMutation(() =>
              invoke<LauncherConfig>('import_candidates', { candidates: cands }),
            );
            const target = scanRequest.target;
            if (target && workspace.prefs.groupByItem[target.id]) {
              const imported = next.agents.find((a) =>
                a.executable_path.toLowerCase() === target.path.toLowerCase() && a.args === target.args,
              );
              if (imported) {
                await workspace.change((prev) => ({
                  groupByItem: { ...prev.groupByItem, ['agent-' + imported.id]: prev.groupByItem[target.id] },
                }));
              }
            }
            showNotice(`成功导入 ${cands.length} 个软件`);
            void refreshStatuses();
            void refreshProxyStatus();
          }}
          onClose={() => setScanRequest(null)}
        />
      )}

      {editingAgent !== undefined && (
        <AddEditModal
          initial={editingAgent}
          onClose={() => setEditingAgent(undefined)}
          onSave={handleSaveAgent}
        />
      )}

      {cliTarget && (
        <CliLaunchModal
          agent={cliTarget.agent}
          recentDirs={config.recent_dirs}
          onLaunch={(dir) => handleCliLaunch(cliTarget.agent, dir, cliTarget.admin)}
          onClose={() => setCliTarget(null)}
        />
      )}

      {showSettings && (
        <SettingsModal
          currentShortcut={config.toggle_shortcut}
          currentHideShortcut={config.hide_shortcut}
          currentAutoCheck={config.auto_check_update}
          currentAudioRelay={config.audio_relay}
          currentProxyConfig={config.proxy_config}
          currentStopWhitelist={config.stop_all_whitelist}
          currentTheme={theme}
          onChangeTheme={setTheme}
          currentAmbientSpeed={ambientSpeed}
          onChangeAmbientSpeed={setAmbientSpeed}
          agents={config.agents}
          updates={updates}
          onSaveSettings={async (
            shortcut,
            hideShortcut,
            autostart,
            autoCheckUpdate,
            proxyConfig: ProxyConfig,
            stopAllWhitelist: string[],
            audioRelay,
          ) => {
            await runFullConfigMutation(() => invoke<LauncherConfig>('update_settings', {
              settings: { shortcut, hideShortcut, autostart, autoCheckUpdate, proxyConfig, stopAllWhitelist, audioRelay },
            }));
            showNotice('已保存启动器与白名单设置');
            void refreshProxyStatus();
          }}
          onClose={() => setShowSettings(false)}
        />
      )}


      {updates.promptOpen && updates.available && (
        <UpdateModal
          update={updates.available}
          fallbackNotice={updates.fallbackNotice}
          busy={updates.busy}
          progress={updates.progress}
          error={updates.error}
          onInstall={() => void updates.install()}
          onSkip={() => void updates.skip()}
          onDismiss={updates.dismissPrompt}
        />
      )}

      {showCommandPalette && (
        <CommandPalette
          onStart={handleStart} prefs={workspace.prefs} onNotice={showNotice}
          agents={config.agents}
          onClose={() => { setShowCommandPalette(false); previousFocus.current?.focus(); }}
          onNavigate={(next) => { setPage(next); setShowCommandPalette(false); }}
          onOpenScan={() => { setScanRequest({}); setShowCommandPalette(false); }}
          onOpenSettings={() => { setShowSettings(true); setShowCommandPalette(false); }}
        />
      )}
    </div>
  );
}

export default App;
