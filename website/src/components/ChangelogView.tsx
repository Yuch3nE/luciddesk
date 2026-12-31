import { useMemo, useState } from 'react';
import {
  AlertTriangle,
  ArrowUpRight,
  Bot,
  ChevronDown,
  ChevronUp,
  Cpu,
  Download,
  FolderOpen,
  Gauge,
  Layers,
  LayoutGrid,
  List,
  Menu,
  Package,
  Plus,
  Power,
  RefreshCw,
  Search,
  SlidersHorizontal,
  Sparkles,
  Type,
  Wand2,
  Wrench,
  X,
} from 'lucide-react';
import ChangeBadge from './ChangeBadge';
import { Badge } from './ui/badge';
import { CHANGE_ORDER, changeTotalsLabel, matchesRelease, matchesReleaseMetadata, summarizeChanges, type ChangeType, type ReleaseScale, type TopicIconId } from '~/lib/change-types';
import type { Locale } from '~/lib/i18n';
import type { ChangelogEntry, ReleaseSearchRecord, RenderedChangeGroup } from '~/content/changelog';

const BAR_COLORS: Record<ChangeType, string> = {
  feature: 'bg-emerald-500',
  improvement: 'bg-blue-500',
  fix: 'bg-amber-500',
  performance: 'bg-violet-500',
  docs: 'bg-cyan-500',
  packaging: 'bg-indigo-500',
  removed: 'bg-rose-500',
  maintenance: 'bg-slate-400',
};

const FILTER_LABELS: Record<ChangeType, [string, string]> = {
  feature: ['新增', 'Added'],
  improvement: ['优化', 'Improved'],
  fix: ['修复', 'Fixed'],
  performance: ['性能', 'Performance'],
  docs: ['文档', 'Docs'],
  packaging: ['发布', 'Packaging'],
  removed: ['移除', 'Removed'],
  maintenance: ['维护', 'Maintenance'],
};

const SCALE_LABELS: Record<ReleaseScale, [string, string]> = {
  major: ['重磅更新', 'Major release'],
  feature: ['功能更新', 'Feature update'],
  maintenance: ['维护更新', 'Maintenance'],
};

function TopicIcon({ icon, className = 'size-4' }: { icon: TopicIconId; className?: string }) {
  switch (icon) {
    case 'feature': return <Plus className={className} aria-hidden="true" />;
    case 'improvement': return <Sparkles className={className} aria-hidden="true" />;
    case 'performance': return <Gauge className={className} aria-hidden="true" />;
    case 'fix': return <Wrench className={className} aria-hidden="true" />;
    case 'menu': return <Menu className={className} aria-hidden="true" />;
    case 'material': return <Sparkles className={className} aria-hidden="true" />;
    case 'tabs': return <Layers className={className} aria-hidden="true" />;
    case 'text': return <Type className={className} aria-hidden="true" />;
    case 'search': return <Search className={className} aria-hidden="true" />;
    case 'folder': return <FolderOpen className={className} aria-hidden="true" />;
    case 'gpu': return <Cpu className={className} aria-hidden="true" />;
    case 'agent': return <Bot className={className} aria-hidden="true" />;
    case 'startup': return <Power className={className} aria-hidden="true" />;
    case 'store': return <Package className={className} aria-hidden="true" />;
    case 'updater': return <RefreshCw className={className} aria-hidden="true" />;
    case 'settings': return <SlidersHorizontal className={className} aria-hidden="true" />;
    case 'desktop': return <LayoutGrid className={className} aria-hidden="true" />;
    case 'upgrade': return <AlertTriangle className={className} aria-hidden="true" />;
    default: return <Wand2 className={className} aria-hidden="true" />;
  }
}

