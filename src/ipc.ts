import { invoke } from '@tauri-apps/api/core';
export type Theme = 'system' | 'light' | 'dark';
export interface Preferences { theme: Theme }
export interface AppStatus { version: string; platform: string; architecture: string; databaseReady: boolean; phase: number }
export const getStatus = () => invoke<AppStatus>('app_status');
export const getPreferences = () => invoke<Preferences>('get_preferences');
export const setPreferences = (prefs: Preferences) => invoke<Preferences>('set_preferences', { prefs });
