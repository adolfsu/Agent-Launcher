import { createPrivateKey, createPublicKey, generateKeyPairSync } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';

export const root = fileURLToPath(new URL('../', import.meta.url));
const publicPath = join(root, 'src-tauri', 'update-public-key.hex');
const privatePath = () => join(process.env.LOCALAPPDATA, 'AgentLauncher-Signing', 'release-key-personal.dpapi');

export function runPowerShell(script, options) {
  const installed = join(process.env.ProgramFiles, 'PowerShell', '7', 'pwsh.exe');
  const pwsh = existsSync(installed) ? installed : join(process.env.LOCALAPPDATA, 'Microsoft', 'WindowsApps', 'pwsh.exe');
  const child = spawnSync(pwsh, ['-NoProfile', '-NonInteractive', '-Command', script],
    { ...options, windowsHide: true, encoding: 'utf8' });
  if (child.error) throw Error('无法启动 PowerShell 7，请检查安装或应用执行别名。');
  return child;
}

function dpapi(bytes, protect) {
  if (process.platform !== 'win32') throw Error('签名密钥需要原 Windows 账户。');
  const operation = protect ? 'Protect' : 'Unprotect';
  const script = [
    "$ErrorActionPreference='Stop';",
    '$data=[Convert]::FromBase64String([Console]::In.ReadToEnd());',
    '$outputBytes=[System.Security.Cryptography.ProtectedData]::' + operation +
      '($data,$null,[System.Security.Cryptography.DataProtectionScope]::CurrentUser);',
    '[Console]::Out.Write([Convert]::ToBase64String($outputBytes));',
  ].join(' ');
  const child = runPowerShell(script, { input: bytes.toString('base64') });
  if (child.status !== 0) throw Error('Windows 无法保护或解锁签名密钥，原文件未修改。');
  return Buffer.from(child.stdout.trim(), 'base64');
}
export function keyHex(key) {
  return Buffer.from(createPublicKey(key).export({ format: 'jwk' }).x, 'base64url').toString('hex');
}
export function signingKey() {
  const key = createPrivateKey({ key: dpapi(readFileSync(privatePath()), false), type: 'pkcs8', format: 'der' });
  if (keyHex(key) !== readFileSync(publicPath, 'utf8').trim()) throw Error('签名密钥与启动器内置公钥不匹配。');
  return key;
}
if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const path = privatePath();
  if (existsSync(path)) {
    const key = createPrivateKey({ key: dpapi(readFileSync(path), false), type: 'pkcs8', format: 'der' });
    if (!existsSync(publicPath)) writeFileSync(publicPath, keyHex(key) + '\n', { flag: 'wx' });
    signingKey();
  } else {
    if (existsSync(publicPath)) throw Error('公钥已存在。请使用原签名账户，不能自动换钥。');
    const { privateKey } = generateKeyPairSync('ed25519');
    const encrypted = dpapi(privateKey.export({ type: 'pkcs8', format: 'der' }), true);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, encrypted, { flag: 'wx' });
    writeFileSync(publicPath, keyHex(privateKey) + '\n', { flag: 'wx' });
  }
  console.log('签名已就绪。私钥由当前 Windows 账户保护；仓库中仅保存公钥。');
}