export function BreakdownBar({
  counts,
  total,
  lang,
  compact = false,
}: {
  counts: { type: ChangeType; count: number }[];
  total: number;
  lang: Locale;
  compact?: boolean;
}) {
  if (total === 0 || counts.length === 0) return null;
  const en = lang === 'en';
  return (
    <div className={`cl-breakdown ${compact ? 'is-compact' : ''}`}>
      <div
        className="cl-breakdown-track"
        role="img"
        aria-label={counts.map(c => `${FILTER_LABELS[c.type][en ? 1 : 0]} ${c.count}`).join(', ')}
      >
        {counts.map(({ type, count }) => (
          <span
            key={type}
            className={`cl-breakdown-seg ${BAR_COLORS[type]}`}
            style={{ width: `${Math.max((count / total) * 100, 6)}%` }}
            title={`${FILTER_LABELS[type][en ? 1 : 0]} · ${count}`}
          />
        ))}
      </div>
      {!compact && (
        <div className="cl-breakdown-legend">
          {counts.map(({ type, count }) => (
            <span key={type} className="cl-breakdown-item">
              <span className={`cl-breakdown-dot ${BAR_COLORS[type]}`} aria-hidden="true" />
              <span>{FILTER_LABELS[type][en ? 1 : 0]}</span>
              <span className="tabular-nums opacity-75">{count}</span>
            </span>
          ))}
        </div>
      )}
    </div>
  );
}

export function CalloutBanner({
  group,
  lang,
  id,
}: {
  group: RenderedChangeGroup;
  lang: Locale;
  id?: string;
}) {
  const en = lang === 'en';
  const label = group.role === 'upgrade'
    ? (en ? 'Upgrade note' : '升级提示')
    : (en ? 'Known issue' : '已知说明');
  return (
    <section id={id} className="cl-callout" role="note">
      <div className="cl-callout-head">
        <span className="cl-callout-badge">
          <AlertTriangle className="size-3.5" aria-hidden="true" />
          {group.title !== label && group.title !== 'Upgrading' && <span>{label}</span>}
        </span>
        <h3 className="cl-callout-title">{group.title}</h3>
        <span className="cl-topic-count tabular-nums">{group.items.length}</span>
      </div>
      <ul className="cl-callout-list">
        {group.items.map((item, idx) => (
          <li key={idx} dangerouslySetInnerHTML={{ __html: item.html }} />
        ))}
      </ul>
    </section>
  );
}

function TopicCard({
  group,
  lang,
  id,
  headingLevel = 3,
  collapseAfter = 0,
}: {
  group: RenderedChangeGroup;
  lang: Locale;
  id?: string;
  headingLevel?: 2 | 3;
  collapseAfter?: number;
}) {
  const en = lang === 'en';
  const [expanded, setExpanded] = useState(false);
  const Heading = headingLevel === 2 ? 'h2' : 'h3';
  const collapsible = collapseAfter > 0 && group.items.length > collapseAfter;
  const shownItems = collapsible && !expanded ? group.items.slice(0, collapseAfter) : group.items;
  const hiddenCount = group.items.length - shownItems.length;

  return (
    <section id={id} className="cl-topic-card">
      <div className="cl-topic-body">
        <div className="cl-topic-head">
          <span className={`cl-topic-icon cl-icon-${group.icon}`}>
            <TopicIcon icon={group.icon} className="size-4" />
          </span>
          <Heading className="cl-topic-title">{group.title}</Heading>
          <span className="cl-topic-count tabular-nums">{group.items.length}</span>
        </div>
        <ul className="cl-items">
          {shownItems.map((item, idx) => (
            <li key={idx}>
              <ChangeBadge type={item.type} lang={lang} />
              <span className="cl-item-text" dangerouslySetInnerHTML={{ __html: item.html }} />
            </li>
          ))}
        </ul>
        {collapsible && (
          <button
            type="button"
            className="cl-expand-btn"
            onClick={() => setExpanded(v => !v)}
            aria-expanded={expanded}
          >
            {expanded ? (
              <>
                <ChevronUp className="size-3.5" aria-hidden="true" />
                <span>{en ? 'Show fewer' : '收起部分条目'}</span>
              </>
            ) : (
              <>
                <ChevronDown className="size-3.5" aria-hidden="true" />
                <span>{en ? `Show ${hiddenCount} more` : `展开其余 ${hiddenCount} 项`}</span>
              </>
            )}
          </button>
        )}
      </div>
    </section>
  );
}

