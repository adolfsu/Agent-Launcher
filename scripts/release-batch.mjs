import { createHash, createPublicKey, randomUUID, verify } from 'node:crypto';
import { mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export function checkEmbeddedKey(bytes, expected) {
  const pe = bytes.readUInt32LE(0x3c);
  const count = bytes.readUInt16LE(pe + 6);
  const table = pe + 24 + bytes.readUInt16LE(pe + 20);
  let found = false;
  for (let n = 0; n < count; n++) {
    const header = table + 40 * n;
    if (bytes.toString('latin1', header, header + 8) !== '.alkey\0\0') continue;
    const size = bytes.readUInt32LE(header + 8);
    const rawSize = bytes.readUInt32LE(header + 16);
    const start = bytes.readUInt32LE(header + 20);
    if (found || size > rawSize || start + size > bytes.length || !/^[0-9a-f]{64}$/.test(expected) ||
        bytes.toString('latin1', start, start + size).trim() !== expected) {
      throw Error('EXE 内置公钥与仓库公钥不匹配。');
    }
    found = true;
  }
  if (!found) throw Error('EXE 缺少内置公钥段，请重新构建。');
}

export function verifyPair(bytes, manifest, expected, version) {
  checkEmbeddedKey(bytes, expected);
  const key = createPublicKey({ format: 'jwk', key: {
    kty: 'OKP', crv: 'Ed25519', x: Buffer.from(expected, 'hex').toString('base64url'),
  } });
  const { schema, payload, signature } = JSON.parse(manifest);
  if (schema !== 1 || !/^[a-f0-9]{128}$/.test(signature) ||
      !verify(null, Buffer.from(payload), key, Buffer.from(signature, 'hex'))) {
    throw Error('latest.json 未通过仓库公钥验签。');
  }
  const info = JSON.parse(payload);
  if (info.version !== version || info.filename !== 'agent-launcher.exe' || info.size !== bytes.length ||
      info.sha256 !== createHash('sha256').update(bytes).digest('hex')) {
    throw Error('EXE 与签名清单不一致。');
  }
}

function writeAtomic(path, contents) {
  const temp = path + '.' + randomUUID() + '.tmp';
  try {
    writeFileSync(temp, contents, { flag: 'wx', flush: true });
    renameSync(temp, path);
  } finally {
    rmSync(temp, { force: true });
  }
}

// A single atomic pointer switches all four files, even with concurrent builds.
export function publishBatch(out, version, expected, bytes, manifest) {
  const batch = 'v' + version + '-' + randomUUID();
  const staging = join(out, '.' + batch + '.tmp');
  const ready = join(out, batch);
  mkdirSync(out, { recursive: true });
  mkdirSync(staging);
  try {
    for (const site of ['cnb', 'github']) {
      const dir = join(staging, site);
      mkdirSync(dir);
      const exe = join(dir, 'agent-launcher.exe');
      const json = join(dir, 'latest.json');
      writeAtomic(exe, bytes);
      writeAtomic(json, manifest);
      const saved = readFileSync(json, 'utf8');
      if (saved !== manifest) throw Error('清单写入不完整。');
      verifyPair(readFileSync(exe), saved, expected, version);
    }
    renameSync(staging, ready);
    writeAtomic(join(out, 'current.json'), JSON.stringify({ batch }) + '\n');
    return ready;
  } finally {
    rmSync(staging, { recursive: true, force: true });
  }
}
