import React, { useEffect, useState } from 'react';
import { Minus, Square, Copy, X, ListChecks, PanelLeftClose, PanelLeftOpen, Plus, Search, Menu } from 'lucide-react';
import { UpdateButton } from './UpdateButton';
import { useT } from '../i18n';

// The bar across the top, the same in the desktop app and in a browser:
// the logo, New office, Search and the sidebar toggle over the sidebar
// (the toggle at its right edge), and Approvals on the right. The desktop
// window has no system title bar (src-tauri/src/lib.rs), so there the bar is
// also the drag area (double-click maximizes) and has the window buttons;
// macOS keeps its traffic lights over the page, so there it leaves room.
// TODO(air): the browser's bar has room on the right where the desktop has
// its window buttons; what goes there is still to decide.

type TauriWindow = {
  minimize: () => Promise<void>;
  toggleMaximize: () => Promise<void>;
  close: () => Promise<void>;
  isMaximized: () => Promise<boolean>;
  onResized: (cb: () => void) => Promise<() => void>;
};

const currentWindow = (): TauriWindow | null => {
  try {
    const w = (window as any).__TAURI__?.window;
    return w?.getCurrentWindow ? (w.getCurrentWindow() as TauriWindow) : null;
  } catch {
    return null;
  }
};

export const isDesktopApp = (): boolean => !!(window as any).__TAURI__;
const isMac = (): boolean => /Mac/i.test(navigator.platform || navigator.userAgent);

interface TopBarProps {
  /** Approvals waiting; shown as a badge on the Approvals button. */
  approvalsCount?: number;
  approvalsActive?: boolean;
  onOpenApprovals?: () => void;
  /** The left sidebar shrunk to icons. */
  sidebarCollapsed?: boolean;
  onToggleSidebar?: () => void;
  onNewOffice?: () => void;
  onOpenSearch?: () => void;
  /** On a phone: opens the sidebar (offices, rooms, pages) as a drawer. */
  onOpenMenu?: () => void;
}

