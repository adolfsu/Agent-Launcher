import { useState } from 'react';
import type { WorkspaceState } from '../hooks/useWorkspace';
import type { SoftwareItem } from '../types/workspace';
import { keyOf, withAssignment } from '../utils/workspace';
import { SoftwareDialog } from './SoftwareDialogs';

export function RecognitionDialog({
  item,
  entries,
  prefs,
  change,
  onClose,
}: Pick<WorkspaceState, 'prefs' | 'change'> & {
  item: SoftwareItem;
  entries: SoftwareItem[];
  onClose: () => void;
}) {
  const id = keyOf(item);
  const [name, setName] = useState(prefs.renamed?.[id] ?? '');
  const [other, setOther] = useState('');
  const [error, setError] = useState('');
  const candidates = entries
    .filter((m) => keyOf(m) !== id && !prefs.hidden.includes(keyOf(m)))
    .sort(
      (a, b) =>
        Number(b.name === item.name) - Number(a.name === item.name) || a.name.localeCompare(b.name, 'zh'),
    );
  return (
    <SoftwareDialog wide title={'修正识别 · ' + item.name} onClose={onClose}>
      <label className="flex items-center gap-3">
        显示名称
        <input
          type="text"
          className="min-w-0 flex-1"
          placeholder="留空使用自动名称"
          value={name}
          maxLength={60}
          onChange={(e) => setName(e.target.value)}
        />
      </label>
      <label className="flex items-center gap-3">
        合并到此图标
        <select className="min-w-0 flex-1" value={other} onChange={(e) => setOther(e.target.value)}>
          <option value="">不合并其他软件</option>
          {candidates.map((c) => (
            <option key={c.id} value={keyOf(c)}>
              {c.name} · {c.path} {c.args}
            </option>
          ))}
        </select>
      </label>
      <p className="break-all text-[var(--text-muted)]">
        {other
          ? candidates.find((c) => keyOf(c) === other)?.path
          : '合并后保留各自的打开方式，右键可再次拆分。'}
      </p>
      {error && <p role="alert">{error}</p>}
      <div className="software-actions justify-end">
        <button onClick={onClose}>取消</button>
        <button
          className="primary"
          onClick={async () => {
            const children = candidates.find((c) => keyOf(c) === other)?.modes?.map(keyOf) ?? [];
            const merged = { ...prefs.merged };
            for (const child of children) merged[child] = id;
            try {
              await change({ renamed: withAssignment(prefs.renamed ?? {}, id, name.trim()), merged });
              onClose();
            } catch (e) {
              setError(String(e));
            }
          }}
        >
          保存
        </button>
      </div>
    </SoftwareDialog>
  );
}
