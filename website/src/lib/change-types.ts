export type ChangeType = 'feature' | 'improvement' | 'fix' | 'performance' | 'docs' | 'packaging' | 'removed' | 'maintenance';

export type TopicRole = 'regular' | 'upgrade' | 'known';

type SectionType = 'feature' | 'improvement' | 'performance' | 'fix';

export type TopicIconId =
  | SectionType
  | 'menu'
  | 'material'
  | 'tabs'
  | 'text'
  | 'search'
  | 'folder'
  | 'gpu'
  | 'agent'
  | 'startup'
  | 'store'
  | 'updater'
  | 'settings'
  | 'desktop'
  | 'upgrade'
  | 'default';

export type ReleaseScale = 'major' | 'feature' | 'maintenance';

// Fixed headings describe every item in the section. Older topical releases
// still use their original verb and keyword rules.
function sectionType(title: string): SectionType | undefined {
  if (/^(新功能|New features)$/i.test(title)) return 'feature';
  if (/^(改进|Improvements)$/i.test(title)) return 'improvement';
  if (/^(性能|Performance)$/i.test(title)) return 'performance';
  if (/^(修复|Fixes)$/i.test(title)) return 'fix';
}

export function changeType(section: string, entry: string): ChangeType | null {
  if (topicRole(section) === 'upgrade') return null;
  const fixed = sectionType(section);
  if (fixed) return fixed;
  if (/^(移除|删除|Removed?\b)/i.test(entry)) return 'removed';
  if (section === '新增功能') return 'feature';
  if (section === '问题修复') return 'fix';
  if (section === '性能优化') return 'performance';
  if (/^(使用说明|Documentation)$/i.test(section)) return 'docs';
  if (/^(安装与发布|发布流程|Packaging|Release process)$/i.test(section)) return 'packaging';
  if (/^(质量保障|维护更新|Quality checks|Maintenance)$/i.test(section)) return 'maintenance';
  if (/^(修复|解决|Fix(?:ed)?\b|Resolved?\b)/i.test(entry)) return 'fix';
  if (/^(新增|增加|Add(?:ed)?\b|Introduced?\b)/i.test(entry)) return 'feature';
  if (/(减少.*(?:开销|内存占用)|降低.*(?:开销|内存占用)|Reduce.*(?:overhead|memory usage)|GPU\s*加速|GPU\s+acceleration)/i.test(entry)) return 'performance';
  return 'improvement';
}

export function topicRole(title: string): TopicRole {
  if (/^(升级提示|从\s*[\d.]+\s*升级|Upgrade\s+notes?|Upgrading\b|Before\s+upgrading)/i.test(title)) return 'upgrade';
  if (/^(已知问题|Known\s+issues?)/i.test(title)) return 'known';
  return 'regular';
}

export function topicIcon(title: string): TopicIconId {
  if (topicRole(title) === 'upgrade') return 'upgrade';
  const fixed = sectionType(title);
  if (fixed) return fixed;
  if (/(右键菜单|菜单|context\s+menu|right-click|menu)/i.test(title)) return 'menu';
  if (/(液态玻璃|材质|壁纸|主题|liquid\s+glass|material|wallpaper|theme|mica|acrylic)/i.test(title)) return 'material';
  if (/(标签页|面板都能单独|单面板|面板层级|tabs?|per-panel|pane\s+settings|individual\s+panel)/i.test(title)) return 'tabs';
  if (/(文字|字色|对比度|可读性|text\s+read|contrast|legibility|font)/i.test(title)) return 'text';
  if (/(搜索|Everything|search|backup|备份)/i.test(title)) return 'search';
  if (/(文件夹|folder|preview|预览)/i.test(title)) return 'folder';
  if (/(显卡|GPU|性能|performance|graphics)/i.test(title)) return 'gpu';
  if (/(AI|助手|技能|CLI|Agent|skill)/i.test(title)) return 'agent';
  if (/(启动|startup|sign\s+in|login)/i.test(title)) return 'startup';
  if (/(Microsoft\s+Store|MSIX|商店|安装|发布|packaging)/i.test(title)) return 'store';
  if (/(更新与恢复|更新器|updater|recovery)/i.test(title)) return 'updater';
  if (/(设置|settings)/i.test(title)) return 'settings';
  if (/(桌面|拖放|分类|图标|desktop|drag|sort|classif)/i.test(title)) return 'desktop';
  return 'default';
}

export const CHANGE_ORDER: ChangeType[] = ['feature', 'improvement', 'performance', 'fix', 'docs', 'packaging', 'removed', 'maintenance'];

export function indexChangeText(groups: { title: string; items: string[] }[]) {
  const byType = new Map<ChangeType | null, Set<string>>();
  for (const { title, items } of groups) {
    for (const item of items) {
      const type = changeType(title, item);
      if (!byType.has(type)) byType.set(type, new Set());
      byType.get(type)!.add(title).add(item);
    }
  }
  return Array.from(byType, ([type, lines]) => ({ type, text: [...lines].join('\n').toLowerCase() }));
}

type ReleaseMetadata = { version: string; date: string | null };

export function matchesReleaseMetadata({ version, date }: ReleaseMetadata, query: string) {
  return `v${version}`.toLowerCase().includes(query) || (date?.includes(query) ?? false);
}

export function matchesRelease(
  record: ReleaseMetadata & { searchGroups: ReturnType<typeof indexChangeText> },
  activeType: ChangeType | 'all',
  query: string,
) {
  const releaseMatches = matchesReleaseMetadata(record, query);
  return record.searchGroups.some(group =>
    (activeType === 'all' || group.type === activeType) && (releaseMatches || group.text.includes(query))
  );
}

export function summarizeChanges(groups: { items: { type: ChangeType | null }[] }[]) {
  const amounts = new Map<ChangeType, number>();
  let totalItems = 0;
  let upgradeItems = 0;
  for (const group of groups) {
    for (const { type } of group.items) {
      if (type === null) {
        upgradeItems++;
      } else {
        totalItems++;
        amounts.set(type, (amounts.get(type) ?? 0) + 1);
      }
    }
  }
  const counts = CHANGE_ORDER.filter(type => amounts.has(type)).map(type => ({ type, count: amounts.get(type)! }));
  return { totalItems, upgradeItems, counts };
}

export function changeTotalsLabel({ totalItems, upgradeItems }: ReturnType<typeof summarizeChanges>, lang: 'zh' | 'en') {
  const updates = lang === 'en' ? `${totalItems} update${totalItems === 1 ? '' : 's'}` : `${totalItems} 项更新`;
  if (!upgradeItems) return updates;
  const notes = lang === 'en' ? `${upgradeItems} upgrade note${upgradeItems === 1 ? '' : 's'}` : `${upgradeItems} 条升级提示`;
  return totalItems ? `${updates} · ${notes}` : notes;
}

export function releaseScale(groups: { role: TopicRole; items: { type: ChangeType | null }[] }[]): ReleaseScale {
  const changes = groups.filter(g => g.role !== 'upgrade');
  const total = changes.reduce((sum, g) => sum + g.items.length, 0);
  const features = changes.reduce((sum, g) => sum + g.items.filter(i => i.type === 'feature').length, 0);
  if (total >= 14 || (changes.length >= 4 && features >= 4)) return 'major';
  if (features >= 2 || total >= 8) return 'feature';
  return 'maintenance';
}
