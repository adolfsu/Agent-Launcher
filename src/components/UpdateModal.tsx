import { ArrowRight, Download, Sparkles, X } from 'lucide-react';
import { useEffect } from 'react';
import type { UpdateDownloadProgress, UpdateInfo, UpdateSource } from '../types/agent';

interface UpdateModalProps {
  update: UpdateInfo;
  fallbackNotice: string | null;
  busy: 'check' | 'install' | 'skip' | null;
  progress: UpdateDownloadProgress | null;
  error: string;
  onInstall: () => void;
  onSkip: () => void;
  onDismiss: () => void;
}

const sourceLabel = (source: UpdateSource) => (source === 'cnb' ? 'CNB' : 'GitHub');

function formatBytes(bytes: number): string {
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(0)} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function formatDate(raw: string): string | null {
  if (!raw) return null;
  const d = new Date(raw);
  if (Number.isNaN(d.getTime())) return null;
  return d.toLocaleDateString('zh-CN', { year: 'numeric', month: '2-digit', day: '2-digit' });
}

function describeProgress(progress: UpdateDownloadProgress | null): string {
  if (!progress) return '正在连接下载源…';
  if (progress.stage === 'restarting') return '校验通过，正在替换并重启启动器…';
  if (progress.stage === 'verifying') return '下载完成，正在校验文件完整性…';
  const pct = progress.percent ?? 0;
  const sizePart =
    progress.total && progress.total > 0
      ? ` (${formatBytes(progress.downloaded)} / ${formatBytes(progress.total)})`
      : '';
  return `${sourceLabel(progress.source)} · 正在下载 ${pct}%${sizePart}`;
}

export function UpdateModal({
  update,
  fallbackNotice,
  busy,
  progress,
  error,
  onInstall,
  onSkip,
  onDismiss,
}: UpdateModalProps) {
  const installing = busy === 'install';
  const skipping = busy === 'skip';
  const formattedDate = formatDate(update.pub_date);
  const percent =
    progress?.stage === 'verifying' || progress?.stage === 'restarting'
      ? 100
      : (progress?.percent ?? 0);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !installing) {
        onDismiss();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [installing, onDismiss]);

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="update-modal-title"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
    >
      <div className="theme-modal-surface animate-modal-spring w-full max-w-md rounded-2xl border border-slate-800 bg-slate-900 p-6 shadow-2xl">
        {/* Header */}
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2">
            <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-indigo-500/20 text-indigo-300 ring-1 ring-indigo-500/30">
              <Sparkles className="h-4 w-4" />
            </div>
            <h2 id="update-modal-title" className="text-base font-semibold text-slate-100">
              发现新版本
            </h2>
          </div>
          <button
            type="button"
            onClick={onDismiss}
            disabled={installing}
            aria-label="稍后再说"
            className="rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-800 hover:text-slate-200 disabled:opacity-40"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Version transition & source */}
        <div className="mt-4 flex flex-wrap items-center gap-2 rounded-xl border border-slate-800 bg-slate-950/60 px-3.5 py-2.5 text-xs">
          <span className="font-mono text-slate-400">v{update.current_version}</span>
          <ArrowRight className="h-3.5 w-3.5 text-slate-500" />
          <span className="font-mono font-semibold text-indigo-300">v{update.version}</span>
          <span className="ml-auto inline-flex items-center rounded-md border border-indigo-500/30 bg-indigo-500/15 px-2 py-0.5 text-[11px] font-medium text-indigo-300">
            {sourceLabel(update.source)} 源
          </span>
          {formattedDate && <span className="text-[11px] text-slate-500">{formattedDate}</span>}
        </div>

        {fallbackNotice && (
          <p className="mt-2.5 rounded-lg border border-amber-500/25 bg-amber-500/10 px-3 py-1.5 text-[11px] text-amber-200">
            {fallbackNotice}
          </p>
        )}

        {/* Release notes */}
        <div className="mt-4">
          <p className="text-[11px] font-medium text-slate-400">更新内容</p>
          <div className="mt-1.5 max-h-44 overflow-y-auto rounded-xl border border-slate-800/80 bg-slate-950/50 p-3 text-xs leading-relaxed whitespace-pre-wrap break-words text-slate-300">
            {update.notes.trim() || '本次更新包含常规改进与问题修复。'}
          </div>
        </div>

        {/* Progress */}
        {installing && (
          <div className="mt-4 space-y-2" aria-live="polite">
            <div className="flex items-center justify-between text-xs text-slate-300">
              <span>{describeProgress(progress)}</span>
            </div>
            <div className="h-2 w-full overflow-hidden rounded-full bg-slate-800">
              <div
                className="h-full rounded-full bg-indigo-500 transition-all duration-150"
                style={{ width: `${Math.max(percent, 2)}%` }}
              />
            </div>
          </div>
        )}

        {/* Error */}
        {error && (
          <p
            role="alert"
            className="mt-3 rounded-lg border border-rose-500/30 bg-rose-500/15 px-3 py-2 text-xs break-words text-rose-200"
          >
            {error}
          </p>
        )}

        {/* Actions */}
        <div className="mt-5 flex items-center justify-between gap-2 border-t border-slate-800 pt-4">
          <button
            type="button"
            onClick={onSkip}
            disabled={installing || skipping}
            className="rounded-xl px-2.5 py-2 text-xs text-slate-400 transition hover:bg-slate-800 hover:text-slate-200 disabled:opacity-40"
          >
            {skipping ? '正在跳过…' : '跳过此版本'}
          </button>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={onDismiss}
              disabled={installing}
              className="rounded-xl border border-slate-700 px-3.5 py-2 text-xs font-medium text-slate-300 transition hover:bg-slate-800 disabled:opacity-40"
            >
              稍后再说
            </button>
            <button
              type="button"
              onClick={onInstall}
              disabled={installing || skipping}
              className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-4 py-2 text-xs font-medium text-white transition hover:bg-indigo-500 disabled:opacity-50"
            >
              <Download className="h-3.5 w-3.5" />
              {installing ? '正在更新…' : error ? '重试更新' : '立即更新'}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
