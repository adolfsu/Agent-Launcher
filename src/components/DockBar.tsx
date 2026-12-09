import { Check, Pin, SlidersHorizontal, X } from 'lucide-react';
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { AgentEntry, AgentStatus } from '../types/agent';
import {
  computeDockTooltipPosition,
  getDockStateLabel,
  getDockStatusBadge,
  type DockStatusTone,
} from '../utils/windowActions';
import { AgentIconAvatar } from './AgentIconAvatar';

interface DockBarProps {
  agents: AgentEntry[];
  statuses: Record<string, AgentStatus>;
  getIcon: (agent: AgentEntry) => { src: string; inherited: boolean } | null;
  busyIds: Record<string, boolean>;
  onPrimaryClick: (agent: AgentEntry) => void;
  onSecondaryClick: (agent: AgentEntry) => void;
  onTogglePin: (agent: AgentEntry) => Promise<void> | void;
}

type TooltipSource = 'pointer' | 'focus';

interface TooltipState {
  id: string;
  source: TooltipSource;
  left: number;
  top?: number;
  bottom?: number;
}

const TONE_COLOR: Record<DockStatusTone, string> = {
  busy: 'var(--status-busy)',
  running: 'var(--status-running)',
  hidden: 'var(--status-hidden)',
  stopped: 'var(--text-muted)',
};

