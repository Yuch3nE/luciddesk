// Mirror only published, verified LucidDesk artifacts. Never run code from the release tag.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';

const github = 'Yuch3nE/luciddesk';
const api = 'https://api.cnb.cool';
const stable = /^v?[0-9]+\.[0-9]+\.[0-9]+$/;
const beforeManifest = new Set([
  '0.19.1', '0.20.0', '0.20.1', '0.20.2', '0.20.3', '0.20.4', '0.21.2', '0.22.2', '0.23.0', '0.25.3',
]);
const sha256 = data => createHash('sha256').update(data).digest('hex');
const gh = path => JSON.parse(execFileSync('gh', ['api', 'repos/' + github + '/' + path]));

export function packages(release, tag) {
  if (!stable.test(tag) || release.tag_name !== tag || release.draft || release.prerelease || !release.published_at)
    throw Error('Expected a published stable GitHub release for ' + tag);
  const version = tag.replace(/^v/, '');
  const prefix = 'LucidDesk-' + version + '-';
  const ordinary = release.assets.filter(({ name }) => name.startsWith(prefix) &&
    /^(?:windows-x64-standard|[0-9a-f]{7,40}-windows-x64-\d+(?:-\d+)*)\.zip$/.test(name.slice(prefix.length)));
  if (ordinary.length !== 1) throw Error('Expected one standard ZIP for ' + tag);
  const names = [prefix + 'windows-x64-setup.exe', prefix + 'windows-x64-portable.zip', ordinary[0].name];
  const expected = [...names, ...names.map(n => n + '.sha256')];
  // Earlier releases predate the update manifest. Never synthesize missing files.
  if (!beforeManifest.has(version) || release.assets.some(a => a.name === 'version.json'))
    expected.push('version.json');
  return expected.map(name => {
    const matches = release.assets.filter(a => a.name === name && a.state === 'uploaded');
    const asset = matches[0];
    if (matches.length !== 1 || !Number.isSafeInteger(asset.size) || asset.size <= 0 ||
        asset.size > 512 * 1024 * 1024 || !/^sha256:[a-f0-9]{64}$/.test(asset.digest))
      throw Error('Missing, ambiguous or invalid GitHub asset: ' + name);
    return { name, size: asset.size, hash: asset.digest.slice(7) };
  });
}

export function verifyFiles(files, tag) {
  for (const { name, data, hash, size } of files) {
    if (data.length !== size || sha256(data) !== hash) throw Error('GitHub digest mismatch: ' + name);
    if (name === 'version.json') {
      if (JSON.parse(data).version !== tag.replace(/^v/, '')) throw Error('Wrong version.json');
    } else if (name.endsWith('.sha256')) {
      const [digest, file, ...extra] = data.toString().trim().split(/\s+/);
      const pkg = files.find(f => f.name === name.slice(0, -7));
      if (extra.length || file?.replace(/^\*/, '') !== pkg.name || digest.toLowerCase() !== pkg.hash)
        throw Error('Wrong checksum: ' + name);
    }
  }
}

