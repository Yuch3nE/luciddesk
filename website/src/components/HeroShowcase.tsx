import { useEffect, useRef, useState, type CSSProperties } from 'react';
import { ArrowDown, Moon, Sparkles, Sun } from 'lucide-react';
import type { Locale } from '~/lib/i18n';

export interface HeroShot {
  avif: string;
  webp: string;
  fallback: string;
}

export interface HeroMaterialItem {
  id: string;
  label: string;
  dark: HeroShot;
  light: HeroShot;
}

function CrossfadeStage({ shot, alt }: { shot: HeroShot; alt: string }) {
  const [shown, setShown] = useState(shot);
  const targetRef = useRef(shot);
  targetRef.current = shot;
  const changing = shown.fallback !== shot.fallback;
  const sizes = '(min-width: 72rem) 64rem, (min-width: 40rem) calc(100vw - 4rem), calc(100vw - 2.5rem)';

  function reveal(img: HTMLImageElement, target: HeroShot) {
    if (!img.isConnected || img.dataset.revealed === '1' || targetRef.current.fallback !== target.fallback) return;
    img.dataset.revealed = '1';
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
      setShown(target);
      return;
    }
    const anim = img.animate(
      [
        { opacity: 0, transform: 'scale(1.012)' },
        { opacity: 1, transform: 'scale(1)' },
      ],
      { duration: 320, easing: 'cubic-bezier(.22, 1, .36, 1)', fill: 'forwards' },
    );
    anim.onfinish = () => {
      if (img.isConnected && targetRef.current.fallback === target.fallback) {
        setShown(target);
      }
    };
  }

  const frames = changing ? [shown, shot] : [shot];

  return (
    <span className="grid aspect-video w-full overflow-hidden">
      {frames.map(frame => {
        const isCurrent = frame.fallback === shot.fallback;
        const isIncoming = changing && isCurrent;
        return (
          <picture
            key={frame.fallback}
            aria-hidden={!isCurrent}
            className="col-start-1 row-start-1 block h-full w-full"
          >
            <source type="image/avif" srcSet={frame.avif} sizes={sizes} />
            <img
              src={frame.fallback}
              srcSet={frame.webp}
              sizes={sizes}
              alt={isCurrent ? alt : ''}
              width="1920"
              height="1080"
              loading="eager"
              decoding="async"
              fetchPriority={isCurrent ? 'high' : 'auto'}
              onLoad={isIncoming ? event => reveal(event.currentTarget, shot) : undefined}
              ref={isIncoming ? img => {
                if (img && img.complete && img.naturalWidth > 0) reveal(img, shot);
              } : undefined}
              className={`block h-full w-full object-cover ${isIncoming ? 'opacity-0' : ''}`}
            />
          </picture>
        );
      })}
    </span>
  );
}

export default function HeroShowcase({
  lang,
  items,
}: {
  lang: Locale;
  items: HeroMaterialItem[];
}) {
  const en = lang === 'en';
  const [index, setIndex] = useState(0);
  const [siteDark, setSiteDark] = useState<boolean | null>(null);
  const [overrideDark, setOverrideDark] = useState<boolean | null>(null);

  useEffect(() => {
    const sync = () => {
      setSiteDark(document.documentElement.dataset.theme === 'dark');
      setOverrideDark(null);
    };
    sync();
    document.addEventListener('luciddesk:theme-updated', sync);
    return () => document.removeEventListener('luciddesk:theme-updated', sync);
  }, []);

  const dark = overrideDark ?? (siteDark ?? false);
  const active = items[index] ?? items[0];
  const shot = dark ? active.dark : active.light;
  const alt = en
    ? `LucidDesk desktop with ${active.label} panel material (${dark ? 'dark' : 'light'} theme)`
    : `LucidDesk ${active.label}材质桌面实机界面（${dark ? '深色' : '浅色'}主题）`;

  return (
    <div className="hero-stage">
      <div className="hero-frame">
        <div className="hero-frame-viewport">
          {siteDark === null ? (
            <span className="block aspect-video w-full" aria-hidden="true" />
          ) : (
            <CrossfadeStage shot={shot} alt={alt} />
          )}
        </div>

        <div className="hero-dock">
          <div className="hero-dock-group">
            <span className="hero-dock-label" aria-hidden="true">
              <Sparkles className="size-3.5" />
            </span>
            <div
              className="hero-dock-tabs"
              role="tablist"
              aria-label={en ? 'Preview panel material' : '切换首屏面板材质'}
              style={{ '--count': items.length, '--active': index } as CSSProperties}
            >
              <span className="hero-dock-indicator" aria-hidden="true" />
              {items.map((item, i) => (
                <button
                  key={item.id}
                  type="button"
                  role="tab"
                  aria-selected={i === index}
                  onClick={() => setIndex(i)}
                  className={`hero-dock-tab ${i === index ? 'is-active' : ''}`}
                >
                  {item.label}
                </button>
              ))}
            </div>
          </div>

          <span className="hero-dock-divider" aria-hidden="true" />

          <button
            type="button"
            className="hero-dock-icon-btn"
            onClick={() => setOverrideDark(!dark)}
            aria-label={en ? (dark ? 'Switch to light preview' : 'Switch to dark preview') : (dark ? '切换浅色预览' : '切换深色预览')}
            title={en ? (dark ? 'Light preview' : 'Dark preview') : (dark ? '浅色预览' : '深色预览')}
          >
            {dark ? <Sun className="size-3.5" aria-hidden="true" /> : <Moon className="size-3.5" aria-hidden="true" />}
            <span className="hidden sm:inline">{en ? (dark ? 'Dark' : 'Light') : (dark ? '深色' : '浅色')}</span>
          </button>

          <a href="#screenshots" className="hero-dock-more">
            <span>{en ? 'All 5 materials' : '全部 5 种材质'}</span>
            <ArrowDown className="size-3.5" aria-hidden="true" />
          </a>
        </div>
      </div>
    </div>
  );
}
