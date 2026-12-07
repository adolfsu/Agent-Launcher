import type { AgentEntry, AgentKind } from '../types/agent';

export type BrandIconKey =
  | 'claude'
  | 'codex'
  | 'antigravity'
  | 'gemini'
  | 'qwen'
  | 'deepseek'
  | 'opencode'
  | 'aider'
  | 'ollama'
  | 'openclaw'
  | 'cc-switch'
  | 'magpie'
  | 'cursor'
  | 'windsurf';

export interface AgentVisualTheme {
  monogram: string;
  brandKey: BrandIconKey | null;
  family: string | null;
  badgeClass: string;
  accentBarClass: string;
}

interface BrandRule {
  match: (sig: string, name: string) => boolean;
  monogram: string;
  brandKey: BrandIconKey | null;
  family: string | null;
  badgeClass: string;
  accentBarClass: string;
}

const BRAND_RULES: BrandRule[] = [
  {
    match: (sig, name) => sig.startsWith('claude') || name.includes('claude'),
    monogram: 'CL',
    brandKey: 'claude',
    family: 'claude',
    badgeClass: 'bg-orange-500/20 text-orange-300 ring-orange-500/40',
    accentBarClass: 'bg-orange-400/80',
  },
  {
    match: (sig, name) => sig.startsWith('codex') || name.includes('codex'),
    monogram: 'CX',
    brandKey: 'codex',
    family: 'codex',
    badgeClass: 'bg-emerald-500/20 text-emerald-300 ring-emerald-500/40',
    accentBarClass: 'bg-emerald-400/80',
  },
  {
    match: (sig, name) =>
      sig.startsWith('antigravity') || name.includes('antigravity') || name.includes('agy'),
    monogram: 'AG',
    brandKey: 'antigravity',
    family: 'antigravity',
    badgeClass: 'bg-violet-500/20 text-violet-300 ring-violet-500/40',
    accentBarClass: 'bg-violet-400/80',
  },
  {
    match: (sig, name) =>
      sig === 'cc-switch' || name.includes('cc switch') || name.includes('cc-switch'),
    monogram: 'CS',
    brandKey: 'cc-switch',
    family: 'cc-switch',
    badgeClass: 'bg-teal-500/20 text-teal-300 ring-teal-500/40',
    accentBarClass: 'bg-teal-400/80',
  },
  {
    match: (sig, name) => sig === 'magpie' || name.includes('magpie'),
    monogram: 'MP',
    brandKey: 'magpie',
    family: 'magpie',
    badgeClass: 'bg-amber-500/20 text-amber-300 ring-amber-500/40',
    accentBarClass: 'bg-amber-400/80',
  },
  {
    match: (sig, name) => sig === 'workbuddy' || name.includes('workbuddy'),
    monogram: 'WB',
    brandKey: null,
    family: 'workbuddy',
    badgeClass: 'bg-sky-500/20 text-sky-300 ring-sky-500/40',
    accentBarClass: 'bg-sky-400/80',
  },
  {
    match: (sig, name) => sig === 'deepseek-harness' || name.includes('deepseek'),
    monogram: 'DS',
    brandKey: 'deepseek',
    family: 'deepseek',
    badgeClass: 'bg-blue-500/20 text-blue-300 ring-blue-500/40',
    accentBarClass: 'bg-blue-400/80',
  },
  {
    match: (sig, name) => sig === 'cursor' || name.includes('cursor'),
    monogram: 'CR',
    brandKey: 'cursor',
    family: 'cursor',
    badgeClass: 'bg-indigo-500/20 text-indigo-300 ring-indigo-500/40',
    accentBarClass: 'bg-indigo-400/80',
  },
  {
    match: (sig, name) => sig === 'windsurf' || name.includes('windsurf'),
    monogram: 'WS',
    brandKey: 'windsurf',
    family: 'windsurf',
    badgeClass: 'bg-cyan-500/20 text-cyan-300 ring-cyan-500/40',
    accentBarClass: 'bg-cyan-400/80',
  },
  {
    match: (sig, name) => sig === 'trae' || name.includes('trae'),
    monogram: 'TR',
    brandKey: null,
    family: 'trae',
    badgeClass: 'bg-lime-500/20 text-lime-300 ring-lime-500/40',
    accentBarClass: 'bg-lime-400/80',
  },
  {
    match: (sig, name) => sig === 'kiro' || name.includes('kiro'),
    monogram: 'KR',
    brandKey: null,
    family: 'kiro',
    badgeClass: 'bg-fuchsia-500/20 text-fuchsia-300 ring-fuchsia-500/40',
    accentBarClass: 'bg-fuchsia-400/80',
  },
  {
    match: (sig, name) => sig === 'cherry-studio' || name.includes('cherry'),
    monogram: 'CH',
    brandKey: null,
    family: 'cherry-studio',
    badgeClass: 'bg-rose-500/20 text-rose-300 ring-rose-500/40',
    accentBarClass: 'bg-rose-400/80',
  },
  {
    match: (sig, name) => sig === 'lm-studio' || name.includes('lm studio'),
    monogram: 'LM',
    brandKey: null,
    family: 'lm-studio',
    badgeClass: 'bg-purple-500/20 text-purple-300 ring-purple-500/40',
    accentBarClass: 'bg-purple-400/80',
  },
  {
    match: (sig, name) => sig === 'anythingllm' || name.includes('anythingllm'),
    monogram: 'AL',
    brandKey: null,
    family: 'anythingllm',
    badgeClass: 'bg-sky-500/20 text-sky-300 ring-sky-500/40',
    accentBarClass: 'bg-sky-400/80',
  },
  {
    match: (sig, name) => sig === 'ollama' || name.includes('ollama'),
    monogram: 'OL',
    brandKey: 'ollama',
    family: 'ollama',
    badgeClass: 'bg-zinc-400/20 text-zinc-200 ring-zinc-400/40',
    accentBarClass: 'bg-zinc-400/80',
  },
  {
    match: (sig, name) => sig === 'openclaw' || name.includes('openclaw'),
    monogram: 'OC',
    brandKey: 'openclaw',
    family: 'openclaw',
    badgeClass: 'bg-red-500/20 text-red-300 ring-red-500/40',
    accentBarClass: 'bg-red-400/80',
  },
  {
    match: (sig, name) => sig === 'gemini-cli' || name.includes('gemini'),
    monogram: 'GM',
    brandKey: 'gemini',
    family: 'gemini',
    badgeClass: 'bg-blue-500/20 text-blue-300 ring-blue-500/40',
    accentBarClass: 'bg-blue-400/80',
  },
  {
    match: (sig, name) => sig === 'opencode-cli' || name.includes('opencode'),
    monogram: 'OC',
    brandKey: 'opencode',
    family: 'opencode',
    badgeClass: 'bg-emerald-500/20 text-emerald-300 ring-emerald-500/40',
    accentBarClass: 'bg-emerald-400/80',
  },
  {
    match: (sig, name) => sig === 'aider-cli' || name.includes('aider'),
    monogram: 'AD',
    brandKey: 'aider',
    family: 'aider',
    badgeClass: 'bg-teal-500/20 text-teal-300 ring-teal-500/40',
    accentBarClass: 'bg-teal-400/80',
  },
  {
    match: (sig, name) => sig === 'qwen-cli' || name.includes('qwen'),
    monogram: 'QW',
    brandKey: 'qwen',
    family: 'qwen',
    badgeClass: 'bg-indigo-500/20 text-indigo-300 ring-indigo-500/40',
    accentBarClass: 'bg-indigo-400/80',
  },
  {
    match: (sig, name) => sig === 'clash-verge' || name.includes('clash'),
    monogram: 'CV',
    brandKey: null,
    family: 'clash-verge',
    badgeClass: 'bg-cyan-500/20 text-cyan-300 ring-cyan-500/40',
    accentBarClass: 'bg-cyan-400/80',
  },
];

