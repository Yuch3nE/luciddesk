import { useEffect, useRef, useState, type CSSProperties, type PointerEvent } from 'react';
import {
  ChevronLeft, ChevronRight, Expand, ExternalLink, FolderOpen, LayoutGrid,
  Moon, Palette, Search, SlidersHorizontal, Sun, X,
} from 'lucide-react';
import type { Locale } from '~/lib/i18n';

type Shot = { original: string; avif: string; webp: string; fallback: string };
type Pair = { light: Shot; dark: Shot };
type Props = {
  lang: Locale;
  panels: { label: string; desktop: Pair; folder: Pair; search: Pair }[];
  settings: { theme: Pair; views: Pair };
  hideHeading?: boolean;
};

function useSwipe(step: (by: number) => void) {
  const start = useRef<{ id: number; x: number; y: number } | null>(null);
  const dragged = useRef(false);
  return {
    onPointerDown(event: PointerEvent<HTMLElement>) {
      dragged.current = !event.isPrimary;
      start.current = null;
      if (!event.isPrimary || event.pointerType !== 'touch') return;
      event.currentTarget.setPointerCapture(event.pointerId);
      start.current = { id: event.pointerId, x: event.clientX, y: event.clientY };
    },
    onPointerCancel() {
      start.current = null;
    },
    onPointerUp(event: PointerEvent<HTMLElement>) {
      const origin = start.current;
      if (!origin || origin.id !== event.pointerId) return;
      start.current = null;
      const dx = event.clientX - origin.x;
      const dy = event.clientY - origin.y;
      // A short drag should neither open the viewer nor change the screenshot.
      dragged.current = Math.hypot(dx, dy) > 12;
      if (Math.abs(dx) >= 40 && Math.abs(dx) > Math.abs(dy) * 1.4) step(dx < 0 ? 1 : -1);
    },
    dragged,
  };
}

function Photo({ shot, alt, zoom = false }: { shot: Shot; alt: string; zoom?: boolean }) {
  const [shown, setShown] = useState(shot);
  const changing = shown.original !== shot.original;
  // The desktop layout reserves 19rem for the menu and 2rem for the gap.
  const sizes = zoom
    ? '(min-width: 48rem) min(96vw, calc(160vh - 14.22rem)), min(96vw, calc(160vh - 21.33rem))'
    : 'auto, (min-width: 72rem) 47rem, (min-width: 64rem) calc(100vw - 25rem), (min-width: 40rem) calc(100vw - 4rem), calc(100vw - 2.5rem)';

  function reveal(img: HTMLImageElement) {
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
      setShown(shot);
      return;
    }
    const fade = img.animate(
      [{ opacity: 0, transform: 'scale(1.012)' }, { opacity: 1, transform: 'scale(1)' }],
      { duration: 300, easing: 'ease-out', fill: 'forwards' },
    );
    fade.onfinish = () => {
      // A faster selection may have already removed this image.
      if (img.isConnected) setShown(shot);
    };
  }

  // Keep the last picture underneath until the next one has loaded and faded in.
  return (
    <span className="grid w-full overflow-hidden">
      {(changing ? [shown, shot] : [shot]).map(frame => {
        const current = frame === shot;
        const incoming = changing && current;
        return (
          <picture key={frame.original} aria-hidden={!current} className="col-start-1 row-start-1 block w-full">
            <source type="image/avif" srcSet={frame.avif} sizes={sizes}/>
            <img src={frame.fallback} srcSet={frame.webp} sizes={sizes} alt={current ? alt : ''} width="1920" height="1080"
              loading={zoom ? 'eager' : 'lazy'} decoding="async"
              onLoad={incoming ? event => reveal(event.currentTarget) : undefined}
              className={`block w-full ${zoom ? 'max-h-[calc(90dvh-12rem)] object-contain md:max-h-[calc(90dvh-8rem)]' : ''} ${incoming ? 'opacity-0' : ''}`}/>
          </picture>
        );
      })}
    </span>
  );
}

// Language changes replace the page body. Keep the selection in this tab until a reload.
let lastIndex = 0;
let lastMaterial = 0;
let previewDark: boolean | undefined;
let siteTheme: string | undefined;

