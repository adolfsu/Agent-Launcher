import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { root } from './release-key.mjs';

const version = process.argv[2];
// Public portable releases use stable Windows major.minor.patch versions.
if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version ?? '') ||
    version.split('.').some(v => Number(v) > 65535)) throw Error('请输入三段稳定版本号，如 0.2.0（每段 0 至 65535）。');
const changes = new Map();
for (const name of ['package.json', 'package-lock.json']) {
  const json = JSON.parse(readFileSync(join(root, name), 'utf8'));
  json.version = version;
  if (name === 'package-lock.json') json.packages[''].version = version;
  changes.set(name, JSON.stringify(json, null, 2) + '\n');
}
for (const [name, pattern] of [
  ['src-tauri/Cargo.toml', /(\[package\][^[]*?^version\s*=\s*")[^"]+(")/m],
  ['src-tauri/Cargo.lock', /(\[\[package\]\]\r?\nname = "agent-launcher"\r?\nversion = ")[^"]+(")/],
]) {
  const input = readFileSync(join(root, name), 'utf8');
  if (!pattern.test(input)) throw Error('找不到启动器版本：' + name);
  changes.set(name, input.replace(pattern, (_, start, end) => start + version + end));
}
for (const [name, contents] of changes) writeFileSync(join(root, name), contents);
console.log('版本：' + version);
