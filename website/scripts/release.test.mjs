import test from 'node:test';
import assert from 'node:assert/strict';
import { validateRelease } from './update-repository.mjs';
import { changeType, indexChangeText, matchesRelease, topicIcon, topicRole, summarizeChanges, changeTotalsLabel, releaseScale } from '../src/lib/change-types.ts';
import { syncReleaseDocs, documents, correctReleaseNotes, publishedHistory, validateManualPair, validateReleaseDoc } from './sync-release-docs.mjs';
import { createHash } from 'node:crypto';
import { mkdtemp, mkdir, writeFile, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
const repo = {full_name:'Yuch3nE/luciddesk', stargazers_count:10};
test('release actions recognize English past tense without matching longer words', () => {
  for (const [entry, type] of [
    ['Added hover expansion', 'feature'], ['Introduced a menu', 'feature'],
    ['Fixed drag and drop', 'fix'], ['Resolved a display issue', 'fix'],
    ['Removed an option', 'removed'], ['Additional settings', 'improvement'],
  ]) assert.equal(changeType('Panels', entry), type);
  assert.equal(changeType('Documentation', 'Fixed a typo'), 'docs');
});
test('fixed bilingual headings determine badges and icons even with conflicting verbs', () => {
  for (const [zh, en, type] of [
    ['新功能', 'New features', 'feature'], ['改进', 'Improvements', 'improvement'],
    ['性能', 'Performance', 'performance'], ['修复', 'Fixes', 'fix'],
  ]) {
    for (const title of [zh, en]) {
      assert.equal(topicRole(title), 'regular');
      assert.equal(topicIcon(title), type);
      assert.equal(changeType(title, 'Removed the old option'), type);
      assert.equal(changeType(title, '新增 GPU 加速'), type);
    }
  }
  assert.equal(changeType('Panels', 'Removed the old option'), 'removed');
});

test('upgrade notes have their own count and cannot change the scale or match update filters', () => {
  for (const title of ['升级提示', 'Upgrading', 'Upgrade notes', 'Upgrading from 1.0.0']) {
    assert.equal(topicIcon(title), 'upgrade');
    const item = { type: changeType(title, 'Added a migration step') };
    assert.equal(item.type, null);
    const notes = { role: topicRole(title), items: [item, item] };
    const changes = { role: 'regular', items: Array(7).fill({ type: 'improvement' }) };
    const summary = summarizeChanges([notes, changes]);
    assert.deepEqual(summary, { totalItems: 7, upgradeItems: 2, counts: [{ type: 'improvement', count: 7 }] });
    assert.equal(releaseScale([notes, changes]), 'maintenance');
    assert.equal(changeTotalsLabel(summary, 'zh'), '7 项更新 · 2 条升级提示');
    assert.equal(changeTotalsLabel(summary, 'en'), '7 updates · 2 upgrade notes');
    assert.equal(changeTotalsLabel(summarizeChanges([notes]), 'zh'), '2 条升级提示');
  }
});

test('cross-page matches respect the selected type for text, headings and release metadata', () => {
  const record = {
    version: '1.2.3', date: '2027-01-01',
    searchGroups: indexChangeText([
      { title: '升级提示', items: ['旧版本未记录'] },
      { title: 'Panels', items: ['Fixed drag', 'Added tabs'] },
    ]),
  };
  assert.equal(matchesRelease(record, 'all', '旧版本未记录'), true);
  assert.equal(matchesRelease(record, 'fix', '旧版本未记录'), false);
  assert.equal(matchesRelease(record, 'fix', '升级提示'), false);
  assert.equal(matchesRelease(record, 'fix', 'panels'), true);
  assert.equal(matchesRelease(record, 'fix', 'tabs'), false);
  assert.equal(matchesRelease(record, 'feature', 'tabs'), true);
  for (const query of ['v1.2.3', '2027-01']) {
    assert.equal(matchesRelease(record, 'fix', query), true);
    assert.equal(matchesRelease(record, 'performance', query), false);
  }
});

test('other public document corrections reject wrong versions and incomplete content', () => {
  const valid = '<!-- release-doc-version: 0.23.0 -->\n# CLI\n## Usage\nInstructions';
  assert.equal(validateReleaseDoc(valid, '0.23.0'), true);
  assert.equal(validateReleaseDoc('Legacy document', '0.23.0'), false);
  assert.throws(() => validateReleaseDoc(valid, '0.24.0'), /version/);
  assert.throws(() => validateReleaseDoc('<!-- release-doc-version: 0.23.0 -->', '0.23.0'), /incomplete/);
});
test('manual corrections require matching bilingual release versions and content', () => {
  const valid = '<!-- manual-version: 0.23.0 -->\n# Manual\n## Start\nInstructions';
  assert.equal(validateManualPair([valid, valid], '0.23.0'), true);
  assert.equal(validateManualPair(['Legacy manual', 'Legacy manual'], '0.23.0'), false);
  for (const pair of [[valid, 'Legacy manual'], [valid, valid.replace('0.23.0', '0.24.0')], [valid, '<!-- manual-version: 0.23.0 -->']]) {
    assert.throws(() => validateManualPair(pair, '0.23.0'));
  }
});
const fixture = () => ({tag_name:'v0.23.0', draft:false, prerelease:false, published_at:'2026-10-24',
  assets:['LucidDesk-0.23.0-windows-x64-setup.exe','LucidDesk-0.23.0-windows-x64-portable.zip','LucidDesk-0.23.0-3f8928e-windows-x64-20261024-010000.zip']
    .flatMap(name => [name, name+'.sha256']).map((name, i) =>
      ({name, size:123, state:'uploaded', digest:'sha256:' + (i + 10).toString(16).repeat(64)}))});
test('accept complete latest stable release', () => {
  const metadata = validateRelease(repo, fixture(), 'v0.23.0');
  assert.equal(metadata.version, 'v0.23.0');
  assert.deepEqual(metadata.assets, {
    installed: {name:'LucidDesk-0.23.0-windows-x64-setup.exe', size:123, sha256:'a'.repeat(64)},
    portable: {name:'LucidDesk-0.23.0-windows-x64-portable.zip', size:123, sha256:'c'.repeat(64)},
    standard: {name:'LucidDesk-0.23.0-3f8928e-windows-x64-20261024-010000.zip', size:123, sha256:'e'.repeat(64)},
  });
});
test('reject missing or malformed GitHub digests, invalid sizes and duplicate assets', () => {
  for (const patch of [{digest:null}, {digest:'sha256:bad'}, {digest:'sha1:'+'a'.repeat(64)},
      {digest:'sha256:'+'z'.repeat(64)}, {size:1.5}, {size:512*1024*1024+1}]) {
    const release = fixture();
    Object.assign(release.assets[2], patch);
    assert.throws(() => validateRelease(repo, release));
  }
  const release = fixture();
  release.assets.push(release.assets[0]);
  assert.throws(() => validateRelease(repo, release), /Duplicate/);
});
test('accept a standard ZIP with its checksum and reject ambiguous ZIPs', () => {
  const release = fixture();
  const legacy = release.assets.splice(-2);
  const standard = 'LucidDesk-0.23.0-windows-x64-standard.zip';
  release.assets.push({...legacy[0], name:standard});
  assert.throws(() => validateRelease(repo, release), /checksum/);
  release.assets.push({...legacy[1], name:standard+'.sha256'});
  assert.equal(validateRelease(repo, release).version, release.tag_name);
  release.assets.push(...legacy);
  assert.throws(() => validateRelease(repo, release), /one ordinary ZIP/);
});
test('reject old deployment and malformed tags', () => {
  assert.throws(() => validateRelease(repo, fixture(), 'v0.22.2'));
  assert.throws(() => validateRelease(repo, {...fixture(), tag_name:'main'}));
});
test('reject draft, prerelease and unpublished release', () => {
  for (const patch of [{draft:true}, {prerelease:true}, {published_at:null}]) assert.throws(() => validateRelease(repo, {...fixture(), ...patch}));
});
test('reject incomplete, empty and uploading assets', () => {
  const missing = fixture(); missing.assets.pop();
  assert.throws(() => validateRelease(repo, missing));
  for (const patch of [{size:0}, {state:'uploading'}]) {
    const release = fixture(); Object.assign(release.assets[0], patch);
    assert.throws(() => validateRelease(repo, release));
  }
});

test('correct only the requested release, preserving tagged history and excluding future changes', () => {
  const tagged = '# Changelog\n\n## 0.23.0 · date\n\nOld notes\n\n## 0.22.2\n\nTagged history\n';
  const main = '# Changelog\n\n## 0.24.0\n\nFuture\n\n## 0.23.0 · date\n\nCorrected notes\n\n## 0.22.2\n\nChanged history\n';
  assert.equal(correctReleaseNotes(tagged, main, '0.23.0'), tagged.replace('Old notes', 'Corrected notes'));
  const intermediate = tagged.replace('## 0.22.2', '## 0.22.3\n\nIntermediate notes\n\n## 0.22.2');
  assert.equal(correctReleaseNotes(intermediate, main, '0.23.0'), tagged.replace('Old notes', 'Corrected notes'));
  assert.equal(correctReleaseNotes(tagged, main.replaceAll('\n', '\r\n'), '0.23.0').replaceAll('\r\n', '\n'), tagged.replace('Old notes', 'Corrected notes'));
  for (const invalid of ['## 0.24.0\n\nOther', '## 0.23.0\n\n', main + '\n## 0.23.0\n\nDuplicate', main + '\n## 0.23.0\n']) {
    assert.throws(() => correctReleaseNotes(tagged, invalid, '0.23.0'), /one nonempty/);
  }
});

test('manual history refresh requires the entire tagged sequence and excludes future notes', () => {
  const original = '# Released\n\n## 1.0.0 · date\n\n- Old\n\n## 0.9.0 · date\n\n- Older\n';
  const corrected = original.replace('Old\n', 'New\n').replace('Older', 'Revised');
  const main = corrected.replace('# Released', '# Main\n\n## 1.1.0 · date\n\n- Future');
  assert.equal(publishedHistory(original, main, '1.0.0'), corrected);
  for (const invalid of [main.replace('0.9.0', '0.8.0'), main.replace('0.9.0 · date', '0.9.0 · changed'),
    main.replace('- Revised', ''), main.split('## 0.9.0')[0], main + '\n## 0.8.0 · date\n\n- Extra\n']) {
    assert.throws(() => publishedHistory(original, invalid, '1.0.0'));
  }
});

test('import exact release documents and reject mismatched version or commit', async () => {
  const root = await mkdtemp(join(tmpdir(), 'luciddesk-release-test-'));
  try {
    const source = join(root, 'source');
    const target = join(root, 'build');
    await mkdir(source);
    execFileSync('git', ['init', source], {stdio:'pipe'});
    await writeFile(join(source, 'Cargo.toml'), '[workspace.package]\nversion = "0.23.0"\n');
    for (const file of documents) {
      await mkdir(dirname(join(source, file)), {recursive:true});
      await writeFile(join(source, file), `## 0.23.0 · 2026-10-24\n\n${file}\n`);
    }
    execFileSync('git', ['-C', source, 'add', '.']);
    execFileSync('git', ['-C', source, '-c', 'user.name=Test', '-c', 'user.email=test@example.invalid', 'commit', '-m', 'fixture'], {stdio:'pipe'});
    await syncReleaseDocs(source, target, 'v0.23.0');
    const manifest = JSON.parse(await readFile(join(target, 'website/public/release.json'), 'utf8'));
    assert.equal(manifest.tag, 'v0.23.0');
    assert.equal(Object.keys(manifest.documents).length, documents.length);
    const site = join(target, 'website');
    await mkdir(join(site, 'dist'));
    await mkdir(join(site, 'src/data'), {recursive:true});
    await writeFile(join(site, 'public/_headers'), '');
    const metadata = validateRelease(repo, fixture());
    const snapshot = join(site, 'src/data/repository.json');
    await writeFile(snapshot, JSON.stringify(metadata));
    const finalize = () => execFileSync(process.execPath, [fileURLToPath(new URL('./finalize-build.mjs', import.meta.url))],
      {cwd:site, env:{...process.env, RELEASE_DEPLOY:'1'}, stdio:'pipe'});
    finalize();
    const published = JSON.parse(await readFile(join(site, 'dist/release.json'), 'utf8'));
    assert.deepEqual(published, {...manifest, assets:metadata.assets});
    await writeFile(snapshot, JSON.stringify({...metadata, version:'v0.24.0'}));
    assert.throws(finalize, /Documentation and release assets must match/);
    for (const file of documents) assert.deepEqual(await readFile(join(source, file)), await readFile(join(target, file)));
    await assert.rejects(syncReleaseDocs(source, target, 'v0.24.0'), /version differ/);
    await assert.rejects(syncReleaseDocs(source, target, 'v0.23.0', '0'.repeat(40)), /stale deployment/);

    execFileSync('git', ['init', target], {stdio:'pipe'});
    for (const file of ['CHANGELOG.md', 'CHANGELOG.en.md']) {
      await writeFile(join(target, file), `## 0.24.0\n\nFuture\n\n## 0.23.0 · 2026-10-24\n\nCorrected ${file}\n`);
    }
    execFileSync('git', ['-C', target, 'add', '.']);
    execFileSync('git', ['-C', target, '-c', 'user.name=Test', '-c', 'user.email=test@example.invalid', 'commit', '-m', 'corrections'], {stdio:'pipe'});
    await syncReleaseDocs(source, target, 'v0.23.0', '', target);
    const updated = JSON.parse(await readFile(join(target, 'website/public/release.json'), 'utf8'));
    assert.equal(updated.commit, manifest.commit);
    assert.equal(updated.changelogCorrectionsCommit, execFileSync('git', ['-C', target, 'rev-parse', 'HEAD'], {encoding:'utf8'}).trim());
    for (const file of documents) {
      const bytes = await readFile(join(target, file));
      assert.equal(updated.documents[file], createHash('sha256').update(bytes).digest('hex'));
      if (file.startsWith('CHANGELOG')) {
        assert.match(bytes.toString(), /Corrected/);
        assert.doesNotMatch(bytes.toString(), /Future/);
        assert.doesNotMatch(await readFile(join(source, file), 'utf8'), /Corrected/);
      } else assert.deepEqual(bytes, await readFile(join(source, file)));
    }
    for (const file of ['docs/usage.md', 'docs/usage.en.md']) {
      await writeFile(join(target, file), '<!-- manual-version: 0.23.0 -->\n# Manual\n## Start\nCorrected manual');
    }
    await syncReleaseDocs(source, target, 'v0.23.0', '', target);
    const manualManifest = JSON.parse(await readFile(join(target, 'website/public/release.json'), 'utf8'));
    assert.equal(manualManifest.manualCorrectionsCommit, updated.changelogCorrectionsCommit);
    for (const file of ['docs/usage.md', 'docs/usage.en.md']) {
      const bytes = await readFile(join(target, file));
      assert.match(bytes.toString(), /Corrected manual/);
      assert.equal(manualManifest.documents[file], createHash('sha256').update(bytes).digest('hex'));
      assert.doesNotMatch(await readFile(join(source, file), 'utf8'), /Corrected manual/);
    }
    await writeFile(join(target, 'docs/cli.md'), '<!-- release-doc-version: 0.23.0 -->\n# CLI\n## Usage\nCorrected CLI');
    await syncReleaseDocs(source, target, 'v0.23.0', '', target);
    const docManifest = JSON.parse(await readFile(join(target, 'website/public/release.json'), 'utf8'));
    assert.deepEqual(docManifest.documentCorrections, {commit:updated.changelogCorrectionsCommit, files:['docs/cli.md']});
    const cliBytes = await readFile(join(target, 'docs/cli.md'));
    assert.match(cliBytes.toString(), /Corrected CLI/);
    assert.equal(docManifest.documents['docs/cli.md'], createHash('sha256').update(cliBytes).digest('hex'));
    assert.doesNotMatch(await readFile(join(source, 'docs/cli.md'), 'utf8'), /Corrected CLI/);
    // A stale privacy marker must identify the file and leave all build inputs intact.
    const privacy = await readFile(join(target, 'PRIVACY.en.md'));
    const manifestBefore = await readFile(join(target, 'website/public/release.json'));
    await writeFile(join(target, 'PRIVACY.en.md'), '<!-- release-doc-version: 0.22.0 -->\n# Privacy\n## Policy\n');
    await assert.rejects(syncReleaseDocs(source, target, 'v0.23.0', '', target),
      /PRIVACY\.en\.md: document version 0\.22\.0 must match release 0\.23\.0/);
    assert.deepEqual(await readFile(join(target, 'docs/cli.md')), cliBytes);
    assert.deepEqual(await readFile(join(target, 'website/public/release.json')), manifestBefore);
    await writeFile(join(target, 'PRIVACY.en.md'), privacy);
    // An invalid translation must not partially overwrite build inputs.
    await writeFile(join(target, 'CHANGELOG.en.md'), '## 0.24.0\n\nWrong version\n');
    const before = await readFile(join(target, 'CHANGELOG.md'));
    await assert.rejects(syncReleaseDocs(source, target, 'v0.23.0', '', target), /one nonempty/);
    assert.deepEqual(await readFile(join(target, 'CHANGELOG.md')), before);

    // A manual history refresh keeps non-changelog files on the tagged version.
    await assert.rejects(syncReleaseDocs(source, target, 'v0.23.0', '', '', true), /tagged_docs_only/);
    for (const file of ['CHANGELOG.md', 'CHANGELOG.en.md']) {
      await writeFile(join(target, file), '## 0.24.0\n\n- Future\n\n## 0.23.0 · 2026-10-24\n\n- Revised\n');
    }
    await writeFile(join(target, 'docs/usage.md'), '<!-- manual-version: 0.24.0 -->\n# Future\n## New\n');
    await syncReleaseDocs(source, target, 'v0.23.0', '', target, true);
    for (const file of documents) {
      if (file.startsWith('CHANGELOG')) {
        assert.equal(await readFile(join(target, file), 'utf8'), '## 0.23.0 · 2026-10-24\n\n- Revised\n');
      } else assert.deepEqual(await readFile(join(target, file)), await readFile(join(source, file)));
    }
  } finally { await rm(root, {recursive:true, force:true}); }
});
