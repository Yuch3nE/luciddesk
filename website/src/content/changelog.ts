import zhSource from '../../../CHANGELOG.md?raw';
import enSource from '../../../CHANGELOG.en.md?raw';
import type { Locale } from '~/lib/i18n';
import {
  changeType,
  releaseScale,
  topicIcon,
  topicRole,
  type ChangeType,
  type ReleaseScale,
  type TopicIconId,
  type TopicRole,
} from '~/lib/change-types';

export interface ChangeGroup {
  title: string;
  items: string[];
}

export interface Release {
  version: string;
  date: string | null;
  introduction: string[];
  groups: ChangeGroup[];
}

export interface RenderedChangeItem {
  html: string;
  plain: string;
  type: ChangeType;
}

export interface RenderedChangeGroup {
  title: string;
  role: TopicRole;
  icon: TopicIconId;
  items: RenderedChangeItem[];
}

export interface ChangelogEntry {
  version: string;
  id: string;
  date: string | null;
  dateLabel: string;
  latest: boolean;
  scale: ReleaseScale;
  totalItems: number;
  counts: { type: ChangeType; count: number }[];
  introduction: string[];
  groups: RenderedChangeGroup[];
}

export interface ReleaseSearchRecord {
  version: string;
  dateLabel: string;
  totalItems: number;
  searchText: string;
}

const categoryNames: Record<string, [string, string]> = {
  feat: ['新增功能', 'New features'], fix: ['问题修复', 'Fixes'],
  perf: ['性能优化', 'Performance'], changed: ['体验改进', 'Improvements'],
  docs: ['使用说明', 'Documentation'], build: ['安装与发布', 'Packaging'],
  ci: ['发布流程', 'Release process'], test: ['质量保障', 'Quality checks'],
};

const HTML_COMMENT = /^<!--[\s\S]*?-->$/;
const ANCHOR_TAG = /^<a\s+(?:id|name)=["'][^"']+["']\s*><\/a>$/i;

export function parseChangelog(source: string, lang: Locale): Release[] {
  const releases: Release[] = [];
  let release: Release | undefined;
  let group: ChangeGroup | undefined;
  for (const line of source.split(/\r?\n/)) {
    const trimmed = line.trim();
    const heading = line.match(/^## (\d+\.\d+\.\d+)\s*·\s*(.+)$/);
    if (heading) {
      release = { version: heading[1], date: /^\d{4}-\d{2}-\d{2}$/.test(heading[2]) ? heading[2] : null, introduction: [], groups: [] };
      releases.push(release);
      group = undefined;
      continue;
    }
    if (!release || HTML_COMMENT.test(trimmed) || ANCHOR_TAG.test(trimmed)) continue;
    if (line.startsWith('### ')) {
      const title = line.slice(4).trim();
      group = { title: categoryNames[title]?.[lang === 'zh' ? 0 : 1] ?? title, items: [] };
      release.groups.push(group);
    } else if (line.startsWith('- ')) {
      if (!group) {
        group = { title: lang === 'zh' ? '本次更新' : 'What changed', items: [] };
        release.groups.push(group);
      }
      group.items.push(line.slice(2).trim());
    } else if (trimmed) {
      // Continuations belong to the preceding bullet; prose before groups is a release note.
      if (group?.items.length && /^\s+/.test(line)) group.items[group.items.length - 1] += ` ${trimmed}`;
      else release.introduction.push(trimmed);
    }
  }
  return releases;
}

export const releasesByLocale = { zh: parseChangelog(zhSource, 'zh'), en: parseChangelog(enSource, 'en') };
const zhVersions = releasesByLocale.zh.map(release => release.version).join(',');
if (zhVersions !== releasesByLocale.en.map(release => release.version).join(',')) throw new Error('Chinese and English changelog versions must match.');

export const PAGE_SIZE = 8;
export const releaseId = (version: string) => `v${version.replaceAll('.', '-')}`;
export const releaseDate = (date: string, lang: Locale) =>
  new Intl.DateTimeFormat(lang === 'en' ? 'en-US' : 'zh-CN', { year: 'numeric', month: 'long', day: 'numeric', timeZone: 'UTC' })
    .format(new Date(`${date}T00:00:00Z`));

const KEYBOARD_TOKEN = /^(?:(?:Ctrl|Alt|Shift|Win|Cmd|Meta)\s*\+\s*)*(?:Esc|Enter|Tab|Space|Delete|Backspace|Home|End|PageUp|PageDown|F(?:[1-9]|1[0-2])|Shift|Ctrl|Alt|Win|[A-Z0-9])$/i;

// Changelog entries use inline code, keyboard shortcuts, and bold text. Escape first; do not execute raw HTML.
export const inlineNote = (value: string) => value.replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
  .replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')
  .replace(/`([^`]+)`/g, (_, token: string) => (KEYBOARD_TOKEN.test(token.trim()) ? `<kbd>${token}</kbd>` : `<code>${token}</code>`))
  .replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');

export const plainNote = (value: string) => value
  .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
  .replace(/`([^`]+)`/g, '$1')
  .replace(/\*\*([^*]+)\*\*/g, '$1')
  .trim();

const COUNT_ORDER: ChangeType[] = ['feature', 'improvement', 'fix', 'performance', 'docs', 'packaging', 'removed', 'maintenance'];

function countTypes(items: { type: ChangeType }[]): { type: ChangeType; count: number }[] {
  const map = new Map<ChangeType, number>();
  for (const item of items) map.set(item.type, (map.get(item.type) ?? 0) + 1);
  return COUNT_ORDER.filter(t => map.has(t)).map(t => ({ type: t, count: map.get(t)! }));
}

export function buildChangelogEntry(release: Release, lang: Locale, latest: boolean): ChangelogEntry {
  const groups: RenderedChangeGroup[] = release.groups.map(group => ({
    title: group.title,
    role: topicRole(group.title),
    icon: topicIcon(group.title),
    items: group.items.map(item => {
      const plain = plainNote(item);
      return { html: inlineNote(item), plain, type: changeType(group.title, plain) };
    }),
  }));

  const allItems = groups.flatMap(g => g.items);
  const dateLabel = release.date
    ? releaseDate(release.date, lang)
    : lang === 'en' ? 'Feature baseline · Not a standalone release' : '功能基线 · 未单独发布';

  return {
    version: release.version,
    id: releaseId(release.version),
    date: release.date,
    dateLabel,
    latest,
    scale: releaseScale(groups),
    totalItems: allItems.length,
    counts: countTypes(allItems),
    introduction: release.introduction.map(inlineNote),
    groups,
  };
}

export function buildSearchIndex(lang: Locale): ReleaseSearchRecord[] {
  return releasesByLocale[lang].map(release => {
    const totalItems = release.groups.reduce((sum, g) => sum + g.items.length, 0);
    const dateLabel = release.date
      ? releaseDate(release.date, lang)
      : lang === 'en' ? 'Baseline' : '功能基线';
    const snippets = [
      release.version,
      `v${release.version}`,
      release.date ?? '',
      ...release.groups.map(g => g.title),
      ...release.groups.flatMap(g => g.items.map(plainNote)),
    ];
    return {
      version: release.version,
      dateLabel,
      totalItems,
      searchText: snippets.join(' ').toLowerCase(),
    };
  });
}
