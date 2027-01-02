import { Channel, invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';
import { CheckCircle2, ShieldCheck, Trash2 } from 'lucide-react';
import type { LauncherConfig } from '../types/agent';
import type { SoftwareItem } from '../types/workspace';
import { SoftwareDialog } from './SoftwareDialogs';

interface Preview {
  token: string;
  kind: 'portable' | 'official' | 'msi' | 'broken' | 'system';
  dir: string;
  product: string;
}
interface Outcome {
  cleaned: number;
  warnings: string[];
  backup: string;
  token: string;
  review: string[];
  locked: number[];
  listOnly: boolean;
}

export function RemovalDialog({
  item,
  shared,
  onClose,
  onDone,
  onConfigUpdated,
}: {
  item: SoftwareItem;
  shared: string[];
  onClose: () => void;
  onDone: (listOnly: boolean) => Promise<void>;
  onConfigUpdated: (cfg: LauncherConfig) => void;
}) {
  const [plan, setPlan] = useState<Preview>();
  const [progress, setProgress] = useState('');
  const [error, setError] = useState('');
  const [done, setDone] = useState<Outcome>();
  const [force, setForce] = useState(false);
  const [checked, setChecked] = useState<number[]>([]);
  const [keep, setKeep] = useState(false);
  const [attempt, retry] = useState(0);
  useEffect(() => {
    let live = true;
    void invoke<Preview>('prepare_removal', { id: item.id })
      .then((p) => {
        if (live) setPlan(p);
      })
      .catch((e) => {
        if (live) setError(String(e));
      });
    return () => {
      live = false;
    };
  }, [item.id, attempt]);

  async function run(mode: 'clean' | 'normal' | 'force') {
    if (!plan || progress) return;
    const updates = new Channel<string>();
    updates.onmessage = setProgress;
    setProgress('正在核对软件身份');
    try {
      const result = await invoke<Outcome>('run_removal', { token: plan.token, mode, progress: updates });
      await onDone(result.listOnly);
      setChecked([]);
      setDone(result);
    } catch (e) {
      setError(String(e));
    } finally {
      setProgress('');
    }
  }
  async function review() {
    if (!done) return;
    setProgress('正在重新核对所选位置');
    try {
      const n = await invoke<number>('review_removal', { token: done.token, indices: checked });
      const warnings = [...done.warnings];
      if (n !== checked.length) warnings.push('部分位置已变化或受保护，已跳过');
      setDone({ ...done, cleaned: done.cleaned + n, review: [], warnings });
    } catch (e) {
      setError(String(e));
    } finally {
      setProgress('');
    }
  }
  async function removeAgent() {
    setProgress('正在移除工作台记录');
    try {
      onConfigUpdated(await invoke<LauncherConfig>('delete_agent', { id: item.agentId }));
      setKeep(true);
    } catch (e) {
      setError(String(e));
    } finally {
      setProgress('');
    }
  }
  const system = (
    <button
      onClick={() =>
        void invoke('system_uninstall')
          .then(onClose)
          .catch((e) => setError(String(e)))
      }
    >
      打开系统卸载页面
    </button>
  );
  const portable = plan?.kind === 'portable';
  const title = done ? '操作结果' : force ? '强制移除' : '卸载软件';
  return (
    <SoftwareDialog title={title + ' · ' + item.name} wide onClose={onClose} busy={!!progress}>
      {progress || (!plan && !error) ? (
        <div role="status" className="space-y-3 py-4">
          <p>{progress || '正在查找官方卸载程序…'}</p>
          <progress className="w-full" aria-label="卸载进度" />
          {progress.includes('官方') && (
            <p className="text-[var(--text-muted)]">
              请在官方窗口按提示操作。如需取消，请在该窗口取消。启动器会等待结果。
            </p>
          )}
        </div>
      ) : done ? (
        <>
          <p className="flex items-center gap-2 text-sm">
            <CheckCircle2 className="size-5 shrink-0" />
            {done.listOnly
              ? '已移除列表入口，原文件和数据均保留。'
              : portable
                ? '已将便携软件文件夹移入回收站。'
                : '已卸载，启动器清理残留 ' + done.cleaned + ' 处。'}
          </p>
          {done.backup && (
            <p className="select-text break-all leading-5 text-[var(--text-muted)]">
              启动器回收的文件可从回收站还原。身份快照和登记备份保存在 {done.backup}。如有 .reg
              文件，双击可恢复对应登记。
            </p>
          )}
          {done.warnings.map((w, i) => (
            <p key={i} className="text-[var(--status-busy)]">
              {w}
            </p>
          ))}
          {!!done.review.length && (
            <details open className="space-y-2">
              <summary>复核 {done.review.length} 处残留，仅清理勾选项</summary>
              {done.review.map((p, i) => (
                <label key={p} className="flex gap-2 break-all">
                  <input
                    type="checkbox"
                    disabled={done.locked.includes(i)}
                    checked={checked.includes(i)}
                    onChange={() =>
                      setChecked(checked.includes(i) ? checked.filter((n) => n !== i) : [...checked, i])
                    }
                  />
                  {p}
                  {done.locked.includes(i) ? '（证据不足，仅供查看）' : ''}
                </label>
              ))}
              <div className="software-actions">
                <button className="danger" disabled={!checked.length} onClick={() => void review()}>
                  回收所选目录，备份并清理所选登记
                </button>
              </div>
            </details>
          )}
          {item.agentId && !keep && !done.listOnly ? (
            <>
              <p>同步移除这条工作台记录？配置快照会保留。</p>
              <div className="software-actions">
                <button className="primary" onClick={() => setKeep(true)}>
                  保留记录
                </button>
                <button onClick={() => void removeAgent()}>同步移除</button>
              </div>
            </>
          ) : null}
          {error && <p role="alert">{error}</p>}
          <div className="software-actions justify-end">
            <button onClick={onClose}>完成</button>
          </div>
        </>
      ) : error ? (
        <>
          <p role="alert" className="select-text break-all">
            {error}
          </p>
          <div className="software-actions">
            {system}
            <button
              onClick={() => {
                setPlan(undefined);
                setForce(false);
                setError('');
                retry((x) => x + 1);
              }}
            >
              重新检查
            </button>
          </div>
        </>
      ) : plan?.kind === 'system' ? (
        <>
          <p>
            {item.path.startsWith('shell:')
              ? '商店应用由 Windows 管理。'
              : '这个入口没有唯一且可安全执行的卸载命令。'}
            请在 Windows 已安装应用里选择要卸载的产品。
          </p>
          <div className="software-actions">{system}</div>
        </>
      ) : plan?.kind === 'broken' ? (
        <>
          <p>
            {force
              ? '官方卸载程序已损坏，将直接清理。专属安装目录将移入回收站，目录外的数据需逐项勾选。'
              : '官方卸载程序缺失或已损坏，建议先在系统设置中检查。'}
          </p>
          <p className="select-text break-all">{plan.dir}</p>
          <div className="software-actions">
            {force ? <button onClick={onClose}>取消</button> : system}
            <button className="danger" onClick={() => (force ? void run('force') : setForce(true))}>
              {force ? '确认强制移除' : '强制移除…'}
            </button>
          </div>
        </>
      ) : (
        <>
          <p className="break-all leading-5">
            {portable
              ? '没有官方卸载程序。整个文件夹可能含有你的个人数据。'
              : '将卸载 ' +
                plan?.product +
                (plan?.kind === 'msi' ? '（Windows Installer）' : '') +
                '。请先保存工作并关闭软件。'}
          </p>
          <p className="select-text break-all text-[var(--text-muted)]">{plan?.dir}</p>
          {shared.length > 0 && (
            <p className="text-[var(--status-busy)]">
              以下入口也使用这个程序，卸载后将一并失效。{shared.join('、')}
            </p>
          )}
          {(item.modes?.length ?? 0) > 1 && <p>仅处理上面路径对应的软件，其余打开方式不会被批量卸载。</p>}
          <div className="grid grid-cols-2 gap-3 pt-2">
            <button className="removal-choice" onClick={() => void run('normal')}>
              <b>
                <Trash2 />
                普通卸载
              </b>
              {portable ? '只移除列表入口，保留所有文件。' : '只运行官方程序，启动器保留数据和配置。'}
            </button>
            <button className="removal-choice recommended" onClick={() => void run('clean')}>
              <b>
                <ShieldCheck />
                干净卸载 · 推荐
              </b>
              {portable
                ? '将整个文件夹移入回收站，包含其中的数据。'
                : '官方卸载后清理确认归属的安装残留，目录外的数据需逐项勾选。'}
            </button>
          </div>
          {!portable && (
            <p className="text-[var(--text-muted)]">
              厂商可能另行询问是否保留数据，请留意官方窗口。启动器无法恢复厂商删除的内容。
            </p>
          )}
        </>
      )}
    </SoftwareDialog>
  );
}