export default function ScreenshotGallery({ lang, panels, settings, hideHeading = false }: Props) {
  const en = lang === 'en';
  const pick = (zh: string, english: string) => en ? english : zh;
  const [material, setMaterial] = useState(0);
  const shots = panels[material];
  const panelItems = [
    { shot: shots.desktop, Icon: LayoutGrid, short: pick('桌面', 'Desktop'), title: pick('桌面全景', 'Desktop overview'),
      detail: pick('常用工具、文件夹与搜索框', 'Apps, folders and search in one place') },
    { shot: shots.folder, Icon: FolderOpen, short: pick('文件夹', 'Folders'), title: pick('文件夹面板', 'Folder panels'),
      detail: pick('并排浏览图标与列表视图', 'Icon and list views side by side') },
    { shot: shots.search, Icon: Search, short: pick('搜索', 'Search'), title: pick('Everything 搜索', 'Everything search'),
      detail: pick('从桌面查找本地文件', 'Find local files from the desktop') },
  ];
  const items = [
    ...panelItems,
    { shot: settings.theme, Icon: Palette, short: pick('外观', 'Theme'), title: pick('主题与材质', 'Theme & materials'),
        detail: pick('选择面板材质和调节效果强度', 'Panel materials and effect strength') },
    { shot: settings.views, Icon: SlidersHorizontal, short: pick('视图', 'Views'), title: pick('文件夹面板设置', 'Folder panel settings'),
      detail: pick('选择打开方式和要显示的列', 'Navigation and visible columns') },
  ];
  const [index, setIndex] = useState(0);
  // Wait for the saved theme and selection before requesting the first preview.
  const [dark, setDark] = useState<boolean>();
  const dialog = useRef<HTMLDialogElement>(null);
  const item = items[index];
  const shot = dark ? item.shot.dark : item.shot.light;
  const isPanel = index < panelItems.length;
  const title = isPanel ? `${item.title} · ${shots.label}` : item.title;
  const alt = `${title} · ${item.detail}`;
  // Freeze the covered preview while the user pages through the viewer.
  const [covered, setCovered] = useState<{ shot: Shot; alt: string } | null>(null);
  function select(i: number) {
    lastIndex = i;
    setIndex(i);
  }
  const step = (by: number) => select((index + by + items.length) % items.length);
  const { dragged, ...swipe } = useSwipe(step);

  useEffect(() => {
    setIndex(lastIndex);
    setMaterial(lastMaterial);
    const sync = () => {
      // Language swaps also broadcast theme-updated, without changing the theme.
      const theme = document.documentElement.dataset.theme;
      if (theme !== siteTheme) previewDark = undefined;
      siteTheme = theme;
      setDark(previewDark ?? theme === 'dark');
    };
    sync();
    document.addEventListener('luciddesk:theme-updated', sync);
    return () => document.removeEventListener('luciddesk:theme-updated', sync);
  }, []);

  const materialSwitch = (inViewer: boolean) => (
    <div role="group" aria-label={pick('面板材质', 'Panel material')}
      className={`order-last flex w-full rounded-xl border border-line bg-surface p-1 text-xs sm:text-sm ${inViewer ? 'md:order-none md:w-auto' : 'lg:order-none lg:w-auto'}`}>
      {panels.map(({ label }, i) => (
        <button key={label} type="button" aria-pressed={isPanel && i === material} disabled={!isPanel}
          title={isPanel ? undefined : pick('在桌面、文件夹或搜索截图中切换材质', 'Choose a material in Desktop, Folders or Search')}
          onClick={() => { lastMaterial = i; setMaterial(i); }}
          className="min-h-9 flex-auto whitespace-nowrap rounded-lg px-1 font-medium text-muted transition-colors enabled:hover:text-heading disabled:opacity-60 aria-pressed:bg-elevated aria-pressed:text-heading aria-pressed:shadow-sm sm:px-3">
          {label}
        </button>
      ))}
    </div>
  );
  const themeSwitch = (
    <div role="group" aria-label={pick('截图主题', 'Screenshot theme')} className="relative inline-grid grid-cols-2 rounded-xl border border-line bg-surface p-1 text-sm">
      <span aria-hidden="true" className={`pointer-events-none absolute inset-0 col-start-1 col-end-2 row-start-1 row-end-2 rounded-lg bg-elevated shadow-sm transition-transform duration-200 ease-out ${dark ? 'translate-x-full' : ''}`}/>
      {[false, true].map(value => {
        const Icon = value ? Moon : Sun;
        return (
          <button key={String(value)} type="button" aria-pressed={value === (dark ?? false)} onClick={() => { previewDark = value; setDark(value); }}
            className="relative flex min-h-9 items-center justify-center gap-1.5 rounded-lg px-2.5 font-medium text-muted transition-colors duration-200 hover:text-heading aria-pressed:text-heading sm:px-4">
            <Icon size={16} aria-hidden="true" className="max-[22.5rem]:hidden"/>{value ? pick('深色', 'Dark') : pick('浅色', 'Light')}
          </button>
        );
      })}
    </div>
  );
  const control = 'inline-flex size-10 shrink-0 items-center justify-center rounded-xl text-default hover:bg-surface hover:text-heading';
  return (
    <>
      <div className={`mb-5 flex flex-wrap items-center gap-3 ${hideHeading ? 'justify-between' : 'justify-between'}`}>
        {!hideHeading && (
          <h2 className="font-heading text-2xl font-bold tracking-tight text-heading sm:text-3xl md:text-4xl lg:mr-auto">{pick('界面截图', 'Screenshots')}</h2>
        )}
        {materialSwitch(false)}
        {themeSwitch}
      </div>
      <div className="grid items-center gap-5 lg:grid-cols-[minmax(0,1fr)_19rem] lg:gap-8">
        <button type="button" aria-haspopup="dialog" aria-label={pick('放大查看', 'Enlarge') + ' ' + alt}
          {...swipe}
          onClick={event => {
            if (event.detail && dragged.current) return;
            setCovered({ shot, alt });
            dialog.current?.showModal();
          }}
          className="screenshot-stage-frame group relative aspect-video w-full cursor-zoom-in touch-pan-y touch-pinch-zoom overflow-hidden rounded-2xl bg-surface ring-1 ring-line">
          {dark === undefined
            ? <noscript><Photo shot={shot} alt={alt}/></noscript>
            : <Photo {...(covered ?? { shot, alt })}/>}
          <span className="absolute bottom-3 right-3 grid size-9 place-items-center rounded-xl bg-slate-950/65 text-white ring-1 ring-white/20 backdrop-blur-sm group-hover:bg-slate-950/90">
            <Expand size={18} aria-hidden="true"/>
          </span>
        </button>
        <div className="relative grid grid-cols-5 gap-1 lg:auto-rows-fr lg:grid-cols-1 lg:gap-2" role="group" aria-label={pick('选择截图', 'Choose a screenshot')}>
          <span aria-hidden="true" style={{ '--index': index } as CSSProperties}
            className="pointer-events-none absolute inset-0 col-start-1 col-end-2 row-start-1 row-end-2 translate-x-[calc(var(--index)*(100%+0.25rem))] rounded-xl border border-blue-500/25 bg-blue-500/10 transition-transform duration-300 ease-out lg:translate-x-0 lg:translate-y-[calc(var(--index)*(100%+0.5rem))]"/>
          {items.map(({ Icon, title, detail, short }, i) => (
            <button key={title} type="button" aria-label={title} aria-pressed={i === index} onClick={() => select(i)}
              className="group relative flex min-w-0 flex-col items-center gap-2 rounded-xl border border-transparent py-3 font-medium text-muted transition-colors duration-200 hover:aria-[pressed=false]:bg-surface aria-pressed:text-primary lg:flex-row lg:gap-3 lg:px-4 lg:text-left dark:aria-pressed:text-blue-300">
              <Icon size={21} className="shrink-0 transition-transform duration-200 group-aria-pressed:scale-110" aria-hidden="true"/>
              <span className="text-[11px] sm:text-sm lg:hidden">{short}</span>
              <span className="hidden lg:block">
                <span className="block font-semibold text-heading transition-colors duration-200 group-aria-pressed:text-inherit">{title}</span>
                <span className="mt-1 block text-[13px] font-normal leading-5 text-muted">{detail}</span>
              </span>
            </button>
          ))}
        </div>
      </div>
      <p aria-live="polite" className="mt-4 text-center text-sm text-muted lg:sr-only">{alt}</p>
      <dialog ref={dialog} aria-label={pick('放大截图', 'Screenshot viewer')}
        onClose={() => setCovered(null)}
        className="fixed inset-0 m-auto w-[96vw] max-w-[1920px] overflow-auto rounded-2xl bg-elevated text-heading shadow-2xl backdrop:bg-black/80"
        onClick={event => { if (event.target === event.currentTarget) dialog.current?.close(); }}
        onKeyDown={event => {
          if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
            event.preventDefault();
            step(event.key === 'ArrowLeft' ? -1 : 1);
          }
        }}>
        <div className="flex flex-wrap items-center justify-between gap-2 p-2 sm:px-4">
          {themeSwitch}
          {materialSwitch(true)}
          <div className="flex items-center">
            <a href={shot.original} target="_blank" rel="noopener noreferrer" className={control} aria-label={pick('打开原图', 'Open original')} title={pick('打开原图', 'Open original')}><ExternalLink size={19}/></a>
            <button type="button" className={control} aria-label={pick('关闭', 'Close')} onClick={() => dialog.current?.close()}><X size={22}/></button>
          </div>
        </div>
        {covered && <div {...swipe} className="touch-pan-y touch-pinch-zoom"><Photo shot={shot} alt={alt} zoom/></div>}
        <div className="flex items-center justify-center gap-2 p-2 sm:gap-5">
          <button type="button" className={control} aria-label={pick('上一张', 'Previous screenshot')} onClick={() => step(-1)}><ChevronLeft/></button>
          <span aria-live="polite" className="text-center text-sm font-medium sm:min-w-64">
            {title} <span className="ml-1 tabular-nums text-muted">{index + 1} / {items.length}</span>
          </span>
          <button type="button" className={control} aria-label={pick('下一张', 'Next screenshot')} onClick={() => step(1)}><ChevronRight/></button>
        </div>
      </dialog>
    </>
  );
}
