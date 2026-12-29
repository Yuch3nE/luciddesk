import { writeFile, readFile } from 'node:fs/promises';
import { pathToFileURL } from 'node:url';

export function validateRelease(repo, release, requested = '') {
  if (repo.full_name !== 'Yuch3nE/luciddesk' || !Number.isInteger(repo.stargazers_count)) throw new Error('Invalid repository');
  if (!/^v?\d+\.\d+\.\d+$/.test(release.tag_name) || release.draft || release.prerelease || !release.published_at) throw new Error('Expected a published stable release');
  if (requested && release.tag_name !== requested) throw new Error('Requested release is not the latest stable release; refusing to deploy older content');
  const version = release.tag_name.replace(/^v/, '');
  const assets = release.assets ?? [];
  const uploaded = assets.filter(a => a.state === 'uploaded' && Number.isSafeInteger(a.size) && a.size > 0);
  const names = new Set(uploaded.map(a => a.name));
  if (names.size !== uploaded.length) throw new Error('Duplicate release asset');
  const installed = `LucidDesk-${version}-windows-x64-setup.exe`;
  const portable = `LucidDesk-${version}-windows-x64-portable.zip`;
  const legacy = new RegExp(`^LucidDesk-${version.replaceAll('.', '\\.')}-[0-9a-f]{7,40}-windows-x64-[0-9-]+\\.zip$`);
  const ordinary = [...names].filter(n => n === `LucidDesk-${version}-windows-x64-standard.zip` || legacy.test(n));
  if (ordinary.length !== 1) throw new Error('Expected one ordinary ZIP');
  const standard = ordinary[0];
  function packageInfo(name) {
    if (!names.has(name) || !names.has(`${name}.sha256`)) throw new Error(`Missing release asset or checksum: ${name}`);
    const { size, digest } = uploaded.find(asset => asset.name === name);
    const hash = /^sha256:([0-9a-f]{64})$/i.exec(digest ?? '');
    if (!hash || size > 512 * 1024 * 1024) throw new Error(`Invalid GitHub digest or size for ${name}`);
    return { name, size, sha256: hash[1].toLowerCase() };
  }
  return {
    name: repo.full_name,
    stars: repo.stargazers_count,
    version: release.tag_name,
    updatedAt: new Date().toISOString(),
    assets: { installed: packageInfo(installed), portable: packageInfo(portable), standard: packageInfo(standard) },
  };
}

async function main() {
  const destination = new URL('../src/data/repository.json', import.meta.url);
  const base = 'https://api.github.com/repos/Yuch3nE/luciddesk';
  const strict = process.env.RELEASE_DEPLOY === '1';
  try {
    const headers = { Accept: 'application/vnd.github+json', 'User-Agent': 'LucidDesk-Website' };
    if (process.env.GH_TOKEN) headers.Authorization = `Bearer ${process.env.GH_TOKEN}`;
    const responses = await Promise.all([base, `${base}/releases/latest`].map(url => fetch(url, {headers, signal: AbortSignal.timeout(15000)})));
    for (const response of responses) if (!response.ok) throw new Error(`GitHub HTTP ${response.status}`);
    const [repo, release] = await Promise.all(responses.map(response => response.json()));
    const metadata = validateRelease(repo, release, process.env.RELEASE_TAG ?? '');
    if (process.argv.includes('--verify-built')) {
      const { deepStrictEqual } = await import('node:assert');
      const built = JSON.parse(await readFile(new URL('../dist/release.json', import.meta.url), 'utf8'));
      deepStrictEqual(built.tag, metadata.version);
      deepStrictEqual(built.assets, metadata.assets, 'Release assets changed after the website build');
      return;
    }
    await writeFile(destination, JSON.stringify(metadata, null, 2) + '\n');
    if (process.env.GITHUB_OUTPUT) {
      const { appendFile } = await import('node:fs/promises');
      await appendFile(process.env.GITHUB_OUTPUT, `tag=${release.tag_name}\n`);
    }
    console.log(`GitHub: ${release.tag_name}, ${repo.stargazers_count} stars`);
  } catch (error) {
    if (strict || process.argv.includes('--verify-built')) throw error;
    const cached = JSON.parse(await readFile(destination, 'utf8'));
    console.warn(`GitHub refresh unavailable (${error.message}); using snapshot from ${cached.updatedAt}.`);
  }
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main();
