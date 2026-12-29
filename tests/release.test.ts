import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

const read = (file: string) => readFileSync(new URL('../' + file, import.meta.url), 'utf8');

test('portable release uses the Cargo package version across both manifests and lockfiles', () => {
  const version = read('src-tauri/Cargo.toml').match(/\[package\][^[]*?^version\s*=\s*"([^"]+)"/m)?.[1];
  assert.ok(version);
  const lock = JSON.parse(read('package-lock.json'));
  assert.equal(JSON.parse(read('package.json')).version, version);
  assert.equal(lock.version, version);
  assert.equal(lock.packages[''].version, version);
  assert.equal(read('src-tauri/Cargo.lock').match(/^name = "agent-launcher"\r?\nversion = "([^"]+)"/m)?.[1], version);
  assert.equal(JSON.parse(read('src-tauri/tauri.conf.json')).version ?? version, version);
});
