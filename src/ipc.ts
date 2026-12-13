import { invoke } from '@tauri-apps/api/core';
export type Theme = 'system' | 'light' | 'dark';
export interface Preferences {
  theme: Theme;
  language: 'es' | 'en';
  cpuPercent: number;
  memoryMb: number;
  autoBackup: boolean;
  setupComplete: boolean;
  storage: 'local' | 'documents';
}
export const defaults: Preferences = {
  theme: 'system', language: 'es', cpuPercent: 50, memoryMb: 2048,
  autoBackup: true, setupComplete: false, storage: 'local',
};
export interface Project { id: number; name: string; path: string }
export interface Detection {
  languages: string[];
  technologies: { name: string; confirmed: boolean; evidence: string[] }[];
  managers: string[];
  manifests: string[];
  lockfiles: string[];
  configs: string[];
  databases: string[];
  services: string[];
  tests: string[];
  folders: string[];
  git: boolean;
  branch: string | null;
  commit: string | null;
  totalBytes: number;
  fileCount: number;
  relevantFiles: number;
  monorepo: boolean;
  reused: number;
  skipped: number;
  limited: boolean;
}
export interface AppStatus { version: string; platform: string; architecture: string; databaseReady: boolean; phase: number }
export const getStatus = () => invoke<AppStatus>('app_status');
export const getPreferences = () => invoke<Preferences>('get_preferences');
export const setPreferences = (prefs: Preferences) => invoke<Preferences>('set_preferences', { prefs });
export const getProjects = () => invoke<Project[]>('get_projects');
export const addProject = (name: string, path: string) => invoke<Project[]>('add_project', { name, path });
export const updateProject = (id: number, name: string, path: string) =>
  invoke<Project[]>('update_project', { id, name, path });
export const detectProject = (id: number, exclusions: string[]) =>
  invoke<Detection>('detect_project', { id, exclusions });
export const cancelDetection = () => invoke<void>('cancel_detection');
export const removeProject = (id: number) => invoke<Project[]>('remove_project', { id });
export const getStorage = () => invoke<{ local: string; documents: string | null; recovery: string | null }>('get_storage');
export const backup = () => invoke<void>('backup');
export const clearCache = () => invoke<void>('clear_cache');
export const resetPreferences = () => invoke<Preferences>('reset_preferences');
export const exportPreferences = () => invoke<string>('export_preferences');
export const importPreferences = (json: string) => invoke<Preferences>('import_preferences', { json });
