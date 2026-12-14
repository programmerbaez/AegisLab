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
interface Advisory {
  id: string; affected: string; reference: string; fixed: string | null; severity: string | null;
}
export interface Component {
  ecosystem: string; name: string; version: string | null; requirement: string | null;
  direct: boolean; license: string | null; latest: string | null; outdated: boolean;
  checked: boolean; updatedAt: string | null; advisories: Advisory[];
}
export interface ScaReport {
  packages: Component[]; partial: boolean; updatedAt: string | null; files: number; errors: number;
}
export const scanDependencies = (projectId: number, online: boolean, exclusions: string[]) =>
  invoke<ScaReport>('scan_dependencies', { projectId, online, exclusions });
export const dependencySbom = (projectId: number) => invoke<string>('dependency_sbom', { projectId });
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
export type PerformanceProfile = 'basic' | 'concurrency' | 'stability' | 'custom';
export interface PerformanceConfig { durationSecs: number; concurrency: number; requestsPerSecond: number }
export interface PerformanceSample {
  elapsedMs: number; requests: number; cpuPercent: number | null; memoryUsedMb: number | null;
  processes: number | null; threads: number | null; diskReadBytes: number | null; diskWrittenBytes: number | null;
  requestsPerSecond: number; errorRate: number; p50Ms: number | null; p95Ms: number | null; p99Ms: number | null;
}
export interface PerformanceResources {
  cpuPercent: number | null; memoryBytes: number | null; processCount: number | null; threadCount: number | null; diskBytes: number | null;
}
export interface PerformanceBaseline {
  cpuPercent: number | null; memoryUsedMb: number | null; totalMemoryMb: number | null;
  processes: number | null; threads: number | null;
}
export interface PerformanceResult {
  id: string; appVersion: string; profile: PerformanceProfile; durationMs: number; requests: number; errors: number;
  startupMs: number | null; baseline: PerformanceBaseline; peak: PerformanceSample; leakTrendMbPerMinute: string;
  leakEvidence: string; recovered: boolean | null; stopReason: string; series: PerformanceSample[];
}
export interface PerformanceSnapshot {
  running: boolean; profile: string | null; baseline: PerformanceResources | null;
  sample: PerformanceSample | null; series: PerformanceSample[]; result: PerformanceResult | null;
}
export const performanceStart = (profile: string, custom?: PerformanceConfig) =>
  invoke<PerformanceSnapshot>('performance_start', { profile, custom });
export const performanceStop = () => invoke<void>('performance_stop');
export const performanceSnapshot = () => invoke<PerformanceSnapshot>('performance_snapshot');
export const performanceHistory = () => invoke<PerformanceResult[]>('performance_history');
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
export const securityStopped = () => invoke<boolean>('security_stopped');
export const stopAll = () => invoke<void>('stop_all');
export const resumeOperations = () => invoke<void>('resume_operations');
export type Profile = 'quick' | 'full' | 'deep' | 'performance' | 'custom';
interface Engine {
  id: string; version: string; technologies: string[]; capabilities: string[]; requirements: string[];
  risk: string; cpuPercent: number; memoryMb: number; timeoutMs: number; parameters: string[];
  skip: 'profile' | 'resources' | 'requirements' | 'risk' | 'technology' | null;
}
export interface AuthConfig {
  fixture: 'correct' | 'incorrect';
  accounts: { role: 'reader' | 'editor' | 'admin'; org: 1 | 2 }[];
  permissions: { own: boolean[]; peer: boolean[]; admin: boolean }[];
}
export interface Endpoint {
  path: string; method: string; status: number; auth: boolean;
  fields: { name: string; kind: string; required: boolean; nullable: boolean; min?: number | null; max?: number | null }[];
  array: boolean; incomplete: boolean;
}
export interface ApiConfig {
  endpoints: Endpoint[]; fixture: 'correct' | 'incorrect'; only?: string | null;
}
export const importApiContract = (raw: string) => invoke<Endpoint[]>('import_api_contract', { raw });
export interface Plan {
  id: string; projectId: number; project: string; path: string; profile: Profile;
  exclusions: string[]; engines: Engine[]; concurrency: number;
  auth?: AuthConfig;
  api?: ApiConfig;
  database?: { engine: 'sqlite' | 'postgresql' | 'mysql'; lab: boolean; tables: number };
}
type State = 'queued' | 'running' | 'cancelling' | 'cancelled' | 'completed' | 'partial' |
  'failed' | 'timedOut' | 'skipped' | 'interrupted';
