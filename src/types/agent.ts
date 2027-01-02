export type AgentKind = 'desktop' | 'cli' | 'service' | 'router' | 'vpn' | 'custom';

export type LaunchMode = 'executable' | 'appx' | 'cli_terminal' | 'command';

export type ActivityState = 'idle' | 'busy';

export interface AgentEntry {
  id: string;
  name: string;
  signature_id: string | null;
  kind: AgentKind;
  launch_mode: LaunchMode;
  executable_path: string;
  args: string;
  working_dir: string | null;
  process_names: string[];
  description: string;
  tags: string[];
  pinned: boolean;
  is_auto_detected: boolean;
}

export interface SystemMemory {
  usedBytes: number;
  totalBytes: number;
}

export interface AgentOverview {
  rows: AgentStatus[];
  memory: SystemMemory | null;
}

export interface AgentStatus {
  id: string;
  running: boolean;
  pids: number[];
  instance_count: number;
  memory_mb: number;
  window_state: 'visible' | 'hidden' | 'none';
  activity: ActivityState;
  cpu_percent: number;
  io_kbps: number;
  idle_token?: string | null;
}

export interface AgentFolder {
  id: string;
  name: string;
  agent_ids: string[];
}

export type FolderAction =
  | { type: 'create'; name: string }
  | { type: 'rename'; folder_id: string; name: string }
  | { type: 'dissolve'; folder_id: string }
  | { type: 'move'; agent_id: string; folder_id: string | null }
  | { type: 'merge'; target_id: string; dragged_id: string; name: string }
  | { type: 'organize' };

export interface ProxyConfig {
  vpn_agent_id: string | null;
  proxy_server: string;
  proxy_server_manual?: boolean;
  mihomo_api_url: string | null;
  has_mihomo_secret: boolean;
  mihomo_secret?: string | null;
}

export interface ProxyStatus {
  enabled: boolean;
  server: string;
  vpn_running: boolean;
  vpn_agent_id: string | null;
  vpn_agent_name: string | null;
  mihomo_reachable: boolean;
  mihomo_mode: string | null;
}

export interface ScanCandidate {
  signature_id: string | null;
  name: string;
  kind: AgentKind;
  launch_mode: LaunchMode;
  executable_path: string;
  args: string;
  working_dir: string | null;
  process_names: string[];
  description: string;
  tags: string[];
  source: string;
  already_added: boolean;
}

export interface ScanReport {
  candidates: ScanCandidate[];
  warnings: string[];
}

export interface LauncherConfig {
  revision: number;
  auto_check_update: boolean;
  audio_relay: { enabled: boolean; warn_before_limit: boolean };
  skipped_version: string | null;
  agents: AgentEntry[];
  scan_dirs: string[];
  recent_dirs: string[];
  toggle_shortcut: string | null;
  hide_shortcut: string | null;
  folders: AgentFolder[];
  proxy_config: ProxyConfig;
  stop_all_whitelist: string[];
}

export type UpdateSource = 'cnb' | 'github';

export interface UpdateInfo {
  current_version: string;
  version: string;
  notes: string;
  pub_date: string;
  source: UpdateSource;
}

export interface UpdateCheckResult {
  available: boolean;
  current_version: string;
  update: UpdateInfo | null;
  fallback_notice: string | null;
}

export type UpdateProgressStage = 'started' | 'progress' | 'verifying' | 'restarting';

export interface UpdateDownloadProgress {
  stage: UpdateProgressStage;
  downloaded: number;
  total: number | null;
  percent: number | null;
  source: UpdateSource;
}