export function DockBar({
  agents,
  statuses,
  getIcon,
  busyIds,
  onPrimaryClick,
  onSecondaryClick,
  onTogglePin,
}: DockBarProps) {
  const [managing, setManaging] = useState(false);
  const [pendingUnpinIds, setPendingUnpinIds] = useState<Record<string, boolean>>({});
  const [tooltip, setTooltip] = useState<TooltipState | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const buttonRefs = useRef<Map<string, HTMLButtonElement>>(new Map());
  const pendingUnpinRef = useRef<Set<string>>(new Set());
  const tooltipMetaRef = useRef<{ id: string; source: TooltipSource } | null>(null);
  const mountedRef = useRef(true);
  const rafRef = useRef<number | null>(null);

  const isManaging = managing && agents.length > 0;
  const hasAgents = agents.length > 0;
  const agentsOrderKey = agents.map((a) => a.id).join('|');
  const tooltipId = tooltip?.id ?? null;
  const tooltipSource = tooltip?.source ?? null;

  // Reset managing mode & tooltip whenever the pinned list becomes empty from any source.
  if (managing && !hasAgents) {
    setManaging(false);
  }
  if (tooltip !== null && !hasAgents) {
    setTooltip(null);
  }

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (rafRef.current !== null) cancelAnimationFrame(rafRef.current);
    };
  }, []);

  const clearTooltip = useCallback(() => {
    tooltipMetaRef.current = null;
    setTooltip(null);
  }, []);

  useEffect(() => {
    if (!hasAgents) {
      tooltipMetaRef.current = null;
    }
  }, [hasAgents]);

  const syncTooltipFor = useCallback((id: string, source: TooltipSource) => {
    const btn = buttonRefs.current.get(id);
    if (!btn) {
      if (tooltipMetaRef.current?.id === id) tooltipMetaRef.current = null;
      setTooltip((prev) => (prev?.id === id ? null : prev));
      return;
    }

    const pos = computeDockTooltipPosition(
      btn.getBoundingClientRect(),
      { width: window.innerWidth, height: window.innerHeight },
      scrollRef.current?.getBoundingClientRect(),
    );

    if (!pos) {
      if (tooltipMetaRef.current?.id === id) tooltipMetaRef.current = null;
      setTooltip((prev) => (prev?.id === id ? null : prev));
      return;
    }

    tooltipMetaRef.current = { id, source };
    setTooltip((prev) => {
      if (
        prev &&
        prev.id === id &&
        prev.source === source &&
        prev.left === pos.left &&
        prev.top === pos.top &&
        prev.bottom === pos.bottom
      ) {
        return prev;
      }
      return { id, source, ...pos };
    });
  }, []);

  // Re-anchor active tooltip if status polling reorders the pinned strip.
  useLayoutEffect(() => {
    if (!tooltipId || !tooltipSource) return;
    const btn = buttonRefs.current.get(tooltipId);
    if (!btn) {
      clearTooltip();
      return;
    }
    if (tooltipSource === 'pointer' && !btn.matches(':hover')) {
      clearTooltip();
      return;
    }
    syncTooltipFor(tooltipId, tooltipSource);
  }, [agentsOrderKey, tooltipId, tooltipSource, syncTooltipFor, clearTooltip]);

  useEffect(() => {
    if (!hasAgents) return;
    const el = scrollRef.current;
    if (!el) return;

    const handleWheel = (e: WheelEvent) => {
      if (el.scrollWidth <= el.clientWidth + 1) return;
      if (Math.abs(e.deltaY) <= Math.abs(e.deltaX)) return;
      e.preventDefault();
      el.scrollLeft += e.deltaY;
      if (tooltipMetaRef.current?.source === 'pointer') {
        clearTooltip();
      }
    };

    el.addEventListener('wheel', handleWheel, { passive: false });
    return () => el.removeEventListener('wheel', handleWheel);
  }, [hasAgents, clearTooltip]);

  useEffect(() => {
    if (!tooltipId || !tooltipSource) return;
    const onResize = () => {
      const active = tooltipMetaRef.current;
      if (active?.source === 'focus') {
        syncTooltipFor(active.id, 'focus');
      } else {
        clearTooltip();
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') clearTooltip();
    };
    window.addEventListener('resize', onResize);
    window.addEventListener('blur', clearTooltip);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('resize', onResize);
      window.removeEventListener('blur', clearTooltip);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [tooltipId, tooltipSource, syncTooltipFor, clearTooltip]);

  const handleStripScroll = () => {
    const active = tooltipMetaRef.current;
    if (!active) return;
    if (active.source === 'pointer') {
      clearTooltip();
      return;
    }
    syncTooltipFor(active.id, 'focus');
    if (rafRef.current !== null) cancelAnimationFrame(rafRef.current);
    rafRef.current = requestAnimationFrame(() => {
      rafRef.current = null;
      const latest = tooltipMetaRef.current;
      if (latest?.id === active.id && latest.source === 'focus') {
        syncTooltipFor(active.id, 'focus');
      }
    });
  };

  const handleUnpinClick = async (agent: AgentEntry) => {
    if (pendingUnpinRef.current.has(agent.id) || busyIds[agent.id]) return;
    pendingUnpinRef.current.add(agent.id);
    setPendingUnpinIds((prev) => ({ ...prev, [agent.id]: true }));
    try {
      await Promise.resolve(onTogglePin(agent));
    } finally {
      pendingUnpinRef.current.delete(agent.id);
      if (mountedRef.current) {
        setPendingUnpinIds((prev) => {
          const next = { ...prev };
          delete next[agent.id];
          return next;
        });
      }
    }
  };

  const hoveredAgent = tooltip ? agents.find((a) => a.id === tooltip.id) ?? null : null;
  const hoveredStatus = hoveredAgent ? statuses[hoveredAgent.id] : undefined;
  const statusBadge = hoveredAgent ? getDockStatusBadge(hoveredStatus) : null;

  return (
    <div
      aria-label="常用快捷栏"
      className="spatial-bento flex h-[66px] shrink-0 items-center gap-3 rounded-[20px] px-4 py-1.5"
    >
      {/* Left Label */}
      <div className="flex shrink-0 items-center gap-1.5">
        <Pin className="h-3.5 w-3.5 text-indigo-400" />
        <span className="text-xs font-semibold whitespace-nowrap" style={{ color: 'var(--text-primary)' }}>
          常用
        </span>
        {agents.length > 0 && (
          <span
            className="rounded-md px-1.5 py-0.5 font-mono text-[10px]"
            style={{ background: 'var(--pill-bg)', color: 'var(--text-muted)' }}
          >
            {agents.length}
          </span>
        )}
      </div>

      <div className="h-6 w-px shrink-0" style={{ background: 'var(--divider)' }} />

      {/* Center: Minimal Icon-Only Strip or Empty Guide */}
      {agents.length === 0 ? (
        <p className="min-w-0 flex-1 truncate text-xs" style={{ color: 'var(--text-subtle)' }}>
          还没有钉选常用软件 · 点击下方卡片右上角「···」即可钉选到这里
        </p>
      ) : (
        <>
          <div
            ref={scrollRef}
            onScroll={handleStripScroll}
            className="dock-scroll flex min-w-0 flex-1 items-center gap-2 overflow-x-auto px-0.5 py-1"
          >
            {agents.map((agent) => {
              const status = statuses[agent.id];
              const running = status?.running ?? false;
              const busy = running && status?.activity === 'busy';
              const isActionBusy = Boolean(busyIds[agent.id]) || Boolean(pendingUnpinIds[agent.id]);
              const stateLabel = getDockStateLabel(status);
              const ariaLabel = isManaging
                ? `取消钉选 ${agent.name}`
                : `${agent.name} — ${stateLabel}`;

              return (
                <button
                  key={agent.id}
                  ref={(node) => {
                    if (node) {
                      buttonRefs.current.set(agent.id, node);
                    } else {
                      buttonRefs.current.delete(agent.id);
                    }
                  }}
                  type="button"
                  disabled={isActionBusy}
                  onClick={() => {
                    clearTooltip();
                    if (isManaging) {
                      void handleUnpinClick(agent);
                    } else {
                      onPrimaryClick(agent);
                    }
                  }}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    clearTooltip();
                    if (!isManaging) onSecondaryClick(agent);
                  }}
                  onMouseEnter={() => syncTooltipFor(agent.id, 'pointer')}
                  onMouseLeave={() => {
                    if (tooltipMetaRef.current?.id === agent.id && tooltipMetaRef.current.source === 'pointer') {
                      clearTooltip();
                    }
                  }}
                  onFocus={() => {
                    syncTooltipFor(agent.id, 'focus');
                    if (rafRef.current !== null) cancelAnimationFrame(rafRef.current);
                    rafRef.current = requestAnimationFrame(() => {
                      rafRef.current = null;
                      const latest = tooltipMetaRef.current;
                      if (latest?.id === agent.id && latest.source === 'focus') {
                        syncTooltipFor(agent.id, 'focus');
                      }
                    });
                  }}
                  onBlur={() => {
                    if (tooltipMetaRef.current?.id === agent.id) {
                      clearTooltip();
                    }
                  }}
                  aria-label={ariaLabel}
                  data-state={busy ? 'busy' : running ? 'running' : 'stopped'}
                  className={`spatial-tile relative flex h-11 w-11 shrink-0 cursor-pointer items-center justify-center rounded-2xl disabled:cursor-not-allowed disabled:opacity-50 ${
                    isManaging ? 'hover:!border-rose-400/60 hover:!bg-rose-500/15' : ''
                  }`}
                >
                  <AgentIconAvatar
                    agent={agent}
                    status={status}
                    icon={getIcon(agent)}
                    size="sm"
                    showBadgeTitles={false}
                  />
                  {isManaging && (
                    <span
                      aria-hidden="true"
                      className="absolute -top-0.5 -right-0.5 flex h-4 w-4 items-center justify-center rounded-full bg-rose-500 text-white shadow-sm"
                    >
                      <X className="h-2.5 w-2.5" />
                    </span>
                  )}
                </button>
              );
            })}
          </div>

          {/* Right: Lightweight Unpin Toggle */}
          <button
            type="button"
            onClick={() => {
              clearTooltip();
              setManaging((prev) => !prev);
            }}
            title={isManaging ? '退出整理模式' : '整理常用（单击图标即可取消钉选）'}
            aria-label={isManaging ? '完成整理' : '整理常用'}
            className={`inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-xl px-2.5 py-1.5 text-xs font-medium whitespace-nowrap transition ${
              isManaging ? 'spatial-pill-active' : 'spatial-pill'
            }`}
          >
            {isManaging ? (
              <>
                <Check className="h-3.5 w-3.5" />
                <span>完成</span>
              </>
            ) : (
              <>
                <SlidersHorizontal className="h-3 w-3" />
                <span className="hidden xl:inline">整理</span>
              </>
            )}
          </button>
        </>
      )}

      {/* Instant Portal Hover / Focus Tooltip */}
      {tooltip &&
        hoveredAgent &&
        statusBadge &&
        createPortal(
          <div
            role="tooltip"
            style={{
              position: 'fixed',
              left: tooltip.left,
              top: tooltip.top,
              bottom: tooltip.bottom,
              transform: 'translateX(-50%)',
              background: 'var(--surface-popover)',
              borderColor: 'var(--bento-border)',
              color: 'var(--text-primary)',
            }}
            className="pointer-events-none z-50 w-max max-w-[288px] rounded-xl border px-3 py-2 text-left shadow-2xl backdrop-blur-xl"
          >
            <div className="text-xs leading-snug font-semibold break-words whitespace-normal">
              {hoveredAgent.name}
            </div>
            <div className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-0.5">
              <span
                className="font-mono text-[11px] font-semibold tabular-nums"
                style={{ color: TONE_COLOR[statusBadge.tone] }}
              >
                {statusBadge.label}
              </span>
              <span className="text-[11px] leading-snug whitespace-normal" style={{ color: 'var(--text-subtle)' }}>
                {isManaging ? '单击图标即可取消钉选' : getDockStateLabel(hoveredStatus)}
              </span>
            </div>
          </div>,
          document.body,
        )}
    </div>
  );
}
