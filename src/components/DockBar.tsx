import { Pin } from 'lucide-react';
import type { AgentEntry, AgentStatus } from '../types/agent';
import { AgentIconAvatar } from './AgentIconAvatar';

interface DockBarProps {
  agents: AgentEntry[];
  statuses: Record<string, AgentStatus>;
  getIcon: (agent: AgentEntry) => { src: string; inherited: boolean } | null;
  busyIds: Record<string, boolean>;
  onPrimaryClick: (agent: AgentEntry) => void;
  onSecondaryClick: (agent: AgentEntry) => void;
}

export function DockBar({
  agents,
  statuses,
  getIcon,
  busyIds,
  onPrimaryClick,
  onSecondaryClick,
}: DockBarProps) {
  if (agents.length === 0) return null;

  return (
    <div className="border-b border-slate-800/70 bg-slate-950/75 px-5 py-2">
      <div className="mx-auto flex max-w-6xl items-center gap-2 overflow-x-auto">
        <span className="inline-flex shrink-0 items-center gap-1 rounded-md bg-slate-900 px-2 py-1 text-[11px] font-medium text-slate-400 ring-1 ring-slate-800">
          <Pin className="h-3 w-3 text-indigo-400" />
          常用
        </span>

        <div className="flex items-center gap-1.5">
          {agents.map((agent) => {
            const status = statuses[agent.id];
            const running = status?.running ?? false;
            const busy = running && status?.activity === 'busy';
            const windowState = status?.window_state ?? 'none';
            const isActionBusy = Boolean(busyIds[agent.id]);
            const stateLabel = !running
              ? '未启动 · 左键启动'
              : windowState === 'hidden'
                ? '窗口已隐藏 · 左键激活'
                : windowState === 'visible'
                  ? `${busy ? '任务运行中' : '运行中（空闲）'} · 左键激活 / 右键隐藏`
                  : `${busy ? '后台忙碌' : '后台运行中'}`;

            return (
              <button
                key={agent.id}
                type="button"
                disabled={isActionBusy}
                onClick={() => onPrimaryClick(agent)}
                onContextMenu={(e) => {
                  e.preventDefault();
                  onSecondaryClick(agent);
                }}
                title={`${agent.name} — ${stateLabel}`}
                aria-label={`${agent.name} — ${stateLabel}`}
                className={`group relative flex shrink-0 items-center justify-center rounded-xl border p-1 transition hover:scale-[1.05] active:scale-[0.96] ${
                  running
                    ? busy
                      ? 'border-amber-500/40 bg-amber-500/10 hover:border-amber-400/60 hover:bg-amber-500/15'
                      : 'border-emerald-500/35 bg-slate-900/90 hover:border-emerald-400/55 hover:bg-slate-800/90'
                    : 'border-slate-800/80 bg-slate-900/50 hover:border-slate-700 hover:bg-slate-800/80'
                } disabled:opacity-50`}
              >
                <AgentIconAvatar
                  agent={agent}
                  status={status}
                  icon={getIcon(agent)}
                  size="sm"
                />
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}
