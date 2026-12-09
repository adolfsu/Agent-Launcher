import { Activity, Eye, EyeOff, RotateCw, ShieldCheck, Square } from 'lucide-react';
import type { AgentEntry, AgentStatus } from '../types/agent';
import { AgentIconAvatar } from './AgentIconAvatar';

interface ActiveQueuePanelProps {
  runningAgents: AgentEntry[];
  whitelistIds: Set<string>;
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
  whitelistIds,
  statuses,
  getIcon,
  busyIds,
  onPrimaryClick,
  onSecondaryClick,
  onWindow,
  onRestart,
  onStop,
}: ActiveQueuePanelProps) {
  const busyCount = runningAgents.filter((a) => statuses[a.id]?.activity === 'busy').length;

  return (
    <div className="spatial-bento flex min-h-0 flex-1 flex-col rounded-[20px] p-3.5">
      <div className="mb-3 flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5">
          <Activity className="h-3.5 w-3.5" style={{ color: 'var(--status-running)' }} />
          <h2 className="text-xs font-semibold" style={{ color: 'var(--text-primary)' }}>
            运行队列
          </h2>
          <span
            className="rounded-md px-1.5 py-0.5 font-mono text-[10px]"
            style={{ background: 'var(--pill-bg)', color: 'var(--text-muted)' }}
          >
            {runningAgents.length}
          </span>
          {busyCount > 0 && (
            <span
              className="rounded-md px-1.5 py-0.5 font-mono text-[10px] font-semibold"
              style={{
                background: 'var(--status-busy-badge-bg)',
                color: 'var(--status-busy)',
              }}
            >
              {busyCount} 忙碌
            </span>
          )}
        </div>

        <span className="text-[11px]" style={{ color: 'var(--text-subtle)' }}>
          点击唤起 · 右侧隐/重/关
        </span>
      </div>

      {runningAgents.length === 0 ? (
        <div className="flex flex-1 flex-col items-center justify-center px-4 py-8 text-center">
          <p className="text-xs font-medium" style={{ color: 'var(--text-muted)' }}>
            当前没有运行中的软件
          </p>
          <p className="mt-1 text-[11px]" style={{ color: 'var(--text-subtle)' }}>
            单击右侧常用图标，或双击右侧软件卡片即可启动
          </p>
        </div>
      ) : (
        <div className="flex-1 space-y-1.5 overflow-y-auto pr-1">
          {runningAgents.map((agent) => {
            const st = statuses[agent.id];
            const isBusy = st?.activity === 'busy';
            const windowState = st?.window_state ?? 'none';
            const isActionBusy = Boolean(busyIds[agent.id]);
            const isWhitelisted = whitelistIds.has(agent.id);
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
                    <div className="flex items-center gap-1.5">
                      <span
                        className="truncate text-xs font-semibold"
                        style={{ color: 'var(--text-primary)' }}
                      >
                        {agent.name}
                      </span>
                      {isWhitelisted && (
                        <span
                          title="已在停空闲白名单中（点击「停空闲」时自动跳过）"
                          className="inline-flex shrink-0 items-center"
                          style={{ color: 'var(--status-running)' }}
                        >
                          <ShieldCheck className="h-3.5 w-3.5" />
                        </span>
                      )}
                    </div>
                    <div className="mt-0.5 flex items-center gap-1.5 text-[11px]">
                      <span
                        className="font-medium"
                        style={{
                          color: isBusy
                            ? 'var(--status-busy)'
                            : windowState === 'hidden'
                              ? 'var(--status-hidden)'
                              : 'var(--status-running)',
                        }}
                      >
                        {isBusy ? '忙碌中' : windowState === 'hidden' ? '后台隐藏' : '运行中'}
                      </span>
                      <span
                        className="font-mono text-[10px] tabular-nums"
                        style={{ color: 'var(--text-muted)' }}
                      >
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
      )}
    </div>
  );
}