const FALLBACK_PALETTE: Array<{ badgeClass: string; accentBarClass: string }> = [
  { badgeClass: 'bg-indigo-500/20 text-indigo-300 ring-indigo-500/40', accentBarClass: 'bg-indigo-400/80' },
  { badgeClass: 'bg-sky-500/20 text-sky-300 ring-sky-500/40', accentBarClass: 'bg-sky-400/80' },
  { badgeClass: 'bg-teal-500/20 text-teal-300 ring-teal-500/40', accentBarClass: 'bg-teal-400/80' },
  { badgeClass: 'bg-emerald-500/20 text-emerald-300 ring-emerald-500/40', accentBarClass: 'bg-emerald-400/80' },
  { badgeClass: 'bg-amber-500/20 text-amber-300 ring-amber-500/40', accentBarClass: 'bg-amber-400/80' },
  { badgeClass: 'bg-orange-500/20 text-orange-300 ring-orange-500/40', accentBarClass: 'bg-orange-400/80' },
  { badgeClass: 'bg-rose-500/20 text-rose-300 ring-rose-500/40', accentBarClass: 'bg-rose-400/80' },
  { badgeClass: 'bg-violet-500/20 text-violet-300 ring-violet-500/40', accentBarClass: 'bg-violet-400/80' },
];

