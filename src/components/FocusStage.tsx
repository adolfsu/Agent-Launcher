import { EyeOff, Square } from 'lucide-react';
import { useEffect, useState } from 'react';

interface FocusStageProps {
  runningCount: number;
  totalMemoryMb: number;
  hidingAll: boolean;
  stoppingAll: boolean;
  onHideAll: () => void;
  onStopAll: () => void;
}

export function FocusStage({
  runningCount,
  totalMemoryMb,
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

  const effectiveConfirm = confirmStopAll && runningCount > 0;
  const memLabel =
    runningCount === 0
      ? '空闲'
      : totalMemoryMb >= 1024
        ? `${(totalMemoryMb / 1024).toFixed(2)} GB`
        : `${totalMemoryMb} MB`;

  const handleStopClick = () => {
    if (runningCount === 0 || stoppingAll) return;
    if (!effectiveConfirm) {
      setConfirmStopAll(true);
      return;
    }
    setConfirmStopAll(false);
    onStopAll();
  };

  return (
    <div className="spatial-bento flex shrink-0 items-center justify-between gap-3 rounded-[20px] px-4 py-3">
      {/* Left: Live Running Count + Total Memory */}
      <div className="flex min-w-0 items-center gap-3">
        <div>
          <div className="font-mono text-xl leading-none font-extrabold text-emerald-500 tabular-nums">
            {runningCount}
          </div>
          <div className="mt-1 text-[11px]" style={{ color: 'var(--text-muted)' }}>
            运行中
          </div>
        </div>
        <div className="h-7 w-px shrink-0" style={{ background: 'var(--divider)' }} />
        <div className="min-w-0">
          <div
            className="truncate font-mono text-lg leading-none font-bold tabular-nums"
            style={{ color: 'var(--text-primary)' }}
          >
            {memLabel}
          </div>
          <div className="mt-1 text-[11px]" style={{ color: 'var(--text-muted)' }}>
            总内存占用
          </div>
        </div>
      </div>

      {/* Right: Quick Global Actions */}
      <div className="flex shrink-0 items-center gap-1.5">
        <button
          type="button"
          disabled={hidingAll || runningCount === 0}
          onClick={onHideAll}
          title="一键隐藏所有运行中的窗口"
          className="spatial-pill inline-flex cursor-pointer items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-xs font-semibold transition disabled:cursor-not-allowed disabled:opacity-45"
        >
          <EyeOff className="h-3.5 w-3.5" />
          <span>{hidingAll ? '隐藏中' : '全隐藏'}</span>
        </button>
        <button
          type="button"
          disabled={stoppingAll || runningCount === 0}
          onClick={handleStopClick}
          title={effectiveConfirm ? '再次点击立即停止全部运行中的软件' : '一键停止所有运行中的软件'}
          className={`inline-flex cursor-pointer items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-xs font-semibold transition disabled:cursor-not-allowed disabled:opacity-45 ${
            effectiveConfirm
              ? 'border border-rose-500/60 bg-rose-500/20 text-rose-400'
              : 'spatial-pill hover:!border-rose-400/45 hover:!bg-rose-500/15 hover:!text-rose-400'
          }`}
        >
          <Square className="h-3 w-3 fill-current" />
          <span>{stoppingAll ? '停止中' : effectiveConfirm ? '确认全停?' : '全停止'}</span>
        </button>
      </div>
    </div>
  );
}
