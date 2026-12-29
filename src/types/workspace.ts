export interface SoftwareItem {
  args: string;
  component?: boolean;
  aliases?: string[];
  family?: string | null;
  oldVersions?: string[];
  uninstallLinks?: string[];
  modes?: SoftwareItem[];
  duplicate?: boolean;
  prefId?: string;
  recognized: boolean;
  id: string;
  name: string;
  publisher: string | null;
  version: string | null;
  path: string;
  source: string;
  category: string;
  agentId: string | null;
  isAgent: boolean;
  missing: boolean;
  needsConfirmation: boolean;
  candidatePaths: string[];
}

export interface SoftwareCatalog {
  items: SoftwareItem[];
  filtered: number;
  merged: number;
  warnings: string[];
  scannedAt: number;
}

export type WorkspacePage = 'agents' | 'software';

export interface SoftwareGroup {
  id: string;
  name: string;
}

export interface Preferences {
  renamed?: Record<string, string>;
  merged?: Record<string, string>;
  split?: string[];
  allSoftware?: boolean;
  byGroup?: boolean;
  background: boolean;
  auto: boolean;
  hidden: string[];
  categories: Record<string, string>;
  groups: SoftwareGroup[];
  groupByItem: Record<string, string>;
}
