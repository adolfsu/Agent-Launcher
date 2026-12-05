import { Download, RefreshCw } from 'lucide-react';
import type { useLauncherUpdates } from '../hooks/useLauncherUpdates';
const sourceLabel = (source: 'cnb' | 'github') => source === 'cnb' ? 'CNB' : 'GitHub';

export function LauncherUpdates({ state, autoCheck, setAutoCheck }: {
  state: ReturnType<typeof useLauncherUpdates>; autoCheck: boolean; setAutoCheck: (v: boolean) => void;
}) {
  const { available, busy, progress } = state;
  const button = 'inline-flex items-center gap-1.5 rounded-lg border border-slate-700 px-2.5 py-1.5 text-xs text-slate-200 hover:bg-slate-800 disabled:opacity-50';
  return <section aria-label="版本与更新" className="border-b border-slate-800 pb-4">
    <div className="flex flex-wrap items-center justify-between gap-2">
      <h3 className="text-sm font-medium">版本与更新 <span className="ml-2 font-mono text-xs text-slate-400">{state.version && 'v' + state.version}</span></h3>
      <button type="button" className={button} disabled={!!busy} onClick={state.manualCheck}>
        <RefreshCw size={13} className={busy === 'check' ? 'animate-spin' : ''} />{busy === 'check' ? '正在检查…' : '检查更新'}
      </button>
    </div>
    <label className="mt-3 flex items-center gap-2 text-xs text-slate-300">
      <input type="checkbox" checked={autoCheck} onChange={e => setAutoCheck(e.target.checked)} className="accent-indigo-500" />
      启动时自动检查更新
    </label>
    {available && <div className="mt-3 space-y-2 text-xs">
      <p className="text-indigo-300">发现 v{available.version} <span className="text-slate-400">· {sourceLabel(available.source)}</span></p>
      {available.notes && <p className="max-h-24 overflow-auto whitespace-pre-wrap break-words text-slate-300">{available.notes}</p>}
      <div className="flex flex-wrap gap-2">
        <button type="button" className={button} onClick={state.install} disabled={!!busy}><Download size={13}/>更新并重启</button>
        <button type="button" className={button} onClick={state.skip} disabled={!!busy}>跳过此版本</button>
      </div>
    </div>}
    <div aria-live="polite" className="mt-2 break-words text-xs text-slate-400">
      {busy === 'install' && (progress?.stage === 'restarting' ? '正在重启启动器…' : progress?.stage === 'verifying' ? '正在验证下载文件…' :
        progress ? sourceLabel(progress.source) + ' · 正在下载 ' + progress.percent + '%' : '正在连接下载源…')}
      {state.message}
    </div>
    {busy === 'install' && progress && <progress className="mt-1 h-1 w-full accent-indigo-500" aria-label="下载进度" value={progress.percent} max={100} />}
    {state.error && <p role="alert" className="mt-2 break-words text-xs text-rose-300">{state.error}</p>}
  </section>;
}
