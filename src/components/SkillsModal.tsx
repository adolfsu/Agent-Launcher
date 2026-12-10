import { invoke } from '@tauri-apps/api/core';
import {
  AlertCircle,
  BookOpen,
  Check,
  CheckCircle2,
  Compass,
  Copy,
  ExternalLink,
  Folder,
  FolderOpen,
  FolderSync,
  Globe,
  Layers,
  Link2,
  Loader2,
  RefreshCw,
  Search,
  Sparkles,
  Tag,
  Trash2,
  X,
  Zap,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { SkillAgentTarget, SkillInjectResult, SkillItem, SkillLibrary, SkillMountStatus } from '../types/skills';
import { SkillTranslationTools } from './SkillTranslationTools';

interface SkillsModalProps {
  initialFilterAgentSignatureId?: string | null;
  onClose: () => void;
  onNotice: (msg: string, isError?: boolean) => void;
}

const POPULAR_SKILL_REPOSITORIES = [
  {
    name: 'skills.sh',
    desc: 'Vercel 开源 Skills 开放市场与包索引',
    url: 'https://skills.sh',
    badge: '生态中心',
  },
  {
    name: 'AgentSkills.io',
    desc: 'Anthropic 与开放社区标准规范主页',
    url: 'https://agentskills.io',
    badge: '官方标准',
  },
  {
    name: 'AgenticSkills',
    desc: '精选 Claude Code / Codex / Cursor 技能目录',
    url: 'https://agenticskills.io',
    badge: '分类目录',
  },
  {
    name: 'Awesome Agent Skills',
    desc: 'GitHub 热门社区开源 Agent Skills 合集库',
    url: 'https://github.com/topics/agent-skills',
    badge: 'GitHub 专区',
  },
];

function skillKey(skill: SkillItem) {
  return JSON.stringify([skill.id, skill.path]);
}

export function SkillsModal({
  initialFilterAgentSignatureId,
  onClose,
  onNotice,
}: SkillsModalProps) {
  const [loading, setLoading] = useState(true);
  const [skills, setSkills] = useState<SkillItem[]>([]);
  const [selectedSkillKey, setSelectedSkillKey] = useState<string | null>(null);
  const [searchQuery, setSearchQuery] = useState('');
  const [tagFilter, setTagFilter] = useState<string | null>(null);
  const [filterAgentId, setFilterAgentId] = useState<string | null>(initialFilterAgentSignatureId === 'codex-desktop' ? 'codex-cli' : initialFilterAgentSignatureId ?? null);

  // Operation state
  const [operating, setOperating] = useState(false);
  const [injectingTargetId, setInjectingTargetId] = useState<string | null>(null);
  const [injectAllResult, setInjectAllResult] = useState<{ total: number; succeeded: number } | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [translationError, setTranslationError] = useState<string | null>(null);

  const fetchSequence = useRef(0);

  const loadSkills = useCallback(async () => {
    const seq = ++fetchSequence.current;
    setLoading(true);
    setErrorMsg(null);
    setTranslationError(null);
    try {
      const { skills: list, translation_error } = await invoke<SkillLibrary>('cmd_scan_skill_library');
      if (seq !== fetchSequence.current) return;
      setTranslationError(translation_error);
      setSkills(list);
      if (list.length > 0) {
        setSelectedSkillKey((prev) => {
          if (prev && list.some((s) => skillKey(s) === prev)) return prev;
          return skillKey(list[0]);
        });
      } else {
        setSelectedSkillKey(null);
      }
    } catch (e) {
      if (seq === fetchSequence.current) {
        setErrorMsg(String(e));
        setSkills([]);
      }
    } finally {
      if (seq === fetchSequence.current) {
        setLoading(false);
      }
    }
  }, []);

  useEffect(() => {
    let active = true;
    void Promise.resolve().then(() => {
      if (active) void loadSkills();
    });
    return () => {
      active = false;
    };
  }, [loadSkills]);

  // Keyboard shortcut: Esc to close
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        onClose();
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [onClose]);

  // Aggregate tags across all skills
  const allTags = useMemo(() => {
    const set = new Set<string>();
    skills.forEach((s) => s.tags.forEach((t) => set.add(t)));
    return Array.from(set).sort();
  }, [skills]);

  const sourceOptions = useMemo(() => {
    const agents = new Map<string, { name: string; count: number }>();
    for (const skill of skills) {
      for (const source of skill.sources) {
        const previous = agents.get(source.agent_signature_id);
        agents.set(source.agent_signature_id, { name: source.agent_name, count: (previous?.count ?? 0) + 1 });
      }
    }
    if (filterAgentId && !agents.has(filterAgentId)) agents.set(filterAgentId, { name: filterAgentId, count: 0 });
    return Array.from(agents).sort(([, a], [, b]) => a.name.localeCompare(b.name));
  }, [skills, filterAgentId]);

  // Filter skills
  const filteredSkills = useMemo(() => {
    return skills.filter((s) => {
      if (tagFilter && !s.tags.includes(tagFilter)) return false;
      if (filterAgentId && !s.sources.some((source) => source.agent_signature_id === filterAgentId)) return false;
      if (searchQuery.trim()) {
        const q = searchQuery.toLowerCase().trim();
        const matchesName = s.name.toLowerCase().includes(q) || s.id.toLowerCase().includes(q);
        const matchesDesc = s.description.toLowerCase().includes(q) || s.description_zh?.toLowerCase().includes(q);
        const matchesTag = s.tags.some((t) => t.toLowerCase().includes(q));
        const matchesSource = s.sources.some((source) => source.agent_name.toLowerCase().includes(q));
        if (!matchesName && !matchesDesc && !matchesTag && !matchesSource) return false;
      }
      return true;
    });
  }, [skills, tagFilter, filterAgentId, searchQuery]);

  const selectedSkill = useMemo(() => {
    return filteredSkills.find((s) => skillKey(s) === selectedSkillKey) ?? filteredSkills[0] ?? null;
  }, [filteredSkills, selectedSkillKey]);
  const selectedPath = selectedSkill?.sources.find((s) => s.agent_signature_id === filterAgentId)?.path ?? selectedSkill?.path;

  // Summary counts
  const totalSkillsCount = skills.length;
  const centralSkillsCount = skills.filter((s) => s.is_central).length;
  const detectedTargetsCount = useMemo(() => {
    if (skills.length === 0) return 0;
    return skills[0].targets.filter((t) => t.is_agent_detected).length;
  }, [skills]);

  // Handlers
  const handleOpenFolder = async (skillId: string, sourcePath: string | undefined) => {
    try {
      await invoke('cmd_open_skill_folder', { skillId, sourcePath });
    } catch (e) {
      onNotice(`打开技能目录失败：${String(e)}`, true);
    }
  };

  const handleOpenCentralFolder = async () => {
    try {
      await invoke('cmd_open_central_skills_folder');
      onNotice('已在资源管理器中打开中央技能目录 ~/.agents/skills');
    } catch (e) {
      onNotice(`打开中央技能目录失败：${String(e)}`, true);
    }
  };

  const handleInjectToAgent = async (skill: SkillItem, target: SkillAgentTarget) => {
    setOperating(true);
    setInjectingTargetId(target.agent_signature_id);
    try {
      const res = await invoke<SkillInjectResult[]>('cmd_inject_skill', {
        skillId: skill.id,
        agentSignatureIds: [target.agent_signature_id],
      });
      const first = res[0];
      if (first && !first.success) {
        onNotice(`注入到 ${target.agent_name} 失败：${first.message}`, true);
      } else {
        onNotice(`已成功注入到 ${target.agent_name}`);
      }
      await loadSkills();
    } catch (e) {
      onNotice(`注入失败：${String(e)}`, true);
    } finally {
      setOperating(false);
      setInjectingTargetId(null);
    }
  };

  const handleUnlinkFromAgent = async (skill: SkillItem, target: SkillAgentTarget) => {
    setOperating(true);
    setInjectingTargetId(target.agent_signature_id);
    try {
      const res = await invoke<SkillInjectResult[]>('cmd_unlink_skill', {
        skillId: skill.id,
        agentSignatureIds: [target.agent_signature_id],
      });
      const first = res[0];
      if (first && !first.success) {
        onNotice(`卸载失败：${first.message}`, true);
      } else {
        onNotice(`已从 ${target.agent_name} 卸载技能`);
      }
      await loadSkills();
    } catch (e) {
      onNotice(`卸载失败：${String(e)}`, true);
    } finally {
      setOperating(false);
      setInjectingTargetId(null);
    }
  };

  const handleInjectAll = async () => {
    if (operating) return;
    setOperating(true);
    setInjectAllResult(null);
    try {
      const results = await invoke<SkillInjectResult[]>('cmd_inject_all_skills');
      const total = results.length;
      const succeeded = results.filter((r) => r.success).length;
      setInjectAllResult({ total, succeeded });
      if (succeeded === total) {
        onNotice(`一键注入完成：成功分发 ${succeeded} 处技能链接`);
      } else {
        onNotice(`一键注入完成：成功 ${succeeded} / 总共 ${total}`, succeeded > 0);
      }
      await loadSkills();
    } catch (e) {
      onNotice(`一键全量注入失败：${String(e)}`, true);
    } finally {
      setOperating(false);
    }
  };

  const renderMountBadge = (status: SkillMountStatus) => {
    switch (status) {
      case 'linked':
        return (
          <span className="inline-flex items-center gap-1 rounded-md border border-emerald-500/30 bg-emerald-500/15 px-2 py-0.5 text-[11px] font-medium text-emerald-400">
            <Link2 className="h-3 w-3" />
            <span>已联接 (Junction)</span>
          </span>
        );
      case 'copied':
        return (
          <span className="inline-flex items-center gap-1 rounded-md border border-amber-500/30 bg-amber-500/15 px-2 py-0.5 text-[11px] font-medium text-amber-400">
            <Copy className="h-3 w-3" />
            <span>副本拷贝</span>
          </span>
        );
      default:
        return (
          <span className="inline-flex items-center gap-1 rounded-md border border-slate-700 bg-slate-800/60 px-2 py-0.5 text-[11px] font-medium text-slate-400">
            <span>未装配</span>
          </span>
        );
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-3 sm:p-5 backdrop-blur-md">
      <div className="theme-modal-surface animate-modal-spring flex h-[88vh] max-h-[780px] w-full max-w-5xl flex-col rounded-2xl border border-slate-800 bg-slate-900 shadow-2xl overflow-hidden">
        {/* Modal Header */}
        <div className="flex shrink-0 items-center justify-between border-b border-slate-800 px-6 py-4">
          <div className="flex items-center gap-3">
            <div
              className="flex h-8 w-8 items-center justify-center rounded-xl text-white shadow-md"
              style={{
                background: 'linear-gradient(135deg, #10b981 0%, #6366f1 100%)',
                boxShadow: '0 6px 16px -4px rgba(16, 185, 129, 0.45)',
              }}
            >
              <Zap className="h-4 w-4" />
            </div>
            <div>
              <div className="flex items-center gap-2">
                <h2 className="text-base font-semibold text-slate-100">Agent 技能装备库 (Skills)</h2>
                <span className="rounded-full border border-indigo-400/30 bg-indigo-500/15 px-2 py-0.5 font-mono text-[10px] font-medium text-indigo-300">
                  agentskills.io
                </span>
              </div>
              <p className="mt-0.5 text-xs text-slate-400">
                支持检测、汇总中央与本地技能包，并通过 Windows NTFS Junction 免提权一键注入到所有已纳管 Agent
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={handleOpenCentralFolder}
              title="打开中央技能存放目录 (%USERPROFILE%\.agents\skills)，可直接把下载好的技能文件夹拷入"
              className="spatial-pill inline-flex cursor-pointer items-center gap-1.5 rounded-xl border border-amber-500/30 bg-amber-500/10 px-3 py-1.5 text-xs font-medium text-amber-300 transition hover:bg-amber-500/20"
            >
              <FolderOpen className="h-3.5 w-3.5" />
              <span>打开中央库目录</span>
            </button>
            <button
              type="button"
              onClick={() => void loadSkills()}
              disabled={loading || operating}
              title="重新扫描技能"
              className="spatial-pill inline-flex cursor-pointer items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium text-slate-300 transition hover:text-white disabled:opacity-50"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin text-indigo-400' : ''}`} />
              <span className="hidden sm:inline">刷新</span>
            </button>
            <button
              type="button"
              onClick={handleInjectAll}
              disabled={loading || operating || centralSkillsCount === 0 || detectedTargetsCount === 0}
              title="一键将所有中央库技能注入到已检测到的全部 Agent"
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl border border-emerald-500/40 bg-emerald-500/20 px-3.5 py-1.5 text-xs font-semibold text-emerald-300 shadow-md transition hover:bg-emerald-500/30 disabled:cursor-not-allowed disabled:opacity-40"
            >
              {operating && !injectingTargetId ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <FolderSync className="h-3.5 w-3.5" />
              )}
              <span>一键注入全部已检 Agent</span>
            </button>
            <button
              type="button"
              onClick={onClose}
              title="关闭 (Esc)"
              className="cursor-pointer rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-800 hover:text-slate-200"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        {/* Modal Stats Subheader */}
        <div className="flex shrink-0 items-center justify-between gap-4 border-b border-slate-800/80 bg-slate-950/40 px-6 py-2 text-xs text-slate-400">
          <div className="flex flex-wrap items-center gap-4">
            <span className="flex items-center gap-1.5">
              <Layers className="h-3.5 w-3.5 text-slate-400" />
              <span>技能总数：</span>
              <strong className="font-semibold text-slate-200">{totalSkillsCount}</strong>
            </span>
            <span className="text-slate-700">·</span>
            <span className="flex items-center gap-1.5">
              <Sparkles className="h-3.5 w-3.5 text-indigo-400" />
              <span>中央源库：</span>
              <strong className="font-semibold text-indigo-300">{centralSkillsCount}</strong>
            </span>
            <span className="text-slate-700">·</span>
            <span className="flex items-center gap-1.5">
              <CheckCircle2 className="h-3.5 w-3.5 text-emerald-400" />
              <span>可装配 Agent：</span>
              <strong className="font-semibold text-emerald-300">{detectedTargetsCount} 个</strong>
            </span>
          </div>

          {injectAllResult && (
            <div className="text-[11px] text-emerald-400">
              最近注入统计：成功 {injectAllResult.succeeded} / {injectAllResult.total}
            </div>
          )}
        </div>

        {/* Modal Main Content (2-Column Bento Split) */}
        <div className="flex min-h-0 flex-1 divide-x divide-slate-800">
          {/* Left Column: Search & Skill List */}
          <div className="flex w-full min-w-0 md:w-5/12 flex-col bg-slate-950/20">
            {/* Search and Filters */}
            <div className="flex shrink-0 flex-col gap-2 p-3.5 border-b border-slate-800/60">
              <div className="relative flex items-center">
                <Search className="absolute left-3 h-3.5 w-3.5 text-slate-500" />
                <input
                  type="text"
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  placeholder="搜索技能名称、中英文介绍或标签..."
                  className="w-full rounded-xl border border-slate-800 bg-slate-900/90 py-1.5 pr-8 pl-8 text-xs text-slate-100 placeholder-slate-500 transition focus:border-indigo-500/50 focus:outline-none"
                />
                {searchQuery && (
                  <button
                    type="button"
                    onClick={() => setSearchQuery('')}
                    className="absolute right-2.5 text-slate-500 hover:text-slate-300"
                  >
                    <X className="h-3.5 w-3.5" />
                  </button>
                )}
              </div>

              <SkillTranslationTools skills={skills} disabled={loading || operating || !!errorMsg || !!translationError} onImported={loadSkills} />
              {translationError && <p role="alert" className="break-words text-xs text-rose-400">{translationError}。修复后可点刷新重试。</p>}

              {sourceOptions.length > 0 && (
                <label className="flex items-center gap-2 text-xs text-slate-400">
                  技能来源
                  <select value={filterAgentId ?? ''} onChange={(e) => setFilterAgentId(e.target.value || null)}
                    className="min-w-0 flex-1 rounded-lg border border-slate-700 bg-slate-900 px-2 py-1 text-xs text-slate-200">
                    <option value="">全部来源（{skills.length}）</option>
                    {sourceOptions.map(([id, source]) => <option key={id} value={id}>{source.name}（{source.count}）</option>)}
                  </select>
                </label>
              )}

              {/* Tag filters pill scroll */}
              {allTags.length > 0 && (
                <div className="flex items-center gap-1.5 overflow-x-auto py-0.5 text-[11px] no-scrollbar">
                  <button
                    type="button"
                    onClick={() => setTagFilter(null)}
                    className={`cursor-pointer rounded-md px-2 py-0.5 font-medium transition ${
                      tagFilter === null
                        ? 'bg-indigo-500/20 text-indigo-300 border border-indigo-500/40'
                        : 'text-slate-400 hover:text-slate-200 hover:bg-slate-800/50'
                    }`}
                  >
                    全部标签
                  </button>
                  {allTags.map((tag) => (
                    <button
                      key={tag}
                      type="button"
                      onClick={() => setTagFilter(tagFilter === tag ? null : tag)}
                      className={`cursor-pointer rounded-md px-2 py-0.5 font-medium whitespace-nowrap transition ${
                        tagFilter === tag
                          ? 'bg-indigo-500/20 text-indigo-300 border border-indigo-500/40'
                          : 'text-slate-400 hover:text-slate-200 hover:bg-slate-800/50'
                      }`}
                    >
                      #{tag}
                    </button>
                  ))}
                </div>
              )}
            </div>

            {/* List */}
            <div className="min-h-0 flex-1 overflow-y-auto p-2.5 space-y-1.5">
              {loading ? (
                <div className="flex h-48 flex-col items-center justify-center gap-2 text-slate-400">
                  <Loader2 className="h-5 w-5 animate-spin text-indigo-400" />
                  <span className="text-xs">正在深度扫描本机技能目录...</span>
                </div>
              ) : errorMsg ? (
                <div className="flex h-48 flex-col items-center justify-center gap-2 p-4 text-center text-rose-400">
                  <AlertCircle className="h-6 w-6" />
                  <span className="text-xs font-medium">扫描出错：{errorMsg}</span>
                  <button
                    type="button"
                    onClick={() => void loadSkills()}
                    className="mt-2 rounded-lg bg-slate-800 px-3 py-1 text-xs text-slate-200 hover:bg-slate-700"
                  >
                    重试
                  </button>
                </div>
              ) : filteredSkills.length === 0 ? (
                <div className="flex h-48 flex-col items-center justify-center gap-2 text-center text-slate-500 p-4">
                  <BookOpen className="h-8 w-8 stroke-1 text-slate-600" />
                  <p className="text-xs font-medium text-slate-400">未找到匹配的技能包</p>
                  {filterAgentId || tagFilter || searchQuery.trim() ? (
                    <button type="button" className="cursor-pointer text-xs text-indigo-400" onClick={() => {
                      setFilterAgentId(null);
                      setTagFilter(null);
                      setSearchQuery('');
                    }}>清除筛选并查看全部技能</button>
                  ) : (
                    <>
                      <p className="text-[11px] text-slate-500">
                        可将符合 SKILL.md 规范的技能文件夹放入 <code className="text-indigo-400 font-mono">~/.agents/skills</code> 中
                      </p>
                      <button
                        type="button"
                        onClick={handleOpenCentralFolder}
                        className="mt-1 cursor-pointer rounded-lg border border-indigo-500/30 bg-indigo-500/15 px-2.5 py-1 text-[11px] font-medium text-indigo-300 hover:bg-indigo-500/25"
                      >
                        立即打开中央技能目录
                      </button>
                    </>
                  )}
                </div>
              ) : (
                filteredSkills.map((skill) => {
                  const isSelected = skill === selectedSkill;
                  const mountedTargets = skill.targets.filter(
                    (t) => t.mount_status === 'linked' || t.mount_status === 'copied'
                  );
                  return (
                    <div
                      key={skillKey(skill)}
                      onClick={() => setSelectedSkillKey(skillKey(skill))}
                      className={`group relative flex cursor-pointer flex-col gap-1 rounded-xl p-3 border transition ${
                        isSelected
                          ? 'border-indigo-500/50 bg-indigo-500/10 shadow-sm'
                          : 'border-slate-800/80 bg-slate-900/40 hover:border-slate-700 hover:bg-slate-800/40'
                      }`}
                    >
                      <div className="flex items-start justify-between gap-2">
                        <div className="min-w-0">
                          <div className="flex items-center gap-1.5">
                            <h3 className="truncate text-xs font-semibold text-slate-100">
                              {skill.name || skill.id}
                            </h3>
                            {skill.is_central && (
                              <span className="shrink-0 rounded bg-indigo-500/20 px-1.5 py-0.2 text-[10px] font-medium text-indigo-300">
                                中央源
                              </span>
                            )}
                          </div>
                          <span className="font-mono text-[10px] text-slate-500 truncate block">
                            {[skill.name !== skill.id || !skill.sources.length ? skill.id : '', ...skill.sources.map((source) => source.agent_name)].filter(Boolean).join(' · ')}
                          </span>
                        </div>
                        <span className="shrink-0 text-[11px] font-mono text-slate-400">
                          {mountedTargets.length > 0 ? (
                            <span className="text-emerald-400 font-medium">已装配 {mountedTargets.length}</span>
                          ) : (
                            skill.is_central && <span className="text-slate-500">未装配</span>
                          )}
                        </span>
                      </div>

                      {skill.description && (
                        <p className="line-clamp-2 text-[11px] text-slate-400">
                          {skill.translation_status === 'pending' && <span className="mr-1.5 text-indigo-400">待翻译</span>}
                          {skill.translation_status === 'outdated' && <span className="mr-1.5 text-amber-400">原文已更新</span>}
                          {skill.description_zh ?? skill.description}
                        </p>
                      )}

                      {skill.tags.length > 0 && (
                        <div className="mt-1 flex flex-wrap gap-1">
                          {skill.tags.slice(0, 3).map((t) => (
                            <span
                              key={t}
                              className="rounded bg-slate-800/80 px-1.5 py-0.5 text-[9px] text-slate-400"
                            >
                              #{t}
                            </span>
                          ))}
                          {skill.tags.length > 3 && (
                            <span className="text-[9px] text-slate-500">
                              +{skill.tags.length - 3}
                            </span>
                          )}
                        </div>
                      )}
                    </div>
                  );
                })
              )}
            </div>
          </div>

          {/* Right Column: Selected Skill Details & Injection Target Matrix */}
          <div className="flex min-w-0 flex-1 flex-col overflow-y-auto bg-slate-900/20 p-5">
            {selectedSkill ? (
              <div className="flex flex-col gap-5">
                {/* Skill Header Card */}
                <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-4 shadow-sm">
                  <div className="flex items-start justify-between gap-3">
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <h2 className="text-base font-bold text-slate-100">
                          {selectedSkill.name || selectedSkill.id}
                        </h2>
                        {selectedSkill.is_central ? (
                          <span className="rounded-full border border-indigo-400/40 bg-indigo-500/20 px-2.5 py-0.5 text-[10px] font-semibold text-indigo-300">
                            中央源库
                          </span>
                        ) : (
                          <span className="rounded-full border border-slate-700 bg-slate-800 px-2 py-0.5 text-[10px] text-slate-400">
                            Agent 独立库
                          </span>
                        )}
                      </div>
                      <p className="mt-1 whitespace-pre-wrap break-words text-xs text-slate-300 leading-relaxed">
                        {selectedSkill.description_zh || selectedSkill.description || '暂无描述信息'}
                      </p>
                      {selectedSkill.description_zh && (
                        <details key={skillKey(selectedSkill)} className="mt-2 text-xs text-slate-400">
                          <summary className="cursor-pointer text-indigo-400">查看原文</summary>
                          <p className="mt-1.5 whitespace-pre-wrap break-words leading-relaxed">{selectedSkill.description}</p>
                        </details>
                      )}
                    </div>

                    <button
                      type="button"
                      onClick={() => void handleOpenFolder(selectedSkill.id, selectedPath)}
                      title="在 Windows 资源管理器中打开该技能所在目录"
                      className="spatial-pill inline-flex shrink-0 cursor-pointer items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium text-slate-300 transition hover:text-white"
                    >
                      <Folder className="h-3.5 w-3.5 text-indigo-400" />
                      <span>打开目录</span>
                      <ExternalLink className="h-3 w-3 text-slate-500" />
                    </button>
                  </div>

                  {/* Metadata path and tags */}
                  <div className="mt-3 flex flex-col gap-1.5 border-t border-slate-800/80 pt-3 text-xs">
                    <div className="flex items-center gap-2 font-mono text-[11px] text-slate-400">
                      <span className="shrink-0 text-slate-500">源物理路径:</span>
                      <span className="truncate select-all text-slate-300" title={selectedPath}>
                        {selectedPath}
                      </span>
                    </div>

                    {selectedSkill.tags.length > 0 && (
                      <div className="flex items-center gap-1.5 pt-1">
                        <Tag className="h-3 w-3 text-slate-500" />
                        <div className="flex flex-wrap gap-1">
                          {selectedSkill.tags.map((t) => (
                            <span
                              key={t}
                              className="rounded-md bg-slate-800 px-2 py-0.5 text-[10px] font-medium text-slate-300"
                            >
                              {t}
                            </span>
                          ))}
                        </div>
                      </div>
                    )}
                  </div>
                </div>

                {/* Target Matrix Section */}
                {(selectedSkill.is_central || selectedSkill.targets.some((t) => t.mount_status !== 'not_installed')) && <div className="flex flex-col gap-3">
                  <div className="flex items-center justify-between">
                    <div>
                      <h3 className="text-sm font-semibold text-slate-200">目标 Agent 装备矩阵</h3>
                      <p className="text-xs text-slate-400">
                        一键将该技能链接至具体 Agent 的全局技能目录；优先使用免 UAC 的 NTFS Junction 目录联接
                      </p>
                    </div>

                    <button
                      type="button"
                      onClick={async () => {
                        const detectedIds = selectedSkill.targets
                          .filter((t) => t.is_agent_detected && t.mount_status === 'not_installed')
                          .map((t) => t.agent_signature_id);
                        if (detectedIds.length === 0) {
                          onNotice('所有已检测 Agent 均已装配此技能');
                          return;
                        }
                        setOperating(true);
                        try {
                          await invoke('cmd_inject_skill', {
                            skillId: selectedSkill.id,
                            agentSignatureIds: detectedIds,
                          });
                          onNotice(`已批量装配到 ${detectedIds.length} 个 Agent`);
                          await loadSkills();
                        } catch (e) {
                          onNotice(`装配失败：${String(e)}`, true);
                        } finally {
                          setOperating(false);
                        }
                      }}
                      disabled={
                        operating || !selectedSkill.is_central ||
                        !selectedSkill.targets.some((t) => t.is_agent_detected && t.mount_status === 'not_installed')
                      }
                      className="cursor-pointer rounded-lg border border-indigo-500/40 bg-indigo-500/15 px-2.5 py-1 text-xs font-medium text-indigo-300 transition hover:bg-indigo-500/25 disabled:cursor-not-allowed disabled:opacity-40"
                    >
                      装配至全部已检 Agent
                    </button>
                  </div>

                  <div className="grid grid-cols-1 gap-2.5">
                    {selectedSkill.targets.map((target) => {
                      const isTargetBusy = operating && injectingTargetId === target.agent_signature_id;
                      const isMounted = target.mount_status === 'linked' || target.mount_status === 'copied';

                      return (
                        <div
                          key={target.agent_signature_id}
                          className="flex items-center justify-between gap-3 rounded-xl border border-slate-800 bg-slate-900/50 p-3 transition hover:border-slate-700/80"
                        >
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-2">
                              <span className="text-xs font-semibold text-slate-100">
                                {target.agent_name}
                              </span>
                              {target.is_agent_detected ? (
                                <span className="inline-flex items-center gap-1 rounded bg-emerald-500/10 px-1.5 py-0.2 text-[10px] text-emerald-400">
                                  <Check className="h-2.5 w-2.5" />
                                  <span>本机已检测</span>
                                </span>
                              ) : (
                                <span className="rounded bg-slate-800 px-1.5 py-0.2 text-[10px] text-slate-500">
                                  未检测到安装
                                </span>
                              )}
                              {renderMountBadge(target.mount_status)}
                            </div>
                            <div
                              className="mt-1 font-mono text-[10px] text-slate-500 truncate"
                              title={target.target_dir}
                            >
                              目标目录: {target.target_dir}
                            </div>
                          </div>

                          <div className="flex shrink-0 items-center gap-2">
                            {isMounted ? (
                              <button
                                type="button"
                                onClick={() => void handleUnlinkFromAgent(selectedSkill, target)}
                                disabled={operating}
                                title="安全解除此技能的目录联接/拷贝（不影响源技能目录）"
                                className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-rose-500/30 bg-rose-500/10 px-2.5 py-1 text-xs font-medium text-rose-300 transition hover:bg-rose-500/20 disabled:opacity-40"
                              >
                                {isTargetBusy ? (
                                  <Loader2 className="h-3 w-3 animate-spin" />
                                ) : (
                                  <Trash2 className="h-3 w-3" />
                                )}
                                <span>卸载装配</span>
                              </button>
                            ) : (
                              <button
                                type="button"
                                onClick={() => void handleInjectToAgent(selectedSkill, target)}
                                disabled={operating || !selectedSkill.is_central}
                                title={
                                  target.is_agent_detected
                                    ? '点击一键注入装配此技能'
                                    : '本机未检测到该 Agent，但仍可提前在对应全局目录下创建联接'
                                }
                                className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-indigo-500/40 bg-indigo-500/20 px-2.5 py-1 text-xs font-medium text-indigo-300 transition hover:bg-indigo-500/30 disabled:opacity-40"
                              >
                                {isTargetBusy ? (
                                  <Loader2 className="h-3 w-3 animate-spin" />
                                ) : (
                                  <Zap className="h-3 w-3" />
                                )}
                                <span>立即装配</span>
                              </button>
                            )}
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </div>}
              </div>
            ) : (
              <div className="flex h-full flex-col items-center justify-center gap-2 text-center text-slate-500">
                <BookOpen className="h-10 w-10 stroke-1 text-slate-600" />
                <p className="text-sm font-medium text-slate-400">在左侧选择一个技能包以查看详情</p>
                <p className="text-xs text-slate-500">
                  支持查看元数据、所在物理路径并单独控制向各个已识别 Agent 的注入装配
                </p>
              </div>
            )}
          </div>
        </div>

        {/* Modal Explore & Channels Bar */}
        <div className="flex shrink-0 items-center justify-between border-t border-slate-800/80 bg-slate-950/70 px-6 py-2.5 text-xs">
          <div className="flex items-center gap-2 text-slate-400">
            <Compass className="h-3.5 w-3.5 text-amber-400 shrink-0" />
            <span className="font-medium text-slate-300">发现与获取开源技能：</span>
            <div className="flex flex-wrap items-center gap-2">
              {POPULAR_SKILL_REPOSITORIES.map((repo) => (
                <a
                  key={repo.name}
                  href={repo.url}
                  target="_blank"
                  rel="noreferrer"
                  title={`${repo.desc} (${repo.url})`}
                  className="inline-flex items-center gap-1 rounded-lg border border-slate-800 bg-slate-900 px-2 py-1 text-[11px] text-slate-300 transition hover:border-indigo-500/40 hover:bg-slate-800 hover:text-white"
                >
                  <Globe className="h-3 w-3 text-slate-500" />
                  <span>{repo.name}</span>
                  <span className="rounded bg-slate-800 px-1 py-0.2 text-[9px] text-indigo-300">
                    {repo.badge}
                  </span>
                  <ExternalLink className="h-2.5 w-2.5 text-slate-500" />
                </a>
              ))}
            </div>
          </div>

          <button
            type="button"
            onClick={handleOpenCentralFolder}
            className="spatial-pill inline-flex cursor-pointer items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium text-amber-300 hover:text-white"
          >
            <FolderOpen className="h-3 w-3 text-amber-400" />
            <span>打开 ~/.agents/skills 拷贝文件</span>
          </button>
        </div>

        {/* Modal Footer */}
        <div className="flex shrink-0 items-center justify-between border-t border-slate-800 bg-slate-950/90 px-6 py-3 text-xs text-slate-400">
          <div className="flex items-center gap-2">
            <span className="inline-block h-2 w-2 rounded-full bg-emerald-400"></span>
            <span>NTFS Junction 免提权联接：在中央库管理，瞬时热同步至所有装配的 Agent</span>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="spatial-pill cursor-pointer rounded-xl px-4 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-slate-800"
          >
            完成
          </button>
        </div>
      </div>
    </div>
  );
}
