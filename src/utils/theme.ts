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
    label: '云母玻璃',
    shortLabel: '云母',
    description: '深邃通透的云母磨砂质感',
  },
  {
    id: 'light',
    label: '浅色晨雾',
    shortLabel: '浅色',
    description: '清爽明快的浅色晨雾风格',
  },
];

const STORAGE_KEY = 'agent-launcher.theme';

export function readStoredTheme(): AppTheme {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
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
    localStorage.setItem(STORAGE_KEY, theme);
  } catch {
    // ignore storage errors
  }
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
