import { invoke } from '@tauri-apps/api/core';
import { ClipboardPaste, Copy } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { SkillItem, SkillTranslationImport } from '../types/skills';

interface SkillTranslationToolsProps {
  skills: SkillItem[];
  disabled: boolean;
  onImported: () => Promise<void>;
}

const buttonClass = 'spatial-pill inline-flex cursor-pointer items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs text-slate-200 disabled:cursor-default disabled:opacity-50';

export function SkillTranslationTools({ skills, disabled, onImported }: SkillTranslationToolsProps) {
  const pending = skills.filter((skill) => skill.translation_status === 'pending' || skill.translation_status === 'outdated');
  const [mode, setMode] = useState<'copy' | 'paste' | null>(null);
  const [text, setText] = useState('');
  const [notice, setNotice] = useState('');
  const [error, setError] = useState('');
  const [report, setReport] = useState<SkillTranslationImport | null>(null);
  const [saving, setSaving] = useState(false);
  const dialogRef = useRef<HTMLDialogElement>(null);
  const textRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!mode || !dialog) return;
    dialog.showModal();
    textRef.current?.focus();
    if (mode === 'copy') textRef.current?.select();
    return () => dialog.close();
  }, [mode]);

  function openEditor(nextMode: 'copy' | 'paste', value: string) {
    setText(value);
    setError('');
    setNotice('');
    setReport(null);
    setMode(nextMode);
  }

  async function copyPending() {
    const payload = JSON.stringify({
      version: 1,
      instruction: '请将每条 description 译成自然、易懂的简体中文，填入 description_zh。保留适用条件、产品名和命令。同名条目分别翻译，保留每条 id 和 description 原文，只返回完整 JSON。',
      skills: pending.map(({ id, description }) => ({ id, description, description_zh: '' })),
    }, null, 2);
    try {
      await navigator.clipboard.writeText(payload);
      setNotice(`已复制 ${pending.length} 条介绍，发给网页 AI 翻译后即可粘贴回来。`);
    } catch {
      openEditor('copy', payload);
    }
  }

  async function importText() {
    setSaving(true);
    setError('');
    setReport(null);
    try {
      const result = await invoke<SkillTranslationImport>('cmd_import_skill_translations', { text });
      if (result.issues.length) {
        setReport(result);
      } else {
        setNotice(`已导入 ${result.imported} 条译文${result.already_translated ? `，跳过 ${result.already_translated} 条已有中文的介绍` : ''}。`);
        setMode(null);
      }
      await onImported();
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div>
      <div className="flex flex-wrap gap-2">
        <button type="button" className={buttonClass} disabled={disabled || saving || !pending.length}
          title="复制整个技能库中待翻译和原文已更新的介绍" onClick={() => void copyPending()}>
          <Copy className="h-3.5 w-3.5" />复制待翻译（{pending.length}）
        </button>
        <button type="button" className={buttonClass} disabled={disabled || saving}
          onClick={() => openEditor('paste', '')}>
          <ClipboardPaste className="h-3.5 w-3.5" />粘贴译文
        </button>
      </div>
      {notice && <p role="status" className="mt-1.5 text-[11px] text-slate-300">{notice}</p>}
      {mode && (
        <dialog ref={dialogRef} aria-labelledby="skill-translation-title"
          className="theme-modal-surface fixed inset-0 m-auto max-h-[85vh] w-[min(34rem,90vw)] overflow-y-auto rounded-2xl border border-slate-700 bg-slate-900 p-5 text-slate-200 shadow-2xl backdrop:bg-black/65"
          onKeyDown={(e) => { if (e.key === 'Escape') e.stopPropagation(); }}
          onCancel={(e) => { e.preventDefault(); if (!saving) setMode(null); }}>
          <h3 id="skill-translation-title" className="text-sm font-semibold text-slate-100">
            {mode === 'copy' ? '复制待翻译内容' : '粘贴译文'}
          </h3>
          <label htmlFor="skill-translation-text" className="mt-2 block text-xs text-slate-400">
            {mode === 'copy' ? '按 Ctrl+C 复制下方 JSON，再发给网页 AI。' : '按 Ctrl+V 粘贴网页 AI 返回的 JSON，然后导入译文。'}
          </label>
          <textarea id="skill-translation-text" ref={textRef} value={text} spellCheck={false}
            readOnly={mode === 'copy' || saving} onChange={(e) => { setText(e.target.value); setError(''); setReport(null); }}
            className="mt-2 h-44 w-full resize-y rounded-lg border border-slate-700 bg-slate-950 p-3 font-mono text-xs text-slate-200 focus:border-indigo-400 focus:outline-none" />
          {error && <p role="alert" className="mt-2 break-words text-xs text-rose-400">{error}</p>}
          {report && (
            <div role="status" className="mt-2 text-xs text-slate-300">
              <p>已导入 {report.imported} 条，已有中文 {report.already_translated} 条，另有 {report.issues.length} 条需要检查。</p>
              <ul className="mt-1 max-h-24 list-disc overflow-y-auto pl-5">
                {report.issues.map((issue, index) => <li key={index} className="break-words">{issue}</li>)}
              </ul>
            </div>
          )}
          <div className="mt-4 flex justify-end gap-2">
            <button type="button" disabled={saving} className={buttonClass} onClick={() => setMode(null)}>关闭</button>
            {mode === 'paste' && <button type="button" disabled={saving || !text.trim()} onClick={() => void importText()}
              className="cursor-pointer rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-500 disabled:cursor-default disabled:opacity-50">
              {saving ? '正在导入…' : '导入译文'}
            </button>}
          </div>
        </dialog>
      )}
    </div>
  );
}
