import test from 'node:test';
import assert from 'node:assert/strict';
import worker, {
  isAllowedReleaseAsset,
  isAllowedUpstreamHost,
  resolveUpstream,
  handleDownloadRequest,
} from '../worker.mjs';

test('allows only official release assets and checksums matching the tag version', () => {
  for (const name of [
    'LucidDesk-0.30.0-windows-x64-setup.exe',
    'LucidDesk-0.30.0-windows-x64-setup.exe.sha256',
    'LucidDesk-0.30.0-windows-x64-portable.zip',
    'LucidDesk-0.30.0-windows-x64-portable.zip.sha256',
    'LucidDesk-0.30.0-windows-x64-standard.zip',
    'LucidDesk-0.30.0-windows-x64-standard.zip.sha256',
    'LucidDesk-0.30.0-3f8928e-windows-x64-20261024-010000.zip',
    'LucidDesk-0.30.0-3f8928e-windows-x64-20261024-010000.zip.sha256',
    'version.json',
  ]) {
    assert.equal(isAllowedReleaseAsset('v0.30.0', name), true, name);
    assert.equal(isAllowedReleaseAsset('0.30.0', name), true, name);
  }
  for (const [tag, name] of [
    ['v0.30.0', 'LucidDesk-0.29.0-windows-x64-setup.exe'],
    ['v0.30.0', 'other.exe'],
    ['v0.30.0', '../version.json'],
    ['main', 'version.json'],
    ['v0.30.0-beta.1', 'version.json'],
    ['v0.30.0', 'LucidDesk-0.30.0-windows-x64-setup.exe.sha256.sha256'],
  ]) {
    assert.equal(isAllowedReleaseAsset(tag, name), false, `${tag}/${name}`);
  }
});

test('resolves whitelisted /dl routes and rejects arbitrary proxy paths', () => {
  assert.equal(
    resolveUpstream('/dl/latest/version.json')?.url,
    'https://github.com/Yuch3nE/luciddesk/releases/latest/download/version.json'
  );
  assert.equal(
    resolveUpstream('/dl/releases/latest')?.url,
    'https://api.github.com/repos/Yuch3nE/luciddesk/releases/latest'
  );
  assert.equal(
    resolveUpstream('/dl/releases/tags/v0.30.0')?.url,
    'https://api.github.com/repos/Yuch3nE/luciddesk/releases/tags/v0.30.0'
  );
  assert.equal(
    resolveUpstream('/dl/releases/v0.30.0/LucidDesk-0.30.0-windows-x64-setup.exe')?.url,
    'https://github.com/Yuch3nE/luciddesk/releases/download/v0.30.0/LucidDesk-0.30.0-windows-x64-setup.exe'
  );
  for (const rejected of [
    '/dl',
    '/dl/',
    '/dl/https://github.com/other/repo/releases/download/v1.0.0/a.exe',
    '/dl/releases/v0.30.0/other.exe',
    '/dl/releases/v0.30.0/sub/version.json',
    '/dl/releases/tags/main',
  ]) {
    assert.equal(resolveUpstream(rejected), null, rejected);
  }
});

test('restricts upstream hosts to GitHub domains over HTTPS', () => {
  for (const host of ['github.com', 'api.github.com', 'release-assets.githubusercontent.com', 'objects.githubusercontent.com']) {
    assert.equal(isAllowedUpstreamHost(host), true, host);
  }
  for (const host of ['githubusercontent.com', 'evil-github.com', 'github.com.evil.example', 'example.com']) {
    assert.equal(isAllowedUpstreamHost(host), false, host);
  }
});

test('follows GitHub release redirects, forwards Range headers, and sets attachment headers', async () => {
  const calls = [];
  const fakeFetch = async (url, init) => {
    calls.push({ url, headers: new Headers(init.headers), method: init.method });
    if (url.startsWith('https://github.com/')) {
      return new Response(null, {
        status: 302,
        headers: { location: 'https://release-assets.githubusercontent.com/pkg.exe?sig=1' },
      });
    }
    return new Response('MZ-binary', {
      status: 206,
      headers: {
        'content-type': 'application/octet-stream',
        'content-length': '9',
        'content-range': 'bytes 0-8/100',
        'accept-ranges': 'bytes',
      },
    });
  };

  const request = new Request(
    'https://luciddesk.bbkingdom365.com/dl/releases/v0.30.0/LucidDesk-0.30.0-windows-x64-setup.exe',
    { headers: { range: 'bytes=0-8' } }
  );
  const response = await handleDownloadRequest(request, { GITHUB_TOKEN: 'secret' }, fakeFetch);
  assert.equal(response.status, 206);
  assert.equal(await response.text(), 'MZ-binary');
  assert.equal(response.headers.get('content-disposition'), 'attachment; filename="LucidDesk-0.30.0-windows-x64-setup.exe"');
  assert.equal(response.headers.get('content-range'), 'bytes 0-8/100');
  assert.equal(response.headers.get('x-content-type-options'), 'nosniff');
  assert.equal(response.headers.get('x-robots-tag'), 'noindex');
  assert.equal(calls.length, 2);
  assert.equal(calls[1].headers.get('range'), 'bytes=0-8');
  assert.equal(calls[0].headers.get('authorization'), null);
  assert.equal(calls[1].headers.get('authorization'), null);
});

test('rejects disallowed redirect targets, unsafe methods, and delegates non-/dl requests to ASSETS', async () => {
  const post = await handleDownloadRequest(
    new Request('https://luciddesk.bbkingdom365.com/dl/latest/version.json', { method: 'POST' })
  );
  assert.equal(post.status, 405);
  assert.equal(post.headers.get('allow'), 'GET, HEAD');

  const badRedirect = await handleDownloadRequest(
    new Request('https://luciddesk.bbkingdom365.com/dl/latest/version.json'),
    {},
    async () => new Response(null, { status: 302, headers: { location: 'https://evil.example/payload' } })
  );
  assert.equal(badRedirect.status, 502);

  let delegated = false;
  const staticResponse = await worker.fetch(
    new Request('https://luciddesk.bbkingdom365.com/guide/'),
    {
      ASSETS: {
        fetch: async () => {
          delegated = true;
          return new Response('guide');
        },
      },
    }
  );
  assert.equal(delegated, true);
  assert.equal(await staticResponse.text(), 'guide');
});
