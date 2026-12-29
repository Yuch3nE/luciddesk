import { BookOpen, Download, Sparkles, ShieldCheck } from 'lucide-react';

const icons = {
  installation: Download,
  guide: BookOpen,
  agent: Sparkles,
  privacy: ShieldCheck,
};

export default function HelpPageLinks({
  pages,
  current,
}: {
  pages: { slug: string; label: string }[];
  current: string;
}) {
  return (
    <div className="help-doc-links">
      {pages.map(item => {
        const Icon = icons[item.slug as keyof typeof icons];
        const active = current === item.slug;
        return (
          <a
            key={item.slug}
            href={`/${item.slug}/`}
            aria-current={active ? 'page' : undefined}
            className={`help-doc-link ${active ? 'is-active' : ''}`}
          >
            {Icon && (
              <span className="help-doc-link-icon" aria-hidden="true">
                <Icon className="size-4" />
              </span>
            )}
            <span>{item.label}</span>
          </a>
        );
      })}
    </div>
  );
}
