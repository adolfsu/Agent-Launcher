import { Activity, Eye, EyeOff, Pin, RotateCw, Square } from 'lucide-react';
import { useState } from 'react';
import type { AgentEntry, AgentStatus } from '../types/agent';
import { getDockStateLabel } from '../utils/windowActions';
import { AgentIconAvatar } from './AgentIconAvatar';

interface ActiveQueuePanelProps {
  runningAgents: AgentEntry[];
  pinnedAgents: AgentEntry[];
  statuses: Record<string, AgentStatus>;
  getIcon: (agent: AgentEntry) => { src: string; inherited: boolean } | null;
  busyIds: Record<string, boolean>;
  onPrimaryClick: (agent: AgentEntry) => void;
  onSecondaryClick: (agent: AgentEntry) => void;
  onWindow: (agent: AgentEntry, show: boolean) => void;
  onRestart: (agent: AgentEntry) => void;
  onStop: (agent: AgentEntry, force: boolean) => void;
}

export function ActiveQueuePanel({
  runningAgents,
  pinnedAgents,
  statuses,
  getIcon,
  busyIds,
  onPrimaryClick,
  onSecondaryClick,
  onWindow,
  onRestart,
  onStop,
}: ActiveQueuePanelProps) {
  const [subTab, setSubTab] = useState<'running' | 'pinned'>('running');

  const effectiveTab =
    subTab === 'running' && runningAgents.length === 0 && pinnedAgents.length > 0
      ? 'pinned'
      : subTab;

  return (
    <div className="spatial-bento flex min-h-0 flex-1 flex-col rounded-[20px] p-3.5">
      <div className="mb-3 flex items-center justify-between gap-2">
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => setSubTab('running')}
            className={`inline-flex cursor-pointer items-center gap-1.5 rounded-full px-2.5 py-1 text-xs font-medium transition ${
              effectiveTab === 'running' ? 'spatial-pill-active' : 'spatial-pill'
            }`}
          >
            <Activity className="h-3 w-3" />
            <span>运行队列</span>
            <span className="font-mono text-[10px] opacity-80">{runningAgents.length}</span>
          </button>
          <button
            type="button"
            onClick={() => setSubTab('pinned')}
            className={`inline-flex cursor-pointer items-center gap-1.5 rounded-full px-2.5 py-1 text-xs font-medium transition ${
              effectiveTab === 'pinned' ? 'spatial-pill-active' : 'spatial-pill'
            }`}
          >
            <Pin className="h-3 w-3" />
            <span>常用</span>
            <span className="font-mono text-[10px] opacity-80">{pinnedAgents.length}</span>
          </button>
        </div>

        <span className="text-[11px]" style={{ color: 'var(--text-subtle)' }}>
          {effectiveTab === 'running' ? '右侧一键隐/重启/关' : '单击即启 / 唤起'}
        </span>
      </div>

      {effectiveTab === 'running' ? (
        runningAgents.length === 0 ? (
          <div className="flex flex-1 flex-col items-center justify-center py-8 text-center">
            <p className="text-xs font-medium" style={{ color: 'var(--text-muted)' }}>
              当前没有正在运行的 Agent
            </p>
            <p className="mt-1 text-[11px]" style={{ color: 'var(--text-subtle)' }}>
              悬停右侧任意图标点击「一键启动」或双击即可运行
            </p>
          </div>
        ) : (
          <div className="flex-1 space-y-1.5 overflow-y-auto pr-1">
            {runningAgents.map((agent) => {
              const st = statuses[agent.id];
              const isBusy = st?.activity === 'busy';
              const windowState = st?.window_state ?? 'none';
              const isActionBusy = Boolean(busyIds[agent.id]);
              return (
                <div
                  key={agent.id}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    onSecondaryClick(agent);
                  }}
                  className={`flex items-center justify-between gap-2 rounded-2xl border px-2.5 py-2 transition ${
                    isActionBusy ? 'opacity-60' : ''
                  }`}
                  style={{
                    background: 'var(--tile-bg)',
                    borderColor: 'var(--tile-border)',
                  }}
                >
                  <button
                    type="button"
                    disabled={isActionBusy}
                    onClick={() => onPrimaryClick(agent)}
                    title={`${agent.name} — 点击唤起/恢复窗口，右键隐藏/恢复`}
                    className="flex min-w-0 flex-1 cursor-pointer items-center gap-2.5 text-left"
                  >
                    <AgentIconAvatar agent={agent} status={st} icon={getIcon(agent)} size="sm" />
                    <div className="min-w-0">
                      <div
                        className="truncate text-xs font-semibold"
                        style={{ color: 'var(--text-primary)' }}
                      >
                        {agent.name}
                      </div>
                      <div className="mt-0.5 flex items-center gap-1.5 text-[11px]">
                        <span className={isBusy ? 'font-medium text-amber-500' : 'font-medium text-emerald-500'}>
                          {isBusy ? '忙碌中' : windowState === 'hidden' ? '后台隐藏' : '运行中'}
                        </span>
                        <span className="font-mono text-[10px] tabular-nums" style={{ color: 'var(--text-muted)' }}>
                          {st?.memory_mb ?? 0} MB
                        </span>
                      </div>
                    </div>
                  </button>

                  {/* 1-Click Hide / Restart / Stop Buttons */}
                  <div className="flex shrink-0 items-center gap-1">
                    {windowState !== 'none' && (
                      <button
                        type="button"
                        disabled={isActionBusy}
                        onClick={() => onWindow(agent, windowState === 'hidden')}
                        title={windowState === 'hidden' ? '恢复显示窗口' : '隐藏窗口'}
                        aria-label={windowState === 'hidden' ? '恢复显示窗口' : '隐藏窗口'}
                        className="spatial-pill flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg transition hover:!border-indigo-400/45 hover:!bg-indigo-500/15 hover:!text-indigo-400 disabled:opacity-45"
                      >
                        {windowState === 'hidden' ? (
                          <Eye className="h-3.5 w-3.5" />
                        ) : (
                          <EyeOff className="h-3.5 w-3.5" />
                        )}
                      </button>
                    )}
                    <button
                      type="button"
                      disabled={isActionBusy}
                      onClick={() => onRestart(agent)}
                      title={`重启 ${agent.name}`}
                      aria-label={`重启 ${agent.name}`}
                      className="spatial-pill flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg transition hover:!border-sky-400/45 hover:!bg-sky-500/15 hover:!text-sky-400 disabled:opacity-45"
                    >
                      <RotateCw className="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      disabled={isActionBusy}
                      onClick={() => onStop(agent, false)}
                      title={`关闭 ${agent.name}`}
                      aria-label={`关闭 ${agent.name}`}
                      className="spatial-pill flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg transition hover:!border-rose-400/45 hover:!bg-rose-500/15 hover:!text-rose-400 disabled:opacity-45"
                    >
                      <Square className="h-3 w-3 fill-current" />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        )
      ) : pinnedAgents.length === 0 ? (
        <div className="flex flex-1 flex-col items-center justify-center py-8 text-center">
          <p className="text-xs font-medium" style={{ color: 'var(--text-muted)' }}>
            还没有钉选常用软件
          </p>
          <p className="mt-1 text-[11px]" style={{ color: 'var(--text-subtle)' }}>
            在右侧卡片右上角「···」菜单里点击「钉选到常用」
          </p>
        </div>
      ) : (
        <div className="grid flex-1 grid-cols-3 content-start gap-2 overflow-y-auto pr-1">
          {pinnedAgents.map((agent) => {
            const st = statuses[agent.id];
            const stateLabel = getDockStateLabel(st);
            return (
              <button
                key={agent.id}
                type="button"
                disabled={Boolean(busyIds[agent.id])}
                onClick={() => onPrimaryClick(agent)}
                onContextMenu={(e) => {
                  e.preventDefault();
                  onSecondaryClick(agent);
                }}
                title={`${agent.name} — ${stateLabel}（左键唤起/启动，右键隐藏/恢复）`}
                className="spatial-tile flex cursor-pointer flex-col items-center gap-1.5 rounded-2xl p-2.5 text-center disabled:opacity-50"
                data-state={st?.running ? (st.activity === 'busy' ? 'busy' : 'running') : 'stopped'}
              >
                <AgentIconAvatar agent={agent} status={st} icon={getIcon(agent)} size="sm" />
                <span
                  className="w-full truncate text-[11px] font-medium"
                  style={{ color: 'var(--text-primary)' }}
                >
                  {agent.name}
                </span>
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
