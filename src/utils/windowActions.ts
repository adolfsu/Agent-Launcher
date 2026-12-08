import type { AgentEntry, AgentStatus } from '../types/agent';

export type PrimaryActionKind = 'restore' | 'activate' | 'start' | 'background_only';
export type SecondaryActionKind = 'hide' | 'restore' | 'none';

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
