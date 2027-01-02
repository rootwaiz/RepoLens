import { readFileSync } from 'node:fs';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import { APP_VERSION } from '../src/app/version';

const ROOT_DIR = path.resolve(__dirname, '..');

function readRepoText(relativePath: string): string {
  return readFileSync(path.resolve(ROOT_DIR, relativePath), 'utf-8');
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

describe('Release Version Consistency', () => {
  it('aligns APP_VERSION, Cargo.toml, package.json, tauri.conf.json, README.md, CHANGELOG.md, and SECURITY.md at 0.2.0', () => {
    const expectedVersion = '0.2.0';
    const [major, minor] = expectedVersion.split('.');
    const expectedSeries = `${major}.${minor}.x`;

    expect(APP_VERSION).toBe(expectedVersion);

    // package.json
    const pkg = JSON.parse(readRepoText('package.json')) as { version?: string };
    expect(pkg.version, 'package.json version must match APP_VERSION').toBe(expectedVersion);
    expect(pkg.version).toBe(APP_VERSION);

    // Cargo.toml ([workspace.package] version)
    const cargoToml = readRepoText('Cargo.toml');
    const cargoVersionMatch = cargoToml.match(
      /\[workspace\.package\][\s\S]*?^version\s*=\s*"([^"]+)"/m,
    );
    expect(cargoVersionMatch, 'Cargo.toml [workspace.package] version must exist').not.toBeNull();
    expect(cargoVersionMatch?.[1], 'Cargo.toml workspace version must match APP_VERSION').toBe(
      expectedVersion,
    );

    // src-tauri/tauri.conf.json
    const tauriConf = JSON.parse(readRepoText('src-tauri/tauri.conf.json')) as { version?: string };
    expect(tauriConf.version, 'src-tauri/tauri.conf.json version must match APP_VERSION').toBe(
      expectedVersion,
    );

    // README.md status banner & roadmap entry
    const readme = readRepoText('README.md');
    expect(readme).toMatch(new RegExp(`Status:\\s*\`v${escapeRegExp(expectedVersion)}\`\\s*Release`));
    expect(readme).toMatch(
      new RegExp(`\\|\\s*\`v${escapeRegExp(expectedVersion)}\`\\s*\\|[^|]+\\|\\s*Implemented\\s*\\|`),
    );

    // CHANGELOG.md release heading
    const changelog = readRepoText('CHANGELOG.md');
    expect(changelog).toMatch(new RegExp(`^## \\[${escapeRegExp(expectedVersion)}\\]`, 'm'));

    // SECURITY.md Supported Versions & Reporting example
    const security = readRepoText('SECURITY.md');
    expect(
      security,
      `SECURITY.md Supported Versions table must list ${expectedSeries} as Yes`,
    ).toMatch(new RegExp(`\\|\\s*\`${escapeRegExp(expectedSeries)}\`\\s*\\|\\s*Yes\\s*\\|`));
    expect(
      security,
      `SECURITY.md Reporting section must reference version ${expectedVersion}`,
    ).toMatch(new RegExp(`RepoLens version \\(\`${escapeRegExp(expectedVersion)}\``));
  });
});
