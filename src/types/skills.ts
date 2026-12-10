export type SkillMountStatus = 'not_installed' | 'linked' | 'copied';

export interface SkillAgentTarget {
  agent_signature_id: string;
  agent_name: string;
  /** Absolute mount path for this skill, including the folder name. */
  target_dir: string;
  is_agent_detected: boolean;
  mount_status: SkillMountStatus;
}

export interface SkillItem {
  id: string;
  name: string;
  description: string;
  translation_status: 'original' | 'pending' | 'outdated' | 'translated' | 'unavailable';
  description_zh?: string;
  /** Resolved physical directory of the preferred installation. */
  path: string;
  is_central: boolean;
  tags: string[];
  sources: { agent_signature_id: string; agent_name: string; path: string }[];
  targets: SkillAgentTarget[];
}

export interface SkillLibrary {
  skills: SkillItem[];
  translation_error: string | null;
}

export interface SkillTranslationImport {
  imported: number;
  already_translated: number;
  issues: string[];
}

export interface SkillInjectResult {
  skill_id: string;
  agent_signature_id: string;
  success: boolean;
  message: string;
}
