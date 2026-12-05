import { Download, RefreshCw, Sparkles } from 'lucide-react';
import type { useLauncherUpdates } from '../hooks/useLauncherUpdates';
import type { UpdateDownloadProgress, UpdateSource } from '../types/agent';

const sourceLabel = (source: UpdateSource) => (source === 'cnb' ? 'CNB' : 'GitHub');

function describeProgress(progress: UpdateDownloadProgress | null): string {
  if (!progress) return '正在连接下载源…';
  if (progress.stage === 'restarting') return '正在替换并重启启动器…';
  if (progress.stage === 'verifying') return '正在校验下载文件…';
  return `${sourceLabel(progress.source)} · 正在下载 ${progress.percent ?? 0}%`;
}

export function LauncherUpdates({
  state,
  autoCheck,
  setAutoCheck,
}: {
  state: ReturnType<typeof useLauncherUpdates>;
  autoCheck: boolean;
  setAutoCheck: (v: boolean) => void;
}) {
  const { available, busy, progress } = state;
  const installing = busy === 'install';
  const percent =
    progress?.stage === 'verifying' || progress?.stage === 'restarting'
      ? 100
      : (progress?.percent ?? 0);

  return (
    <section
      aria-label="版本与更新"
      className="rounded-xl border border-slate-800 bg-slate-950/60 p-4"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <h3 className="text-sm font-medium text-slate-100">版本与更新</h3>
          {state.version && (
            <span className="rounded-md border border-slate-700/80 bg-slate-900 px-1.5 py-0.5 font-mono text-[11px] text-slate-300">
              v{state.version}
            </span>
          )}
        </div>
        <button
          type="button"
          disabled={!!busy}
          onClick={state.manualCheck}
          className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-xs font-medium text-slate-200 transition hover:border-indigo-500/50 hover:bg-slate-800 disabled:opacity-50"
        >
          <RefreshCw className={`h-3.5 w-3.5 ${busy === 'check' ? 'animate-spin' : ''}`} />
          {busy === 'check' ? '正在检查…' : '检查更新'}
        </button>
      </div>

      <div className="mt-3 flex items-center justify-between gap-4 border-t border-slate-800/70 pt-3">
        <div>
          <span id="autocheck-label" className="text-xs font-medium text-slate-200">
            启动时自动检查更新
          </span>
          <p id="autocheck-desc" className="mt-0.5 text-[11px] text-slate-500">
            优先从 CNB 拉取，失败自动回退 GitHub；点击“保存设置”后生效。
          </p>
        </div>
        <button
          type="button"
          role="switch"
          aria-checked={autoCheck}
          aria-labelledby="autocheck-label"
          aria-describedby="autocheck-desc"
          disabled={installing}
          onClick={() => setAutoCheck(!autoCheck)}
          className={`relative inline-flex h-6 w-11 shrink-0 rounded-full transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-400 disabled:opacity-50 ${
            autoCheck ? 'bg-indigo-600' : 'bg-slate-700'
          }`}
        >
          <span
            className={`mt-0.5 h-5 w-5 rounded-full bg-white shadow transition-transform ${
              autoCheck ? 'translate-x-5' : 'translate-x-0.5'
            }`}
          />
        </button>
      </div>

      {available && (
        <div className="mt-3 rounded-xl border border-indigo-500/30 bg-indigo-500/10 p-3 text-xs">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <p className="inline-flex items-center gap-1.5 font-medium text-indigo-200">
              <Sparkles className="h-3.5 w-3.5 text-indigo-300" />
              发现新版本 v{available.version}
              <span className="font-normal text-slate-400">· {sourceLabel(available.source)}</span>
            </p>
            <button
              type="button"
              onClick={state.openPrompt}
              disabled={installing}
              className="text-[11px] text-indigo-300 underline-offset-2 hover:underline disabled:opacity-50"
            >
              查看详情
            </button>
          </div>
          {available.notes.trim() && (
            <p className="mt-1.5 line-clamp-2 whitespace-pre-wrap break-words text-[11px] text-slate-300">
              {available.notes.trim()}
            </p>
          )}
          <div className="mt-2.5 flex flex-wrap gap-2">
            <button
              type="button"
              onClick={state.install}
              disabled={!!busy}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white transition hover:bg-indigo-500 disabled:opacity-50"
            >
              <Download className="h-3.5 w-3.5" />
              {installing ? '正在更新…' : '更新并重启'}
            </button>
            <button
              type="button"
              onClick={state.skip}
              disabled={!!busy}
              className="rounded-lg border border-slate-700 bg-slate-900/80 px-2.5 py-1.5 text-xs text-slate-300 transition hover:bg-slate-800 disabled:opacity-50"
            >
              跳过此版本
            </button>
          </div>
        </div>
      )}

      {(installing || state.message) && (
        <div aria-live="polite" className="mt-2.5 space-y-1.5 text-xs text-slate-400">
          <p className="break-words">
            {installing ? describeProgress(progress) : state.message}
          </p>
          {installing && (
            <div className="h-1.5 w-full overflow-hidden rounded-full bg-slate-800">
              <div
                className="h-full rounded-full bg-indigo-500 transition-all duration-150"
                style={{ width: `${Math.max(percent, 2)}%` }}
              />
            </div>
          )}
        </div>
      )}

      {state.error && (
        <p
          role="alert"
          className="mt-2.5 rounded-lg bg-rose-500/15 px-2.5 py-1.5 text-xs break-words text-rose-300"
        >
          {state.error}
        </p>
      )}
    </section>
  );
}
