import assert from 'node:assert/strict';
import fs, { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createHash, generateKeyPairSync, sign } from 'node:crypto';
import { syncBuiltinESMExports } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { checkEmbeddedKey, publishBatch, verifyPair } from '../scripts/release-batch.mjs';
import test from 'node:test';

const read = (file: string) => readFileSync(new URL('../' + file, import.meta.url), 'utf8');

function fixture() {
  const { privateKey, publicKey } = generateKeyPairSync('ed25519');
  const key = Buffer.from(publicKey.export({ format: 'jwk' }).x!, 'base64url').toString('hex');
  const exe = Buffer.alloc(512);
  exe.writeUInt32LE(64, 60);
  exe.writeUInt16LE(1, 70);
  exe.write('.alkey', 88);
  exe.writeUInt32LE(64, 96);
  exe.writeUInt32LE(64, 104);
  exe.writeUInt32LE(160, 108);
  exe.write(key, 160);
  const payload = JSON.stringify({ version: '1.0.0', filename: 'agent-launcher.exe', size: exe.length,
    sha256: createHash('sha256').update(exe).digest('hex') });
  const signature = sign(null, Buffer.from(payload), privateKey).toString('hex');
  return { key, exe, manifest: JSON.stringify({ schema: 1, payload, signature }) };
}

test('reject a same-version old key, stray key text, wrong signature and changed binary', () => {
  const { key, exe, manifest } = fixture();
  const old = fixture();
  old.exe.write(key, 256);
  assert.throws(() => checkEmbeddedKey(old.exe, key), /公钥不匹配/);
  assert.throws(() => verifyPair(exe, old.manifest, key, '1.0.0'), /验签/);
  exe[300] = 1;
  assert.throws(() => verifyPair(exe, manifest, key, '1.0.0'), /不一致/);
});

test('second-site interruption leaves the old batch readable and retry switches both sites', (t) => {
  const out = mkdtempSync(join(tmpdir(), 'launcher-batch-'));
  t.after(() => rmSync(out, { recursive: true, force: true }));
  const { key, exe, manifest } = fixture();
  const prepare = () => publishBatch(out, '1.0.0', key, exe, manifest);
  const current = () => join(out, JSON.parse(readFileSync(join(out, 'current.json'), 'utf8')).batch);
  const first = prepare();
  const rename = fs.renameSync;
  const fail = t.mock.method(fs, 'renameSync', (from: string, to: string) => {
    if (to.endsWith(join('github', 'latest.json'))) throw Error('interrupted');
    rename(from, to);
  });
  syncBuiltinESMExports();
  try {
    assert.throws(prepare, /interrupted/);
    assert.equal(current(), first);
  } finally {
    fail.mock.restore();
    syncBuiltinESMExports();
  }
  const second = prepare();
  assert.notEqual(second, first);
  assert.equal(current(), second);
  for (const dir of [first, second]) {
    for (const site of ['cnb', 'github']) {
      assert.deepEqual(readFileSync(join(dir, site, 'agent-launcher.exe')), exe);
      assert.equal(readFileSync(join(dir, site, 'latest.json'), 'utf8'), manifest);
    }
  }
});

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
