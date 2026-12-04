export type AgentKind = 'desktop' | 'cli' | 'service' | 'custom';

export type LaunchMode = 'executable' | 'appx' | 'cli_terminal' | 'command';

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

export interface AgentStatus {
  id: string;
  running: boolean;
  pids: number[];
  instance_count: number;
  memory_mb: number;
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

export interface LauncherConfig {
  agents: AgentEntry[];
  scan_dirs: string[];
  recent_dirs: string[];
  toggle_shortcut: string | null;
}
