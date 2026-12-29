import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import test from 'node:test';
import { mirror, packages, verifyAndAdvanceMain, verifyFiles } from '../release/cnb-release.mjs';

const tag = 'v0.30.2';
const hash = data => createHash('sha256').update(data).digest('hex');

function fixture() {
  const data = { 'version.json': '{"version":"0.30.2"}' };
  for (const suffix of ['setup.exe', 'portable.zip', 'standard.zip']) {
    const name = 'LucidDesk-0.30.2-windows-x64-' + suffix;
    data[name] = suffix;
    data[name + '.sha256'] = hash(suffix) + '  ' + name + '\r\n';
  }
  const release = {
    tag_name: tag, draft: false, prerelease: false, published_at: '2026-12-01',
    assets: Object.entries(data).map(([name, body]) => ({
      name, size: body.length, state: 'uploaded', digest: 'sha256:' + hash(body),
    })),
  };
  const files = packages(release, tag).map(f => ({ ...f, data: Buffer.from(data[f.name]) }));
  return { files, release, repo: 'example/luciddesk', commit: 'a'.repeat(40), latest: tag };
}

test('accept only a published stable version with all seven verified assets', () => {
  const { release, files } = fixture();
  verifyFiles(files, tag);
  for (const change of [{ draft: true }, { prerelease: true }, { tag_name: 'v0.30.1' },
    { assets: release.assets.slice(1) }, { assets: [...release.assets, release.assets[0]] }])
    assert.throws(() => packages({ ...release, ...change }, tag));
  files[0].data[0] ^= 1;
  assert.throws(() => verifyFiles(files, tag), /digest mismatch/);
});

test('backfill original ZIP names without relaxing manifest checks for recent releases', () => {
  const { release } = fixture();
  release.assets = release.assets.filter(a => a.name !== 'version.json');
  assert.throws(() => packages(release, tag), /version.json/);
  const old = 'v0.25.3';
  release.tag_name = old;
  for (const a of release.assets) a.name = a.name.replace('0.30.2', '0.25.3');
  const modern = release.assets.find(a => a.name.endsWith('standard.zip'));
  const original = { ...modern };
  for (const a of release.assets)
    a.name = a.name.replace('windows-x64-standard.zip', '3601b0a-windows-x64-20261031-143144-774.zip');
  assert.deepEqual(packages(release, old).map(a => a.name).sort(), release.assets.map(a => a.name).sort());
  release.assets.push(original);
  assert.throws(() => packages(release, old), /one standard ZIP/);
});

test('reject inconsistent checksums and version even if the file digest matches', () => {
  for (const name of ['version.json', 'LucidDesk-0.30.2-windows-x64-setup.exe.sha256']) {
    const { files } = fixture();
    const file = files.find(f => f.name === name);
    file.data = Buffer.from(name === 'version.json' ? '{"version":"0.30.1"}' : 'abc  wrong.exe');
    file.hash = hash(file.data);
    file.size = file.data.length;
    assert.throws(() => verifyFiles(files, tag), /Wrong/);
  }
});

test('upload to a draft before publishing and never promote a backfilled tag', async () => {
  const source = fixture();
  const sent = [];
  for (const latest of [tag, 'v0.31.0']) {
    sent.length = 0;
    const methods = [];
    const call = async (method, path, body) => {
      methods.push(method);
      if (method === 'GET') return null;
      if (method === 'POST') {
        assert.equal(body.draft, true);
        assert.equal(body.target_commitish, source.commit);
        return { ...body, id: '42' };
      }
      assert.equal(sent.length, 7);
      assert.equal(body.draft, false);
      assert.equal(body.make_latest, String(tag === latest));
    };
    await mirror({ ...source, latest }, call, async (_, file) => sent.push(file));
    assert.deepEqual(methods, ['GET', 'POST', 'PATCH']);
    assert.deepEqual(sent, source.files);
  }
});

test('a published tag is verified by the caller without overwriting any files', async () => {
  await mirror(fixture(), async method => {
    assert.equal(method, 'GET');
    return { tag_name: tag, id: '42', draft: false };
  }, () => assert.fail('unexpected upload'));
});

test('sync the captured GitHub main SHA after verification, never the tag commit or a backfill', async t => {
  const source = { ...fixture(), mainSha: 'b'.repeat(40) };
  const fetched = [];
  t.mock.method(globalThis, 'fetch', async url => {
    const name = new URL(url).pathname.split('/').pop();
    fetched.push(name);
    return new Response(source.files.find(f => f.name === name).data);
  });
  for (const latest of [tag, 'v0.31.0']) {
    fetched.length = 0;
    const pushes = [];
    await verifyAndAdvanceMain(source, () => {
      assert.deepEqual(fetched, source.files.map(f => f.name));
      return latest;
    }, ref => pushes.push(ref));
    assert.deepEqual(pushes, latest === tag ? [source.mainSha + ':refs/heads/main'] : []);
  }
  await assert.rejects(verifyAndAdvanceMain({ ...source, mainSha: undefined },
    () => tag, () => assert.fail('unexpected push')), /Invalid GitHub main snapshot/);
});

test('request the CNB API media type when looking up the release', async t => {
  const lookup = t.mock.method(globalThis, 'fetch', async (url, init) => {
    assert.equal(url.origin, 'https://api.cnb.cool');
    assert.equal(init.headers.Accept, 'application/vnd.cnb.api+json');
    assert.equal(init.redirect, 'error');
    return Response.json({ tag_name: tag, id: '42', draft: false });
  });
  await mirror(fixture());
  assert.equal(lookup.mock.callCount(), 1);
});
