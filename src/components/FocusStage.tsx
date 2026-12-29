import { EyeOff, Square } from 'lucide-react';
import { useEffect, useState } from 'react';
import { formatStopIdleSkipDetail } from '../utils/windowActions';
import type { SystemMemory } from '../types/agent';
import { memorySummary } from '../utils/workspace';

interface FocusStageProps {
  runningCount: number;
  confirmationKey: string;
  statusFailed: boolean;
  stoppableCount: number;
  skippedBusyCount: number;
  skippedWhitelistCount: number;
  totalMemoryMb: number;
  systemMemory: SystemMemory | null;
  hideShortcut?: string | null;
  hidingAll: boolean;
  stoppingAll: boolean;
  onHideAll: () => void;
  onStopAll: () => void;
}

export function FocusStage({
  runningCount,
  confirmationKey,
  statusFailed,
  stoppableCount,
  skippedBusyCount,
  skippedWhitelistCount,
  totalMemoryMb,
  systemMemory,
  hideShortcut = null,
  hidingAll,
  stoppingAll,
  onHideAll,
  onStopAll,
}: FocusStageProps) {
  const [confirmStopAll, setConfirmStopAll] = useState<string | null>(null);

  useEffect(() => {
    if (!confirmStopAll) return;
    const timer = setTimeout(() => setConfirmStopAll(null), 4000);
    return () => clearTimeout(timer);
  }, [confirmStopAll]);

  const effectiveConfirm = confirmStopAll === confirmationKey && stoppableCount > 0;
  const memory = memorySummary(systemMemory);
  const memLabel = totalMemoryMb >= 1024 ? `${(totalMemoryMb / 1024).toFixed(2)} GB` : `${totalMemoryMb} MB`;

  const skipDetail = formatStopIdleSkipDetail(skippedBusyCount, skippedWhitelistCount);
  const stopTitle = statusFailed
    ? '运行状态刷新失败，已暂停批量停止'
    : runningCount === 0
      ? '当前没有运行中的软件'
      : stoppableCount === 0
        ? `当前没有可停止的空闲软件（已保护：${skipDetail || '全部运行项'}）`
        : effectiveConfirm
          ? `再次点击立即停止 ${stoppableCount} 个空闲软件${skipDetail ? `（跳过 ${skipDetail}）` : ''}`
          : `仅停止 ${stoppableCount} 个空闲软件${skipDetail ? `（自动跳过 ${skipDetail}）` : ''}`;

  const handleStopClick = () => {
    if (stoppableCount === 0 || stoppingAll) return;
    if (!effectiveConfirm) {
      setConfirmStopAll(confirmationKey);
      return;
    }
    setConfirmStopAll(null);
    onStopAll();
  };

  return (
    <div className="spatial-bento @container flex h-[66px] shrink-0 flex-col justify-center gap-1 rounded-[20px] px-3.5 text-xs whitespace-nowrap tabular-nums">
      <div className="flex items-center gap-1 @[310px]:gap-1.5">
        <strong className="text-lg leading-none" style={{ color: 'var(--status-running)' }}>
          {runningCount}
        </strong>
        <span style={{ color: 'var(--text-muted)' }}>运行中</span>
        <span className="mx-0.5 h-3.5 w-px shrink-0" style={{ background: 'var(--divider)' }} />
        <span style={{ color: 'var(--text-muted)' }}>Agent</span>
        <strong className="text-xs @[310px]:text-[13px]" title="运行中的 Agent 合计占用内存">
          {statusFailed ? '—' : memLabel}
        </strong>
        <button
          type="button"
          disabled={hidingAll}
          onClick={onHideAll}
          title={hideShortcut ? `一键隐藏所有可见窗口 (${hideShortcut})` : '一键隐藏所有可见窗口'}
          className="spatial-pill ml-auto inline-flex cursor-pointer items-center gap-1 rounded-xl px-1.5 py-1 text-[11px] font-semibold transition @[310px]:px-2 @[310px]:text-xs disabled:cursor-not-allowed disabled:opacity-45"
        >
          <EyeOff className={`size-3.5 shrink-0 ${effectiveConfirm ? '' : 'hidden @[344px]:block'}`} />
          <span className={effectiveConfirm ? 'sr-only' : ''}>{hidingAll ? '隐藏中' : '全隐藏'}</span>
        </button>
        <button
          type="button"
          disabled={stoppingAll || stoppableCount === 0}
          onClick={handleStopClick}
          title={stopTitle}
          style={effectiveConfirm ? { color: 'var(--status-danger)' } : undefined}
          className={`inline-flex cursor-pointer items-center gap-1 rounded-xl px-1.5 py-1 text-[11px] font-semibold transition @[310px]:px-2 @[310px]:text-xs disabled:cursor-not-allowed disabled:opacity-45 ${
            effectiveConfirm
              ? 'border border-rose-500/60 bg-rose-500/15'
              : 'spatial-pill hover:!border-rose-400/45 hover:!bg-rose-500/15 hover:!text-rose-400'
          }`}
        >
          <Square className="hidden size-3 shrink-0 fill-current @[344px]:block" />
          <span>{stoppingAll ? '停止中' : effectiveConfirm ? `确认停${stoppableCount}个?` : '停空闲'}</span>
        </button>
      </div>
      <div
        className="flex items-center gap-2 text-[11px]"
        style={{ color: 'var(--text-muted)' }}
        title={
          memory
            ? `物理内存 · 已用 ${memory.used} GB，共 ${memory.total} GB（包含 Agent）`
            : '暂时无法读取系统内存'
        }
      >
        <span>系统内存</span>
        <span className="h-1 flex-1 overflow-hidden rounded-full" style={{ background: 'var(--divider)' }}>
          {memory && (
            <span
              className="block h-full rounded-full"
              style={{ width: `${memory.percent}%`, background: 'var(--status-proxy)' }}
            />
          )}
        </span>
        {memory ? (
          <>
            <span aria-label={`已用 ${memory.used} GB，总计 ${memory.total} GB`}>
              已用 <strong style={{ color: 'var(--text-primary)' }}>{memory.used}</strong> / {memory.total} GB
            </span>
            <span className="text-right font-semibold" style={{ color: 'var(--status-proxy)' }}>
              {memory.percent}%
            </span>
          </>
        ) : (
          <span>—</span>
        )}
      </div>
    </div>
  );
}
