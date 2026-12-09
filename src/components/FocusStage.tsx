import { EyeOff, Square } from 'lucide-react';
import { useEffect, useState } from 'react';
import { formatStopIdleSkipDetail } from '../utils/windowActions';

interface FocusStageProps {
  runningCount: number;
  stoppableCount: number;
  skippedBusyCount: number;
  skippedWhitelistCount: number;
  totalMemoryMb: number;
  hideShortcut?: string | null;
  hidingAll: boolean;
  stoppingAll: boolean;
  onHideAll: () => void;
  onStopAll: () => void;
}

export function FocusStage({
  runningCount,
  stoppableCount,
  skippedBusyCount,
  skippedWhitelistCount,
  totalMemoryMb,
  hideShortcut = null,
  hidingAll,
  stoppingAll,
  onHideAll,
  onStopAll,
}: FocusStageProps) {
  const [confirmStopAll, setConfirmStopAll] = useState(false);

  useEffect(() => {
    if (!confirmStopAll) return;
    const timer = setTimeout(() => setConfirmStopAll(false), 4000);
    return () => clearTimeout(timer);
  }, [confirmStopAll]);

  const effectiveConfirm = confirmStopAll && stoppableCount > 0;
  const memLabel =
    runningCount === 0
      ? '空闲'
      : totalMemoryMb >= 1024
        ? `${(totalMemoryMb / 1024).toFixed(2)} GB`
        : `${totalMemoryMb} MB`;

  const skipDetail = formatStopIdleSkipDetail(skippedBusyCount, skippedWhitelistCount);
  const stopTitle =
    runningCount === 0
      ? '当前没有运行中的软件'
      : stoppableCount === 0
        ? `当前没有可停止的空闲软件（已保护：${skipDetail || '全部运行项'}）`
        : effectiveConfirm
          ? `再次点击立即停止 ${stoppableCount} 个空闲软件${skipDetail ? `（跳过 ${skipDetail}）` : ''}`
          : `仅停止 ${stoppableCount} 个空闲软件${skipDetail ? `（自动跳过 ${skipDetail}）` : ''}`;

  const handleStopClick = () => {
    if (stoppableCount === 0 || stoppingAll) return;
    if (!effectiveConfirm) {
      setConfirmStopAll(true);
      return;
    }
    setConfirmStopAll(false);
    onStopAll();
  };

  return (
    <div className="spatial-bento flex h-[66px] shrink-0 items-center justify-between gap-2 rounded-[20px] px-3 py-2.5 lg:gap-3 lg:px-4">
      {/* Left: Live Running Count + Total Memory */}
      <div className="flex shrink-0 items-center gap-2 lg:gap-3">
        <div className="shrink-0">
          <div
            className="font-mono text-lg leading-none font-extrabold tabular-nums lg:text-xl"
            style={{ color: 'var(--status-running)' }}
          >
            {runningCount}
          </div>
          <div
            className="mt-1 text-[11px] whitespace-nowrap"
            style={{ color: 'var(--text-muted)' }}
          >
            运行中
          </div>
        </div>
        <div className="h-7 w-px shrink-0" style={{ background: 'var(--divider)' }} />
        <div className="shrink-0">
          <div
            className="font-mono text-[15px] leading-none font-bold whitespace-nowrap tabular-nums lg:text-lg"
            style={{ color: 'var(--text-primary)' }}
          >
            {memLabel}
          </div>
          <div
            className="mt-1 text-[11px] whitespace-nowrap"
            style={{ color: 'var(--text-muted)' }}
          >
            总内存占用
          </div>
        </div>
      </div>

      {/* Right: Quick Global Actions */}
      <div className="flex shrink-0 items-center gap-1.5">
        <button
          type="button"
          disabled={hidingAll}
          onClick={onHideAll}
          title={hideShortcut ? `一键隐藏所有可见窗口 (${hideShortcut})` : '一键隐藏所有可见窗口'}
          className="spatial-pill inline-flex cursor-pointer items-center gap-1 rounded-xl px-2 py-1.5 text-xs font-semibold whitespace-nowrap transition disabled:cursor-not-allowed disabled:opacity-45 lg:gap-1.5 lg:px-2.5"
        >
          <EyeOff className="h-3.5 w-3.5 shrink-0" />
          <span>{hidingAll ? '隐藏中' : '全隐藏'}</span>
        </button>
        <button
          type="button"
          disabled={stoppingAll || stoppableCount === 0}
          onClick={handleStopClick}
          title={stopTitle}
          style={effectiveConfirm ? { color: 'var(--status-danger)' } : undefined}
          className={`inline-flex cursor-pointer items-center gap-1 rounded-xl px-2 py-1.5 text-xs font-semibold whitespace-nowrap transition disabled:cursor-not-allowed disabled:opacity-45 lg:gap-1.5 lg:px-2.5 ${
            effectiveConfirm
              ? 'border border-rose-500/60 bg-rose-500/15'
              : 'spatial-pill hover:!border-rose-400/45 hover:!bg-rose-500/15 hover:!text-rose-400'
          }`}
        >
          <Square className="h-3 w-3 shrink-0 fill-current" />
          <span>
            {stoppingAll ? '停止中' : effectiveConfirm ? `确认停${stoppableCount}个?` : '停空闲'}
          </span>
        </button>
      </div>
    </div>
  );
}
