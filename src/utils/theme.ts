import { invoke } from '@tauri-apps/api/core';

export type AppTheme = 'mica' | 'light';

export interface ThemeMeta {
  id: AppTheme;
  label: string;
  shortLabel: string;
  description: string;
}

export const APP_THEMES: ThemeMeta[] = [
  {
    id: 'mica',
    label: '极光液态玻璃',
    shortLabel: '极光',
    description: '蓝紫与青绿光带缓慢交错的深色磨砂玻璃',
  },
  {
    id: 'light',
    label: '晴空冰雾玻璃',
    shortLabel: '晴空',
    description: '浅蓝淡粉云雾轻拂的通透浅色玻璃',
  },
];

const THEME_STORAGE_KEY = 'agent-launcher.theme';
const AMBIENT_SPEED_STORAGE_KEY = 'agent-launcher.ambient-speed';

export const AMBIENT_SPEED_MIN = 0;
export const AMBIENT_SPEED_MAX = 2;
export const AMBIENT_SPEED_STEP = 0.25;
export const DEFAULT_AMBIENT_SPEED = 1;
export const AMBIENT_BASE_PERIOD_SECONDS = 22;

export function normalizeAmbientSpeed(value: unknown): number {
  const num = typeof value === 'number' ? value : Number(value);
  if (!Number.isFinite(num)) return DEFAULT_AMBIENT_SPEED;
  const clamped = Math.min(AMBIENT_SPEED_MAX, Math.max(AMBIENT_SPEED_MIN, num));
  const snapped = Math.round(clamped / AMBIENT_SPEED_STEP) * AMBIENT_SPEED_STEP;
  return Number(snapped.toFixed(2));
}

export function formatAmbientSpeed(speed: number): string {
  const normalized = normalizeAmbientSpeed(speed);
  return normalized === 0 ? '已关闭' : `${normalized}×`;
}

export function readStoredTheme(): AppTheme {
  try {
    const raw = localStorage.getItem(THEME_STORAGE_KEY);
    if (raw === 'mica' || raw === 'light') {
      return raw;
    }
  } catch {
    // ignore storage errors
  }
  return 'mica';
}

export function saveStoredTheme(theme: AppTheme): void {
  try {
    localStorage.setItem(THEME_STORAGE_KEY, theme);
  } catch {
    // ignore storage errors
  }
}

export function readStoredAmbientSpeed(): number {
  try {
    const raw = localStorage.getItem(AMBIENT_SPEED_STORAGE_KEY);
    if (raw !== null && raw.trim() !== '') {
      return normalizeAmbientSpeed(raw);
    }
  } catch {
    // ignore storage errors
  }
  if (
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  ) {
    return 0;
  }
  return DEFAULT_AMBIENT_SPEED;
}

export function saveStoredAmbientSpeed(speed: number): void {
  try {
    localStorage.setItem(AMBIENT_SPEED_STORAGE_KEY, String(normalizeAmbientSpeed(speed)));
  } catch {
    // ignore storage errors
  }
}

export function applyAmbientSpeed(speed: number): number {
  const normalized = normalizeAmbientSpeed(speed);
  if (typeof document !== 'undefined') {
    document.documentElement.dataset.ambientMotion = normalized === 0 ? 'off' : 'on';
    if (normalized > 0) {
      const period = (AMBIENT_BASE_PERIOD_SECONDS / normalized).toFixed(2);
      document.documentElement.style.setProperty('--ambient-period', `${period}s`);
    }
  }
  saveStoredAmbientSpeed(normalized);
  return normalized;
}

export function getNextTheme(current: AppTheme): AppTheme {
  const idx = APP_THEMES.findIndex((t) => t.id === current);
  return APP_THEMES[(idx + 1) % APP_THEMES.length].id;
}

export async function applyWindowTheme(theme: AppTheme): Promise<boolean> {
  if (typeof document !== 'undefined') {
    document.documentElement.dataset.theme = theme;
  }
  saveStoredTheme(theme);

  try {
    const nativeVibrancy = await invoke<boolean>('set_window_theme', { theme });
    if (typeof document !== 'undefined') {
      document.documentElement.dataset.vibrancy = nativeVibrancy ? 'native' : 'fallback';
    }
    return nativeVibrancy;
  } catch {
    if (typeof document !== 'undefined') {
      document.documentElement.dataset.vibrancy = 'fallback';
    }
    return false;
  }
}
