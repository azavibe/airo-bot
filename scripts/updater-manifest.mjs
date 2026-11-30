// Builds latest.json, the file the desktop app reads to update itself
// (the Tauri updater's static format), from a release's update signatures.
//
//   node scripts/updater-manifest.mjs <dir with *.sig> <owner/repo> <tag> [version]
//
// Each signature sits next to the update file it signs on the release
// (Airobot_aarch64.app.tar.gz.sig signs Airobot_aarch64.app.tar.gz). The
// file's name says which computer it is for. Printed to stdout.

import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

/** Which updater platforms an update file serves. */
export function platformsOf(name) {
  if (/\.app\.tar\.gz$/i.test(name)) {
    if (/universal/i.test(name)) return ['darwin-aarch64', 'darwin-x86_64'];
    if (/aarch64|arm64/i.test(name)) return ['darwin-aarch64'];
    if (/x64|x86_64|intel/i.test(name)) return ['darwin-x86_64'];
    return [];
  }
  // The NSIS installer serves both "windows-x86_64-nsis" and plain
  // "windows-x86_64"; an app installed from the MSI looks for "-msi".
  if (/-setup\.exe$/i.test(name)) return ['windows-x86_64', 'windows-x86_64-nsis'];
  if (/\.msi$/i.test(name)) return ['windows-x86_64-msi'];
  if (/\.AppImage$/i.test(name)) return ['linux-x86_64'];
  return [];
}

/** v0.9.0, v.0.9.0, V0.9.0 and 0.9.0 are all version 0.9.0. */
export const versionOf = (tag) => tag.replace(/^[vV]?\.?/, '');

export function manifest(signatures, repo, tag, version = versionOf(tag), now = new Date()) {
  const platforms = {};
  for (const [file, signature] of signatures) {
    for (const platform of platformsOf(file)) {
      platforms[platform] = {
        signature: signature.trim(),
        url: `https://github.com/${repo}/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(file)}`,
      };
    }
  }
  return { version, notes: '', pub_date: now.toISOString(), platforms };
}

const [dir, repo, tag, version] = process.argv.slice(2);
if (dir && repo && tag) {
  const signatures = readdirSync(dir)
    .filter((name) => name.endsWith('.sig'))
    .map((name) => [name.slice(0, -'.sig'.length), readFileSync(join(dir, name), 'utf8')]);
  const out = manifest(signatures, repo, tag, version || versionOf(tag));
  if (Object.keys(out.platforms).length === 0) {
    console.error(`No update files among: ${signatures.map(([f]) => f).join(', ') || 'none'}`);
    process.exit(1);
  }
  for (const want of ['darwin-aarch64', 'darwin-x86_64', 'windows-x86_64']) {
    if (!out.platforms[want]) console.error(`::warning::No update file for ${want} on ${tag}.`);
  }
  process.stdout.write(JSON.stringify(out, null, 2) + '\n');
}
