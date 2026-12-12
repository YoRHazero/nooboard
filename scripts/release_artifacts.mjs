import { readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { createHash, createPublicKey, verify } from 'node:crypto';

function updaterKey() {
  const config = new URL('../apps/desktop/src-tauri/tauri.conf.json', import.meta.url);
  return JSON.parse(readFileSync(config, 'utf8')).plugins.updater.pubkey;
}

function decode(encoded) {
  const bytes = Buffer.from(encoded, 'base64');
  if (!bytes.length || bytes.toString('base64') !== encoded)
    throw new Error('Invalid updater signature or public key encoding.');
  return bytes;
}

// Tauri wraps the Minisign key and detached signature in outer Base64 envelopes.
function lines(encoded) {
  return new TextDecoder('utf-8', { fatal: true }).decode(decode(encoded)).trimEnd().split(/\r?\n/);
}

function verifyUpdate(payload, signature, publicKey) {
  const [, encodedKey] = lines(publicKey);
  const [comment, packet, trusted, global, extra] = lines(signature);
  if (
    !comment.startsWith('untrusted comment: ') ||
    !trusted?.startsWith('trusted comment: ') ||
    !global ||
    extra !== undefined
  )
    return false;
  const key = decode(encodedKey);
  const signed = decode(packet);
  const algorithm = signed.toString('latin1', 0, 2);
  if (
    key.length !== 42 ||
    !['Ed', 'ED'].includes(key.toString('latin1', 0, 2)) ||
    signed.length !== 74 ||
    !['Ed', 'ED'].includes(algorithm) ||
    !key.subarray(2, 10).equals(signed.subarray(2, 10))
  )
    return false;
  const verifier = createPublicKey({
    format: 'jwk',
    key: { kty: 'OKP', crv: 'Ed25519', x: key.subarray(10).toString('base64url') },
  });
  const proof = signed.subarray(10);
  const metadata = Buffer.from(trusted.slice('trusted comment: '.length), 'utf8');
  if (!verify(null, Buffer.concat([proof, metadata]), verifier, decode(global))) return false;
  const bytes = readFileSync(payload.path);
  const message = algorithm === 'ED' ? createHash('blake2b512').update(bytes).digest() : bytes;
  return verify(null, message, verifier, proof);
}

// Names match the build matrix; every requested installer must be present.
const requiredArtifacts = {
  'nooboard-windows-x64': ['-setup.exe', '-setup.exe.sig'],
  'nooboard-macos-arm64': ['.dmg', '.app.tar.gz', '.app.tar.gz.sig'],
  'nooboard-linux-x64': ['.deb', '.AppImage', '.AppImage.sig'],
};

function filesIn(directory) {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const file = path.join(directory, entry.name);
    if (entry.isDirectory()) return filesIn(file);
    if (!entry.isFile()) throw new Error(`Installer must be a regular file: ${file}`);
    return [{ path: file, name: entry.name, size: statSync(file).size }];
  });
}

export function collectReleaseArtifacts(root) {
  const assets = [];
  for (const [artifact, suffixes] of Object.entries(requiredArtifacts)) {
    const files = filesIn(path.join(root, artifact));
    for (const suffix of suffixes) {
      const matches = files.filter((file) => file.name.endsWith(suffix));
      if (matches.length !== 1 || matches[0].size === 0) {
        throw new Error(`${artifact}: expected exactly one non-empty ${suffix} installer.`);
      }
      assets.push(matches[0]);
    }
    if (files.length !== suffixes.length) {
      throw new Error(`${artifact}: unexpected files in installer artifact.`);
    }
  }
  if (new Set(assets.map((asset) => asset.name)).size !== assets.length) {
    throw new Error('Installer filenames must be unique across platforms.');
  }
  return assets;
}

/** Only publish metadata after every platform has a signed updater payload. */
export function createUpdateManifest(root, assets, repo, tag, publicKey = updaterKey()) {
  const platforms = {};
  for (const [platform, suffix] of Object.entries({
    'windows-x86_64': '-setup.exe',
    'darwin-aarch64': '.app.tar.gz',
    'linux-x86_64': '.AppImage',
  })) {
    const payload = assets.find((asset) => asset.name.endsWith(suffix));
    const signatureFile = assets.find((asset) => asset.name === `${payload?.name}.sig`);
    if (!payload || !signatureFile) throw new Error(`Missing updater signature for ${platform}`);
    const signature = readFileSync(signatureFile.path, 'utf8').trim();
    if (!verifyUpdate(payload, signature, publicKey))
      throw new Error(`Invalid updater signature for ${payload.name}`);
    platforms[platform] = {
      signature,
      url: `https://github.com/${repo.owner}/${repo.repo}/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(payload.name)}`,
    };
  }
  const manifest = { version: tag.slice(1), platforms };
  const file = path.join(root, 'latest.json');
  writeFileSync(file, `${JSON.stringify(manifest, null, 2)}\n`);
  return { name: 'latest.json', path: file, size: statSync(file).size };
}
