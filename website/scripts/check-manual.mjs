import assert from 'node:assert/strict';
import { readFile, access } from 'node:fs/promises';
import { resolve } from 'node:path';

const { version, assets } = JSON.parse(await readFile('src/data/repository.json', 'utf8'));
const release = JSON.parse(await readFile('dist/release.json', 'utf8'));
assert.equal(release.tag, version);
assert.deepEqual(release.assets, assets);
const sources = ['https://cnb.cool/yuchen95/luciddesk/-', 'https://github.com/Yuch3nE/luciddesk'];
const legacy = ['first-panel', 'panels', 'organize', 'search', 'preview', 'shortcuts', 'backup', 'troubleshooting'];
for (const [language, source] of [['zh', '../docs/usage.md'], ['en', '../docs/usage.en.md']]) {
  const home = JSON.parse(await readFile(`dist/_languages/${language}/index.json`, 'utf8')).body;
  for (const { name, sha256 } of [assets.installed, assets.portable, assets.standard]) {
    assert.match(sha256, /^[0-9a-f]{64}$/);
    assert.ok(home.includes(`data-sha256="${sha256}"`), `${language}: missing hash for ${name}`);
    for (const host of sources) {
      const url = `${host}/releases/download/${version}/${name}`;
      assert.ok(home.includes(`href="${url}"`), `${language}: missing ${url}`);
      assert.ok(home.includes(`href="${url}.sha256"`), `${language}: missing checksum for ${url}`);
    }
  }
  const markdown = await readFile(source, 'utf8');
  const payload = JSON.parse(await readFile(`dist/_languages/${language}/guide/index.json`, 'utf8'));
  const html = payload.body;
  if (markdown.includes('](cli.md#english-quick-start)')) {
    const agent = JSON.parse(await readFile(`dist/_languages/${language}/agent/index.json`, 'utf8'));
    assert.ok(html.includes('href="/agent/#connect"'), `${language}: missing CLI quick-start link`);
    assert.ok(agent.body.includes('id="connect"'), `${language}: missing Agent connection section`);
  }
  const ids = [...html.matchAll(/\bid="([^"]+)"/g)].map(match => match[1]);
  assert.equal(new Set(ids).size, ids.length, `${language}: duplicate anchors`);
  for (const id of legacy) assert.ok(ids.includes(id), `${language}: missing legacy anchor ${id}`);
  const headings = [...markdown.matchAll(/^## (.+)$/gm)];
  assert.equal([...html.matchAll(/<section\b/g)].length, headings.length, `${language}: missing chapters`);
  // Preserve the release source's version and status labels, without pinning
  // validation to one historical app release.
  for (const version of new Set(markdown.match(/\b\d+\.\d+\.\d+\b/g) ?? [])) assert.ok(html.includes(version));
  const unreleased = language === 'zh' ? '未发布' : 'Unreleased';
  if (markdown.includes(unreleased)) assert.ok(html.includes(unreleased));
  for (const [, target] of html.matchAll(/\bhref="#([^"]+)"/g)) {
    assert.ok(ids.includes(decodeURIComponent(target)), `${language}: broken chapter link ${target}`);
  }
  for (const [, target] of html.matchAll(/\b(?:href|src)="(\/[^"#?]*)[^"]*"/g)) {
    if (target.startsWith('//')) continue;
    const local = target.endsWith('/') ? `${target}index.html` : target;
    await access(resolve('dist', '.' + local));
  }
  assert.ok(!/href="(?:\.\.\/|[^/"#:]+\.md)/.test(html), `${language}: unresolved Markdown link`);
  console.log(`Manual ${language}: ${headings.length} chapters, legacy anchors, local links and release labels verified.`);
}
