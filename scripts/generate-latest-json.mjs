import { createHash, sign, verify, createPublicKey } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync, unlinkSync, rmdirSync, openSync, closeSync, renameSync, existsSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { parseArgs } from 'node:util';
import { spawnSync } from 'node:child_process';
import { root, signingKey } from './release-key.mjs';

const { values } = parseArgs({ options: { exe: { type: 'string' }, notes: { type: 'string' }, out: { type: 'string' } } });
const source = resolve(values.exe ?? join(root, 'src-tauri/target/release/agent-launcher.exe'));
const out = resolve(values.out ?? join(root, 'release-manifests'));
const cargo = readFileSync(join(root, 'src-tauri/Cargo.toml'), 'utf8');
const version = cargo.match(/\[package\][^[]*?^version\s*=\s*"([^"]+)"/m)?.[1];
if (!version || !/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version)) throw Error('仅支持稳定版。');
const bytes = readFileSync(source);
if (bytes.length < 64 || bytes.length > 256 * 1024 * 1024) throw Error('EXE 大小超出启动器的更新限制。');
const pe = bytes.readUInt32LE(0x3c);
if (pe + 6 > bytes.length || bytes.toString('ascii', 0, 2) !== 'MZ' || bytes.readUInt32LE(pe) !== 0x4550 ||
    bytes.readUInt16LE(pe + 4) !== 0x8664) throw Error('不是 Windows x64 EXE。');
for (const dir of [homedir(), resolve(root)]) {
  for (const path of [dir, dir.replaceAll('\\', '/')]) {
    if (bytes.includes(path) || bytes.includes(Buffer.from(path, 'utf16le'))) {
      throw Error('EXE 含本机用户目录或项目路径，请用 npm run release:build 重新构建。');
    }
  }
}
const staging = mkdtempSync(join(tmpdir(), 'agent-launcher-release-'));
const snapshot = join(staging, 'agent-launcher.exe');
try {
  writeFileSync(snapshot, bytes, { flag: 'wx' });
  const info = spawnSync(join(process.env.SystemRoot, 'System32/WindowsPowerShell/v1.0/powershell.exe'), ['-NoProfile', '-NonInteractive', '-Command',
    '$info=(Get-Item -LiteralPath $env:AGENT_RELEASE_EXE).VersionInfo; [Console]::Out.Write(($info | Select-Object ProductName,ProductVersion | ConvertTo-Json -Compress))'],
    { env: { ...process.env, AGENT_RELEASE_EXE: snapshot }, windowsHide: true, encoding: 'utf8' });
  const resource = info.status === 0 ? JSON.parse(info.stdout) : null;
  if (resource?.ProductName !== 'Agent Launcher' || resource.ProductVersion !== version) throw Error('EXE 的产品名称或版本不匹配，请先重新构建。');
  const payload = JSON.stringify({ product: 'com.local.agent-launcher', platform: 'windows-x86_64', version,
    filename: 'agent-launcher.exe', size: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex'),
    notes: values.notes ?? '', pub_date: new Date().toISOString() });
  const key = signingKey();
  const signature = sign(null, Buffer.from(payload), key);
  if (!verify(null, Buffer.from(payload), createPublicKey(key), signature)) throw Error('签名自检失败。');
  const manifest = JSON.stringify({ schema: 1, payload, signature: signature.toString('hex') }, null, 2) + '\n';
  if (Buffer.byteLength(manifest) > 64 * 1024) throw Error('更新说明过长，请缩短后再签名。');
  mkdirSync(out, { recursive: true });
  const lock = join(out, '.release.lock');
  const handle = openSync(lock, 'wx');
  try {
    const expected = JSON.parse(payload).sha256;
    for (const name of ['cnb', 'github']) {
      const dir = join(out, name);
      mkdirSync(dir, { recursive: true });
      const exe = join(dir, 'agent-launcher.exe');
      const manifestPath = join(dir, 'latest.json');
      try {
        writeFileSync(exe + '.tmp', bytes);
        if (createHash('sha256').update(readFileSync(exe + '.tmp')).digest('hex') !== expected) throw Error(`${name} 发布文件校验失败`);
        writeFileSync(manifestPath + '.tmp', manifest);
        renameSync(exe + '.tmp', exe);
        renameSync(manifestPath + '.tmp', manifestPath);
      } finally {
        for (const path of [exe + '.tmp', manifestPath + '.tmp']) if (existsSync(path)) unlinkSync(path);
      }
    }
  } finally {
    closeSync(handle);
    unlinkSync(lock);
  }
} finally {
  if (existsSync(snapshot)) unlinkSync(snapshot);
  rmdirSync(staging);
}
console.log('v' + version + ' 签名完成。两个发布目录：' + out);