function extractMonogram(name: string): string {
  const trimmed = name.trim();
  if (!trimmed) return 'AG';
  if (/[一-鿿]/.test(trimmed[0])) {
    return trimmed.slice(0, 1);
  }
  const words = trimmed
    .replace(/[^a-zA-Z0-9\s-]/g, ' ')
    .split(/[\s-]+/)
    .filter(Boolean);
  if (words.length >= 2) {
    return (words[0][0] + words[1][0]).toUpperCase();
  }
  return (words[0] ?? trimmed).slice(0, 2).toUpperCase();
}

function hashString(input: string): number {
  let h = 0;
  for (let i = 0; i < input.length; i += 1) {
    h = (h * 31 + input.charCodeAt(i)) | 0;
  }
  return Math.abs(h);
}

export function getAgentVisualTheme(agent: AgentEntry): AgentVisualTheme {
  const sig = (agent.signature_id ?? '').toLowerCase();
  const name = agent.name.toLowerCase();

  for (const rule of BRAND_RULES) {
    if (rule.match(sig, name)) {
      return {
        monogram: rule.monogram,
        brandKey: rule.brandKey,
        family: rule.family,
        badgeClass: rule.badgeClass,
        accentBarClass: rule.accentBarClass,
      };
    }
  }

  const palette = FALLBACK_PALETTE[hashString(agent.name || agent.id) % FALLBACK_PALETTE.length];
  return {
    monogram: extractMonogram(agent.name),
    brandKey: null,
    family: null,
    badgeClass: palette.badgeClass,
    accentBarClass: palette.accentBarClass,
  };
}

const FAMILY_DESKTOP_SIGNATURES: Record<string, string> = {
  claude: 'claude-desktop',
  codex: 'codex-desktop',
  antigravity: 'antigravity-desktop',
};

/**
 * Resolves the native icon data URL for an agent:
 * 1. Own extracted Windows native icon (for desktop/router/service executables & Appx).
 * 2. Same-family desktop sibling's extracted icon (only from `kind === 'desktop'`, preferring
 *    built-in desktop signatures so a router/custom entry never leaks its icon to a CLI).
 */
export function resolveNativeIcon(
  agent: AgentEntry,
  allAgents: AgentEntry[],
  icons: Record<string, string>,
): { src: string; inherited: boolean } | null {
  const direct = icons[agent.id];
  if (direct) {
    return { src: direct, inherited: false };
  }

  const family = getAgentVisualTheme(agent).family;
  if (!family) return null;

  const desktopCandidates = allAgents.filter(
    (other) =>
      other.id !== agent.id &&
      other.kind === 'desktop' &&
      Boolean(icons[other.id]) &&
      getAgentVisualTheme(other).family === family,
  );
  if (desktopCandidates.length === 0) return null;

  const preferredSig = FAMILY_DESKTOP_SIGNATURES[family];
  const preferred =
    (preferredSig &&
      desktopCandidates.find(
        (other) => other.signature_id?.toLowerCase() === preferredSig,
      )) ||
    desktopCandidates[0];

  return { src: icons[preferred.id], inherited: true };
}

export const GROUP_ORDER: { key: 'pinned' | AgentKind; label: string }[] = [
  { key: 'pinned', label: '置顶常用' },
  { key: 'desktop', label: '桌面端应用' },
  { key: 'cli', label: 'CLI 命令行' },
  { key: 'router', label: '中转 / 路由' },
  { key: 'service', label: '本地服务' },
  { key: 'vpn', label: 'VPN / 代理' },
  { key: 'custom', label: '自定义软件' },
];