export function ChangelogDetailBody({
  entry,
  lang,
}: {
  entry: ChangelogEntry;
  lang: Locale;
}) {
  const regular = entry.groups
    .map((group, index) => ({ group, index }))
    .filter(({ group }) => group.role === 'regular');
  const callouts = entry.groups
    .map((group, index) => ({ group, index }))
    .filter(({ group }) => group.role !== 'regular');

  return (
    <div className="cl-detail-stack">
      {entry.introduction.length > 0 && (
        <div className="cl-intro-card">
          {entry.introduction.map((html, idx) => (
            <p key={idx} dangerouslySetInnerHTML={{ __html: html }} />
          ))}
        </div>
      )}
      {callouts.map(({ group, index }) => (
        <CalloutBanner key={index} group={group} lang={lang} id={`${entry.id}-section-${index}`} />
      ))}
      <div className="cl-topic-stack">
        {regular.map(({ group, index }) => (
          <TopicCard
            key={index}
            group={group}
            lang={lang}
            id={`${entry.id}-section-${index}`}
            headingLevel={2}
          />
        ))}
      </div>
    </div>
  );
}

export function ChangelogStaticFallback({ entry, lang }: { entry: ChangelogEntry; lang: Locale }) {
  return (
    <div className="release-body">
      {entry.introduction.length > 0 && (
        <div className="release-intro">
          {entry.introduction.map((html, i) => <p key={i} dangerouslySetInnerHTML={{ __html: html }} />)}
        </div>
      )}
      {entry.groups.map((group, i) => (
        <section key={i} id={`${entry.id}-section-${i}`} className="release-section">
          <h3 className="release-section-title">{group.title}</h3>
          <ul className="release-items">
            {group.items.map((item, j) => (
              <li key={j}>
                <ChangeBadge type={item.type} lang={lang} />
                <span dangerouslySetInnerHTML={{ __html: item.html }} />
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}

export default function ChangelogView({
  entries,
  lang,
  searchIndex = [],
}: {
  entries: ChangelogEntry[];
  lang: Locale;
  searchIndex?: ReleaseSearchRecord[];
}) {
  const en = lang === 'en';
  const [activeType, setActiveType] = useState<ChangeType | 'all'>('all');
  const [query, setQuery] = useState('');
  const [density, setDensity] = useState<'cards' | 'compact'>('cards');

  const normalizedQuery = query.trim().toLowerCase();
  const isFiltering = activeType !== 'all' || normalizedQuery.length > 0;

  const availableTypes = useMemo(() => {
    const counts = new Map<ChangeType, number>();
    for (const entry of entries) {
      for (const c of entry.counts) {
        counts.set(c.type, (counts.get(c.type) ?? 0) + c.count);
      }
    }
    return CHANGE_ORDER.filter(t => (counts.get(t) ?? 0) > 0).map(t => ({ type: t, count: counts.get(t)! }));
  }, [entries]);

  const filteredEntries = useMemo(() => {
    if (!isFiltering) return entries;
    return entries.flatMap(entry => {
      const releaseMatches = matchesReleaseMetadata(entry, normalizedQuery);
      const groups = entry.groups.flatMap(group => {
        const titleMatches = normalizedQuery.length > 0 && group.title.toLowerCase().includes(normalizedQuery);
        const items = group.items.filter(item => {
          const typeOk = activeType === 'all' || item.type === activeType;
          const queryOk = releaseMatches || titleMatches || item.plain.toLowerCase().includes(normalizedQuery);
          return typeOk && queryOk;
        });
        return items.length > 0 ? [{ ...group, items }] : [];
      });
      if (groups.length === 0) return [];
      return [{ ...entry, groups, ...summarizeChanges(groups) }];
    });
  }, [entries, isFiltering, activeType, normalizedQuery]);

  const visibleVersions = useMemo(() => new Set(entries.map(e => e.version)), [entries]);
  const crossPageMatches = useMemo(() => {
    if (!normalizedQuery || searchIndex.length === 0) return [];
    return searchIndex
      .filter(record => !visibleVersions.has(record.version) && matchesRelease(record, activeType, normalizedQuery))
      .slice(0, 8);
  }, [activeType, normalizedQuery, searchIndex, visibleVersions]);

  return (
    <div className="cl-root">
      {/* Sticky Filter & Cross-Version Search Toolbar */}
      <div className="cl-toolbar" role="region" aria-label={en ? 'Filter releases' : '筛选与搜索更新'}>
        <div className="cl-filter-row" role="group" aria-label={en ? 'Filter by change type' : '按变更类型筛选'}>
          <button
            type="button"
            className={`cl-filter-pill ${activeType === 'all' ? 'is-active' : ''}`}
            onClick={() => setActiveType('all')}
            aria-pressed={activeType === 'all'}
          >
            {en ? 'All' : '全部'}
          </button>
          {availableTypes.map(({ type, count }) => (
            <button
              key={type}
              type="button"
              className={`cl-filter-pill ${activeType === type ? 'is-active' : ''}`}
              onClick={() => setActiveType(activeType === type ? 'all' : type)}
              aria-pressed={activeType === type}
            >
              <span>{FILTER_LABELS[type][en ? 1 : 0]}</span>
              <span className="tabular-nums opacity-75">{count}</span>
            </button>
          ))}
        </div>

        <div className="cl-toolbar-right">
          <label className="cl-search-wrap">
            <Search className="cl-search-icon size-4" aria-hidden="true" />
            <input
              type="search"
              className="cl-search-input"
              value={query}
              onChange={e => setQuery(e.target.value)}
              placeholder={en ? 'Search version or feature...' : '搜索版本号或功能关键词...'}
              aria-label={en ? 'Search releases' : '搜索更新记录'}
            />
            {query && (
              <button
                type="button"
                className="cl-search-clear"
                onClick={() => setQuery('')}
                aria-label={en ? 'Clear search' : '清空搜索'}
              >
                <X className="size-3.5" aria-hidden="true" />
              </button>
            )}
          </label>
          <div className="cl-density-switch" role="group" aria-label={en ? 'Layout view' : '切换视图'}>
            <button
              type="button"
              className={`cl-density-btn ${density === 'cards' ? 'is-active' : ''}`}
              onClick={() => setDensity('cards')}
              aria-pressed={density === 'cards'}
              title={en ? 'Topic cards' : '主题卡片视图'}
            >
              <LayoutGrid className="size-4" aria-hidden="true" />
            </button>
            <button
              type="button"
              className={`cl-density-btn ${density === 'compact' ? 'is-active' : ''}`}
              onClick={() => setDensity('compact')}
              aria-pressed={density === 'compact'}
              title={en ? 'Compact timeline' : '紧凑列表视图'}
            >
              <List className="size-4" aria-hidden="true" />
            </button>
          </div>
        </div>
      </div>

      {/* Cross-page search matches across all releases */}
      {crossPageMatches.length > 0 && (
        <div className="cl-cross-matches" role="status">
          <span className="cl-cross-label">
            {en ? 'Also matched in other releases:' : '其他历史版本中也匹配到：'}
          </span>
          <div className="cl-cross-links">
            {crossPageMatches.map(match => (
              <a key={match.version} href={`/changelog/${match.version}/`} className="cl-cross-pill">
                <span className="font-mono font-semibold">v{match.version}</span>
                <span className="opacity-75">{match.dateLabel}</span>
                <ArrowUpRight className="size-3.5 opacity-70" aria-hidden="true" />
              </a>
            ))}
          </div>
        </div>
      )}

      {/* Unified Left-Rail Timeline */}
      {filteredEntries.length > 0 ? (
        <div className={`cl-timeline ${density === 'compact' ? 'is-compact' : ''}`}>
          {filteredEntries.map(entry => {
            const regularGroups = entry.groups.filter(g => g.role === 'regular');
            const calloutGroups = entry.groups.filter(g => g.role !== 'regular');
            return (
              <section key={entry.version} id={entry.id} className={`cl-tl-row ${entry.latest ? 'is-latest' : ''}`}>
                <aside className="cl-tl-rail">
                  <div className="cl-tl-rail-inner">
                    <div className="flex flex-wrap items-center gap-2">
                      <a href={`/changelog/${entry.version}/`} className="cl-tl-version">
                        v{entry.version}
                      </a>
                      {entry.latest && (
                        <Badge className="border-primary/20 bg-primary/10 text-primary dark:text-blue-300">
                          {en ? 'Latest' : '最新'}
                        </Badge>
                      )}
                    </div>
                    <div className="cl-tl-date">
                      {entry.date ? <time dateTime={entry.date}>{entry.dateLabel}</time> : <span>{entry.dateLabel}</span>}
                    </div>
                    <div className="cl-tl-meta">
                      <span className="cl-scale-pill">{SCALE_LABELS[entry.scale][en ? 1 : 0]}</span>
                      <span className="text-xs text-muted tabular-nums">
                        {changeTotalsLabel(entry, lang)}
                      </span>
                    </div>
                    <BreakdownBar counts={entry.counts} total={entry.totalItems} lang={lang} compact />
                    <div className="cl-tl-links">
                      {entry.latest && (
                        <a href="/#download" className="cl-tl-download-link">
                          <Download className="size-3.5" aria-hidden="true" />
                          <span>{en ? 'Download' : '下载新版'}</span>
                        </a>
                      )}
                      <a href={`/changelog/${entry.version}/`} className="cl-tl-detail-link">
                        <span>{en ? 'Release page' : '版本详情'}</span>
                        <ArrowUpRight className="size-3.5" aria-hidden="true" />
                      </a>
                    </div>
                  </div>
                </aside>

                <div className="cl-tl-content">
                  {entry.introduction.length > 0 && (
                    <div className="cl-intro-inline">
                      {entry.introduction.map((html, i) => <p key={i} dangerouslySetInnerHTML={{ __html: html }} />)}
                    </div>
                  )}
                  {calloutGroups.map((group, idx) => (
                    <CalloutBanner key={`c-${idx}`} group={group} lang={lang} />
                  ))}
                  {density === 'cards' ? (
                    <div className="cl-topic-stack">
                      {regularGroups.map((group, idx) => (
                        <TopicCard
                          key={idx}
                          group={group}
                          lang={lang}
                          collapseAfter={isFiltering ? 0 : 5}
                        />
                      ))}
                    </div>
                  ) : regularGroups.length > 0 && (
                    <div className="cl-compact-card">
                      {regularGroups.map((group, idx) => (
                        <div key={idx} className="cl-compact-group">
                          <h3 className="cl-compact-title">
                            <TopicIcon icon={group.icon} className="size-3.5 text-primary" />
                            <span>{group.title}</span>
                          </h3>
                          <ul className="cl-items">
                            {group.items.map((item, j) => (
                              <li key={j}>
                                <ChangeBadge type={item.type} lang={lang} />
                                <span className="cl-item-text" dangerouslySetInnerHTML={{ __html: item.html }} />
                              </li>
                            ))}
                          </ul>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              </section>
            );
          })}
        </div>
      ) : (
        <div className="cl-empty">
          <p>{en ? 'No matching entries on this page.' : '当前页没有匹配的更新记录。'}</p>
          <button
            type="button"
            className="cl-action-secondary mt-3"
            onClick={() => { setActiveType('all'); setQuery(''); }}
          >
            {en ? 'Reset filters' : '重置筛选条件'}
          </button>
        </div>
      )}
    </div>
  );
}