function download(release, tag) {
  const files = packages(release, tag);
  const dir = mkdtempSync(join(tmpdir(), 'luciddesk-cnb-'));
  try {
    execFileSync('gh', ['release', 'download', tag, '--repo', github, '--dir', dir,
      ...files.flatMap(f => ['--pattern', f.name])]);
    for (const f of files) f.data = readFileSync(join(dir, f.name));
    verifyFiles(files, tag);
    console.log('Verified ' + files.length + ' GitHub assets for ' + tag);
    return files;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

function pushTags(repo, tag, token) {
  const tags = process.env.SYNC_ALL_TAGS === 'true'
    ? execFileSync('git', ['tag', '--list'], { encoding: 'utf8' }).split('\n').filter(t => stable.test(t))
    : [tag];
  if (!tags.includes(tag)) throw Error('Missing local release tag');
  pushRefs(repo, token, tags.map(t => 'refs/tags/' + t + ':refs/tags/' + t));
}

function pushRefs(repo, token, refs) {
  // Never force a tag or branch update. Divergent CNB history needs manual review.
  // Keep credentials out of the remote URL, the repository config and command arguments.
  const credentials = Buffer.from('cnb:' + token).toString('base64');
  execFileSync('git', ['push', 'https://cnb.cool/' + repo + '.git', ...refs], {
    stdio: 'inherit',
    env: { ...process.env, GIT_TERMINAL_PROMPT: '0', GIT_CONFIG_COUNT: '1',
      GIT_CONFIG_KEY_0: 'http.https://cnb.cool/.extraHeader',
      GIT_CONFIG_VALUE_0: 'Authorization: Basic ' + credentials },
  });
}

async function request(method, path, data, optional = false) {
  const url = new URL(path, api);
  if (url.origin !== api) throw Error('Unexpected CNB API host');
  const response = await fetch(url, {
    method, redirect: 'error', signal: AbortSignal.timeout(30000),
    headers: {
      Accept: 'application/vnd.cnb.api+json',
      Authorization: 'Bearer ' + process.env.CNB_TOKEN,
      ...(data === undefined ? {} : { 'Content-Type': 'application/json' }),
    },
    body: JSON.stringify(data),
  });
  if (optional && response.status === 404) return null;
  if (!response.ok) {
    // Do not log request URLs, signed upload URLs, tokens or account data.
    const error = await response.json().catch(() => null);
    const code = Number.isInteger(error?.errcode) ? ' code ' + error.errcode : '';
    const operation = url.pathname.endsWith('/releases') ? 'create release' : method;
    let hint = '';
    if (response.status === 403 && method !== 'GET') {
      const identity = await request('GET', '/user/whoami').catch(() => null);
      const scope = identity?.scopes?.find(s => /^repo-release:(r|rw)$/.test(s));
      hint = '; requires repo-release:rw for CNB_REPO, current scope: ' + (scope || 'not reported');
      if (url.pathname.endsWith('/releases') && typeof error?.errmsg === 'string') {
        const safe = error.errmsg.replace(/https?:\S+|[\w.-]{20,}|[\r\n]/g, '[redacted]');
        hint += '; ' + safe.slice(0, 180);
      }
    }
    throw Error('CNB ' + operation + ' failed: HTTP ' + response.status + code + hint);
  }
  const text = await response.text();
  return text ? JSON.parse(text) : null;
}

async function retry(action) {
  for (let i = 0; ; i++) {
    try { return await action(); }
    catch (err) {
      if (i === 2) throw err;
      await sleep(2000 * (i + 1));
    }
  }
}

async function upload(path, file) {
  const slot = await request('POST', path + '/asset-upload-url', {
    asset_name: file.name, size: file.size, overwrite: true, ttl: 0,
  });
  const uploadUrl = new URL(slot.upload_url);
  const confirm = new URL(slot.verify_url, api);
  if (uploadUrl.protocol !== 'https:' || confirm.origin !== api ||
      !confirm.pathname.startsWith(path + '/asset-upload-confirmation/'))
    throw Error('Invalid CNB upload instructions');
  const response = await fetch(uploadUrl, {
    method: 'PUT', body: file.data, headers: { 'Content-Type': 'application/octet-stream' },
    redirect: 'error', signal: AbortSignal.timeout(180000),
  });
  if (!response.ok) throw Error('Upload failed for ' + file.name + ': HTTP ' + response.status);
  confirm.searchParams.set('ttl', '0');
  await request('POST', confirm);
}

export async function mirror({ repo, release, files, commit, latest }, call = request, send = upload) {
  const tag = release.tag_name;
  const base = '/' + repo + '/-/releases';
  const existing = await call('GET', base + '/tags/' + tag, undefined, true);
  const info = { name: release.name || tag, body: release.body || '', prerelease: false };
  const target = existing ?? await call('POST', base, {
    ...info, tag_name: tag, target_commitish: commit, draft: true, make_latest: 'false',
  });
  if (!target?.id || target.tag_name !== tag || target.prerelease)
    throw Error('Unexpected CNB release');
  // Published versions are immutable. Reruns verify them without replacing assets.
  if (target.draft) {
    const path = base + '/' + encodeURIComponent(target.id);
    for (const file of files) {
      console.log('Uploading ' + file.name);
      await retry(() => send(path, file));
    }
    await call('PATCH', path, { ...info, draft: false, make_latest: String(tag === latest) });
  }
}

export async function verifyPublic(repo, tag, files) {
  const base = 'https://cnb.cool/' + repo + '/-/releases/download/' + tag + '/';
  for (const file of files) {
    await retry(async () => {
      const res = await fetch(base + file.name, { signal: AbortSignal.timeout(120000) });
      if (res.status !== 200) throw Error('Public download failed: ' + file.name + ' HTTP ' + res.status);
      const hash = createHash('sha256');
      let size = 0;
      for await (const chunk of res.body) {
        size += chunk.length;
        if (size > file.size) throw Error('Oversized public asset: ' + file.name);
        hash.update(chunk);
      }
      if (size !== file.size || hash.digest('hex') !== file.hash)
        throw Error('Public digest mismatch: ' + file.name);
    });
    console.log('Verified anonymous download: ' + file.name);
  }
}

export async function verifyAndAdvanceMain({ repo, release, files, mainSha }, latestTag, push) {
  const tag = release.tag_name;
  await verifyPublic(repo, tag, files);
  // A newer release may have appeared during the upload. Backfills only publish their tags.
  if (tag !== latestTag()) {
    console.log('Historical release: leaving CNB main unchanged');
    return;
  }
  if (!/^[a-f0-9]{40}$/.test(mainSha)) throw Error('Invalid GitHub main snapshot');
  push(mainSha + ':refs/heads/main');
  console.log('Synced GitHub main at ' + mainSha + ' for ' + tag);
}

async function main() {
  const { CNB_REPO: repo, CNB_TOKEN: token, RELEASE_TAG, BUILD_SHA } = process.env;
  const dryRun = process.argv.includes('--dry-run');
  if (!dryRun && (!token || !/^[\w.-]+(?:\/[\w.-]+)+$/.test(repo || '') ||
      repo.split('/').some(s => s === '.' || s === '..')))
    throw Error('Set CNB_REPO and CNB_TOKEN in GitHub Actions');
  const latest = gh('releases/latest').tag_name;
  const tag = RELEASE_TAG || latest;
  if (!stable.test(tag)) throw Error('Invalid release tag');
  const release = gh('releases/tags/' + tag);
  const commit = execFileSync('git', ['rev-parse', 'refs/tags/' + tag + '^{commit}'], { encoding: 'utf8' }).trim();
  if (commit !== gh('commits/' + tag).sha || (BUILD_SHA && commit !== BUILD_SHA))
    throw Error('GitHub release tag does not match source commit');
  const files = download(release, tag);
  if (dryRun) return;
  pushTags(repo, tag, token);
  const source = { repo, release, files, commit, latest, mainSha: process.env.MAIN_SHA };
  await mirror(source);
  await verifyAndAdvanceMain(source, () => gh('releases/latest').tag_name,
    ref => pushRefs(repo, token, [ref]));
  console.log('Verified https://cnb.cool/' + repo + '/-/releases/tag/' + tag);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch(err => {
    console.error(err.message.replace(/https?:\/\/\S+/g, '[URL]'));
    process.exitCode = 1;
  });
}