export interface Finding {
  id: string; description: string; technologies: string[]; severity: string; confidence: string;
  cwe: string | null; recommendation: string; file: string; line: number; evidence: string;
  cause: string; confirmed: boolean;
  review?: 'falsePositive' | 'synthetic' | 'acceptedRisk' | null;
}
export interface Outcome {
  engine: string; state: State; passed: number; metrics: Record<string, number>;
  error: string | null; elapsedMs: number; findings?: Finding[];
  databaseChecks?: {
    category: string; name: string; status: 'passed' | 'failed' | 'blocked'; evidence: string; recommendation: string;
  }[];
  matrix?: { user: number; role: string; target: string; action: string; expected: boolean; observed: boolean }[];
  cases?: {
    id: string; path: string; method: string; category: string; name: string; expected: string; observed: string;
    status: 'passed' | 'failed' | 'blocked';
  }[];
  checks?: {
    name: string; expected: string; observed: string; evidence: string; confidence: string;
    status: 'passed' | 'failed' | 'blocked'; reference: string;
  }[];
}
export interface Job {
  id: string; plan: Plan; state: State; progress: number; elapsedMs: number; results: Outcome[];
}
export const planAudit = (projectId: number, profile: Profile, exclusions: string[], engines: string[], auth?: AuthConfig, api?: ApiConfig) =>
  invoke<Plan>('plan_audit', { projectId, profile, exclusions, engines, auth, api });
export const planDatabase = (projectId: number, raw: string | null, lab: boolean) =>
  invoke<Plan>('plan_database', { projectId, raw, lab });
export const approveAudit = (planId: string) => invoke<string>('approve_audit', { planId });
export const listAudits = () => invoke<Job[]>('list_audits');
export interface AuditComparison {
  added: FindingChange[];
  resolved: FindingChange[];
  severityChanges: ValueChange[];
  confidenceChanges: ValueChange[];
  coverage: EngineCoverage[];
  resultChanged: boolean;
  reappearedAvailable: boolean;
}
export interface FindingChange {
  engine: string; ruleId: string; path: string; cwe: string | null; description: string;
  before: Finding | null; after: Finding | null;
}
export interface ValueChange { engine: string; ruleId: string; before: string; after: string }
export interface EngineCoverage { engine: string; before: State | null; after: State | null; incomplete: boolean }
export const compareAudits = (beforeId: string, afterId: string) =>
  invoke<AuditComparison>('compare_audits', { beforeId, afterId });
export const reviewFinding = (jobId: string, engine: string, id: string, review: Required<Finding>['review']) =>
  invoke<Job>('review_finding', { jobId, engine, id, review });
export const cancelAudit = (id: string) => invoke<void>('cancel_audit', { id });
export const removeProject = (id: number) => invoke<Project[]>('remove_project', { id });
export const getStorage = () => invoke<{ local: string; documents: string | null; recovery: string | null }>('get_storage');
export interface OptionalTool {
  id: string; name: string; purpose: string; status: 'detected' | 'pending'; version: string | null;
}
export const getOptionalTools = () => invoke<OptionalTool[]>('optional_tools');
export const backup = () => invoke<void>('backup');
export const clearCache = () => invoke<void>('clear_cache');
export const resetPreferences = () => invoke<Preferences>('reset_preferences');
export const exportPreferences = () => invoke<string>('export_preferences');
export const importPreferences = (json: string) => invoke<Preferences>('import_preferences', { json });