export const TopBar: React.FC<TopBarProps> = ({
  approvalsCount = 0,
  approvalsActive = false,
  onOpenApprovals,
  sidebarCollapsed = false,
  onToggleSidebar,
  onNewOffice,
  onOpenSearch,
  onOpenMenu,
}) => {
  const [win] = useState(currentWindow);
  const [maximized, setMaximized] = useState(false);
  const t = useT();

  useEffect(() => {
    if (!win) return;
    let unlisten: (() => void) | undefined;
    const sync = () => win.isMaximized().then(setMaximized).catch(() => {});
    sync();
    win
      .onResized(sync)
      .then((fn) => (unlisten = fn))
      .catch(() => {});
    return () => unlisten?.();
  }, [win]);

  const mac = isMac();
  // Traffic lights sit over the page only in the macOS app.
  const lights = !!win && mac;
  // Over the sidebar: the shell's padding (16px) plus the sidebar, which is
  // 3 of the main grid's 12 columns (14px gaps). Shrunk to its 68px rail,
  // the logo and name hide and the three buttons sit over the rail.
  const rail = sidebarCollapsed && !lights;
  const overSidebar = sidebarCollapsed ? (rail ? '88px' : undefined) : 'calc((100vw - 186px) / 4 + 44px)';
  const railButton = rail ? 'md:w-6' : '';
  const iconButton =
    'w-7 h-7 flex-shrink-0 rounded-lg flex items-center justify-center text-neutral-400 hover:text-white hover:bg-white/10 transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/40';

  const button =
    'h-full w-11 flex items-center justify-center text-neutral-400 hover:text-white hover:bg-white/10 transition-colors';

  return (
    <div
      data-tauri-drag-region
      className="h-9 flex-shrink-0 flex items-stretch justify-between select-none"
    >
      <div
        data-tauri-drag-region
        className={`flex items-center gap-1 min-w-0 pr-1 md:w-[var(--over-sidebar)] ${lights ? '' : 'pl-3 md:pl-4'} ${
          rail ? 'md:!pl-3 md:!pr-0 md:gap-0.5' : ''
        }`}
        style={
          {
            paddingLeft: lights ? 76 : undefined,
            '--over-sidebar': overSidebar,
          } as React.CSSProperties
        }
      >
        {onOpenMenu && (
          <button type="button" onClick={onOpenMenu} className={`${iconButton} md:hidden -ml-1 mr-0.5`} title={t('Menu')} aria-label={t('Menu')}>
            <Menu className="w-[18px] h-[18px]" />
          </button>
        )}
        {!lights && (
          <img
            src="/assets/airobot-logo.svg"
            alt=""
            className={`w-4 h-4 opacity-80 pointer-events-none ${rail ? 'md:hidden' : ''}`}
            draggable={false}
          />
        )}
        <span data-tauri-drag-region className={`ml-1 mr-2 text-[12px] font-medium text-neutral-400 truncate ${rail ? 'md:hidden' : ''}`}>
          Airobot
        </span>
        {onNewOffice && (
          <button type="button" onClick={onNewOffice} className={`${iconButton} ${railButton}`} title={t('New office')} aria-label={t('New office')}>
            <span className="w-[18px] h-[18px] rounded-full bg-accent text-accent-fg flex items-center justify-center">
              <Plus className="w-3 h-3 stroke-[2.5]" />
            </span>
          </button>
        )}
        {onOpenSearch && (
          <button
            type="button"
            onClick={onOpenSearch}
            className={`${iconButton} ${railButton}`}
            title={`${t('Search')} (${mac ? '⌘K' : 'Ctrl K'})`}
            aria-label={t('Search')}
          >
            <Search className="w-4 h-4" />
          </button>
        )}
        <span data-tauri-drag-region className={`flex-1 self-stretch ${rail ? 'md:hidden' : ''}`} />
        {onToggleSidebar && (
          <button
            type="button"
            onClick={onToggleSidebar}
            className={`${iconButton} ${railButton} hidden md:flex`}
            title={sidebarCollapsed ? t('Show the sidebar') : t('Shrink the sidebar to icons')}
            aria-label={sidebarCollapsed ? t('Show the sidebar') : t('Shrink the sidebar to icons')}
          >
            {sidebarCollapsed ? <PanelLeftOpen className="w-4 h-4" /> : <PanelLeftClose className="w-4 h-4" />}
          </button>
        )}
      </div>
      <span data-tauri-drag-region className="flex-1" />
      <div className="flex items-stretch">
        <UpdateButton place="bar" />
        {onOpenApprovals && (
          <button
            type="button"
            onClick={onOpenApprovals}
            aria-current={approvalsActive ? 'page' : undefined}
            className={`relative h-full px-3 flex items-center gap-1.5 text-[12px] transition-colors ${
              approvalsActive ? 'text-white bg-white/10' : 'text-neutral-400 hover:text-white hover:bg-white/10'
            }`}
            title={approvalsCount > 0 ? t('Approvals: {n} waiting for your OK', { n: approvalsCount }) : t('Approvals')}
            aria-label={approvalsCount > 0 ? t('Approvals, {n} waiting', { n: approvalsCount }) : t('Approvals')}
          >
            <ListChecks className="w-4 h-4" />
            {approvalsCount > 0 && (
              <span className="min-w-[18px] h-[18px] px-1 rounded-full bg-white text-page text-[10.5px] font-semibold flex items-center justify-center">
                {approvalsCount > 99 ? '99+' : approvalsCount}
              </span>
            )}
          </button>
        )}
      {win && !mac && (
        <div className="flex items-stretch">
          <button type="button" className={button} onClick={() => win.minimize()} title={t('Minimize')} aria-label={t('Minimize')}>
            <Minus className="w-4 h-4" />
          </button>
          <button
            type="button"
            className={button}
            onClick={() => win.toggleMaximize()}
            title={maximized ? t('Restore') : t('Maximize')}
            aria-label={maximized ? t('Restore') : t('Maximize')}
          >
            {maximized ? <Copy className="w-3.5 h-3.5 -scale-x-100" /> : <Square className="w-3.5 h-3.5" />}
          </button>
          <button
            type="button"
            className={`${button} hover:!bg-red-600 hover:!text-white`}
            onClick={() => win.close()}
            title={t('Close (Airobot keeps running in the tray)')}
            aria-label={t('Close')}
          >
            <X className="w-4 h-4" />
          </button>
        </div>
      )}
      </div>
    </div>
  );
};
