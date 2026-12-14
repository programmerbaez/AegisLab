import assert from 'node:assert/strict';
import test from 'node:test';
import { serializeReport } from '../src/reportExport.ts';

const job = {
  id: 'private-job-id',
  state: 'completed',
  progress: 100,
  elapsedMs: 12,
  plan: {
    id: 'private-plan-id',
    projectId: 7,
    project: 'private-project',
    path: '/Users/alice/private-repository',
    profile: 'custom',
    exclusions: ['/Users/alice/private-file'],
    engines: [{ id: 'secrets', version: '1.0' }],
    concurrency: 1,
  },
  results: [{
    engine: 'secrets',
    state: 'completed',
    passed: 1,
    metrics: { files: 2 },
    error: '/Users/alice/private-error',
    elapsedMs: 12,
    findings: [{
      id: 'RULE-1',
      description: 'Private source path /Users/alice/private-repository/src/main.rs',
      technologies: ['Rust'],
      severity: 'high',
      confidence: 'high',
      cwe: 'CWE-1',
      recommendation: 'Review safely',
      file: '/Users/alice/private-repository/src/main.rs',
      line: 10,
      evidence: 'Found in /Users/alice/private-file',
      cause: 'Private token=secret-value',
      confirmed: false,
    }],
  }],
};

test('anonymized JSON uses an allowlist for job metadata', () => {
  const report = serializeReport(job, 'json', true);
  for (const privateValue of [
    '/Users/alice/private-repository',
    '/Users/alice/private-file',
    '/Users/alice/private-error',
    '/Users/alice/private-repository/src/main.rs',
    '/Users/alice/private-file',
    'private-project',
    'private-job-id',
    'private-plan-id',
  ]) {
    assert.equal(report.includes(privateValue), false, `leaked ${privateValue}`);
  }
  assert.match(report, /"\[ANONYMIZED-1\]"/);
  assert.match(report, /"files": 2/);
});

test('non-anonymized JSON preserves metadata only when explicitly requested', () => {
  const report = serializeReport(job, 'json', false);
  assert.match(report, /private-repository/);
  assert.match(report, /private-file/);
});
