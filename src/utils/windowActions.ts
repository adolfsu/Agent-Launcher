import type { AgentEntry, AgentStatus } from '../types/agent';

export type PrimaryActionKind = 'restore' | 'activate' | 'start' | 'background_only';
export type SecondaryActionKind = 'hide' | 'restore' | 'none';
export type DockStatusTone = 'busy' | 'running' | 'hidden' | 'stopped';

export interface DockStatusBadge {
  label: string;
  tone: DockStatusTone;
}

export interface RectLike {
  left: number;
  right: number;
  top: number;
  bottom: number;
  width: number;
  height: number;
}

export interface DockTooltipPosition {
  left: number;
  top?: number;
  bottom?: number;
}

export function resolvePrimaryAction(
  status?: Pick<AgentStatus, 'running' | 'window_state'>,
): PrimaryActionKind {
  const windowState = status?.window_state ?? 'none';
  if (windowState === 'hidden') return 'restore';
  if (windowState === 'visible') return 'activate';
  return status?.running ? 'background_only' : 'start';
}

export function resolveSecondaryAction(
  status?: Pick<AgentStatus, 'window_state'>,
): SecondaryActionKind {
  const windowState = status?.window_state ?? 'none';
  if (windowState === 'visible') return 'hide';
  if (windowState === 'hidden') return 'restore';
  return 'none';
}

export function getTileIconTitle(
  agent: Pick<AgentEntry, 'name'>,
  status?: Pick<AgentStatus, 'running' | 'window_state'>,
): string {
  const action = resolvePrimaryAction(status);
  if (action === 'restore') return `左键恢复原窗口 ${agent.name} · 右键恢复显示`;
  if (action === 'activate') return `左键激活 ${agent.name} · 右键隐藏窗口`;
  if (action === 'start') return `左键启动 ${agent.name}`;
  return `${agent.name}（后台运行中，无可激活窗口）`;
}

export function getDockStateLabel(
  status?: Pick<AgentStatus, 'running' | 'window_state' | 'activity'>,
): string {
  const running = status?.running ?? false;
  const busy = running && status?.activity === 'busy';
  const action = resolvePrimaryAction(status);

  if (action === 'restore') return '窗口已隐藏 · 左键恢复原窗口 / 右键恢复';
  if (action === 'activate') {
    return running
      ? `${busy ? '任务运行中' : '运行中（空闲）'} · 左键激活 / 右键隐藏`
      : '窗口已打开 · 左键激活 / 右键隐藏';
  }
  if (action === 'start') return '未启动 · 左键启动';
  return busy ? '后台忙碌（无可激活窗口）' : '后台运行中（无可激活窗口）';
}

export function getDockStatusBadge(
  status?: Pick<AgentStatus, 'running' | 'window_state' | 'activity' | 'memory_mb'>,
): DockStatusBadge {
  const running = status?.running ?? false;
  const busy = running && status?.activity === 'busy';
  const memoryMb = status?.memory_mb ?? 0;
  const action = resolvePrimaryAction(status);

  if (running) {
    if (busy) return { label: `忙碌 · ${memoryMb} MB`, tone: 'busy' };
    if (action === 'restore') return { label: `后台隐藏 · ${memoryMb} MB`, tone: 'hidden' };
    return { label: `运行中 · ${memoryMb} MB`, tone: 'running' };
  }

  if (action === 'activate') return { label: '窗口已打开', tone: 'running' };
  if (action === 'restore') return { label: '窗口已隐藏', tone: 'hidden' };
  return { label: '未启动', tone: 'stopped' };
}

export function computeDockTooltipPosition(
  buttonRect: RectLike,
  viewport: { width: number; height: number },
  scrollRect?: Pick<RectLike, 'left' | 'right'>,
  options?: { halfMaxWidth?: number; margin?: number; minVerticalSpace?: number },
): DockTooltipPosition | null {
  if (
    scrollRect &&
    (buttonRect.right <= scrollRect.left + 2 || buttonRect.left >= scrollRect.right - 2)
  ) {
    return null;
  }

  const halfMaxWidth = options?.halfMaxWidth ?? 144;
  const margin = options?.margin ?? 12;
  const minVerticalSpace = options?.minVerticalSpace ?? 120;

  const rawCenter = buttonRect.left + buttonRect.width / 2;
  const minLeft = halfMaxWidth + margin;
  const maxLeft = Math.max(minLeft, viewport.width - halfMaxWidth - margin);
  const left = Math.min(Math.max(rawCenter, minLeft), maxLeft);

  const placeAbove =
    viewport.height - buttonRect.bottom < minVerticalSpace && buttonRect.top > minVerticalSpace;

  return placeAbove
    ? { left, bottom: viewport.height - buttonRect.top + 8 }
    : { left, top: buttonRect.bottom + 8 };
}

export interface StopIdlePlan {
  targets: AgentEntry[];
  skippedBusy: AgentEntry[];
  skippedWhitelisted: AgentEntry[];
}

export function planStopIdleAgents(
  agents: AgentEntry[],
  statuses: Record<string, AgentStatus>,
  whitelistIds: readonly string[],
): StopIdlePlan {
  const whitelistSet = new Set(whitelistIds);
  const protectedPids = new Set(whitelistIds.flatMap((id) => statuses[id]?.pids ?? []));
  const targets: AgentEntry[] = [];
  const skippedBusy: AgentEntry[] = [];
  const skippedWhitelisted: AgentEntry[] = [];

  for (const agent of agents) {
    const status = statuses[agent.id];
    if (!status?.running) continue;
    if (whitelistSet.has(agent.id) || status.pids.some((pid) => protectedPids.has(pid))) {
      skippedWhitelisted.push(agent);
    } else if (status.activity !== 'idle' || !status.idle_token || !status.pids.length) {
      skippedBusy.push(agent);
    } else {
      targets.push(agent);
    }
  }

  return { targets, skippedBusy, skippedWhitelisted };
}

export function formatStopIdleSkipDetail(
  skippedBusyCount: number,
  skippedWhitelistCount: number,
): string {
  const parts: string[] = [];
  if (skippedBusyCount > 0) parts.push(`${skippedBusyCount} 个忙碌`);
  if (skippedWhitelistCount > 0) parts.push(`${skippedWhitelistCount} 个白名单`);
  return parts.join('、');
}
