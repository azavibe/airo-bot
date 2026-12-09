import React, { useEffect, useRef, useState } from 'react';
import { Check, ListFilter, MessageSquare } from 'lucide-react';

import type { Agent, AwaySummary, SessionCounts, SessionRow, SessionShow } from '../types';
import { useT } from '../i18n';
import { BotAvatar } from './BotAvatar';
import { SESSION_SHOWS, sessionMeta, showLabel } from '../utils/sessions';

interface SessionListProps {
  rows: SessionRow[];
  counts: SessionCounts | null;
  show: SessionShow;
  /** The bot chosen in the filter (its id), or null for all bots. */
  bot: string | null;
  /** The bots of the filter's second group, already sorted A–Z. */
  bots: Agent[];
  loading: boolean;
  hasOlder: boolean;
  away: AwaySummary | null;
  onFilter: (show: SessionShow, bot: string | null) => void;
  onOpen: (row: SessionRow) => void;
  onShowOlder: () => Promise<void>;
  onMarkSeen: () => void;
}

/** The room's sessions, like a list of pull requests: one filter menu,
 *  what happened while you were away, and one row per session. */
export const SessionList: React.FC<SessionListProps> = ({
  rows,
  counts,
  show,
  bot,
  bots,
  loading,
  hasOlder,
  away,
  onFilter,
  onOpen,
  onShowOlder,
  onMarkSeen,
}) => {
  const t = useT();
  const [menuOpen, setMenuOpen] = useState(false);
  const [loadingOlder, setLoadingOlder] = useState(false);
  const menuRef = useRef<HTMLDivElement>(null);

  // The menu closes on a click outside it or Escape.
  useEffect(() => {
    if (!menuOpen) return;
    const onDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) setMenuOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setMenuOpen(false);
    };
    document.addEventListener('mousedown', onDown);
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('mousedown', onDown);
      document.removeEventListener('keydown', onKey);
    };
  }, [menuOpen]);

  const botName = bot ? bots.find((b) => b.id === bot)?.name : null;
  const label = showLabel(show, t) + (botName ? ` · ${botName}` : '');
  const shownCount = counts ? counts[show] : rows.length;
  const pick = (nextShow: SessionShow, nextBot: string | null) => {
    setMenuOpen(false);
    onFilter(nextShow, nextBot);
  };
  const showAway = !!away?.since && away.need_you + away.finished + away.failed > 0;

  const menuItem = (key: string, on: boolean, text: string, count: number | null, onSelect: () => void) => (
    <button
      key={key}
      type="button"
      role="menuitemradio"
      aria-checked={on}
      onClick={onSelect}
      className={`w-full h-[34px] px-2.5 rounded-lg flex items-center gap-2 text-left text-[13px] text-neutral-200 hover:bg-white/[0.06] transition-colors ${
        on ? 'bg-white/[0.08]' : ''
      }`}
    >
      <span className="w-3.5 flex-shrink-0 text-white">{on && <Check className="w-3.5 h-3.5" aria-hidden="true" />}</span>
      <span className="flex-1 min-w-0 truncate">{text}</span>
      {count !== null && <span className="text-[12px] text-neutral-500 tabular-nums">{count}</span>}
    </button>
  );

  return (
    <div className="flex-1 min-h-0 flex flex-col">
      {/* One filter menu, and how many sessions it shows */}
      <div ref={menuRef} className="relative flex-shrink-0 flex items-center gap-2 px-3 py-2 border-b border-white/[0.08]">
        <button
          type="button"
          aria-haspopup="menu"
          aria-expanded={menuOpen}
          onClick={() => setMenuOpen((o) => !o)}
          className="h-[30px] max-w-[70%] px-3 rounded-full border border-white/[0.12] bg-white/[0.06] text-[12.5px] font-semibold text-white flex items-center gap-1.5 hover:bg-white/[0.09] transition-colors"
        >
          <ListFilter className="w-3.5 h-3.5 flex-shrink-0" aria-hidden="true" />
          <span className="truncate">{label}</span>
          <span aria-hidden="true" className="text-neutral-400">▾</span>
        </button>
        <span className="text-[12px] text-neutral-500 whitespace-nowrap">
          {shownCount === 1 ? t('1 session') : t('{n} sessions', { n: shownCount })}
        </span>
        {menuOpen && (
          <div
            role="menu"
            aria-label={t('Filter sessions')}
            className="absolute top-[44px] left-3 z-30 w-60 max-h-[70vh] overflow-y-auto p-1.5 rounded-[14px] bg-[rgb(var(--c-surface-2))] border border-white/[0.12] shadow-2xl"
          >
            <div className="px-2.5 pt-1.5 pb-1 text-[11px] text-neutral-500">{t('Show')}</div>
            {SESSION_SHOWS.map((s) =>
              menuItem(`show:${s}`, show === s, showLabel(s, t), counts ? counts[s] : null, () => pick(s, bot))
            )}
            <div className="h-px my-1.5 mx-1 bg-white/[0.08]" />
            <div className="px-2.5 pt-1 pb-1 text-[11px] text-neutral-500">{t('Bot (A–Z)')}</div>
            {menuItem('bot:all', bot === null, t('All bots'), null, () => pick(show, null))}
            {bots.map((b) => menuItem(`bot:${b.id}`, bot === b.id, b.name, null, () => pick(show, b.id)))}
          </div>
        )}
      </div>

      <div className="flex-1 min-h-0 overflow-y-auto">
        {/* While you were away: one line; each part sets the filter */}
        {showAway && away && (
          <div className="mx-2.5 sm:mx-3 mt-3 mb-1 px-2.5 sm:px-3 py-2 rounded-xl bg-white/[0.04] border border-white/[0.08] flex items-center gap-2 text-[12px] sm:text-[12.5px] text-neutral-300">
            {/* On a phone the words give way first, so the counts stay. */}
            <span className="flex-1 min-w-0 flex items-center gap-1">
              <span className="min-w-0 truncate">{t('While you were away:')}</span>
              <span className="flex-shrink-0 whitespace-nowrap">
                {[
                  away.need_you > 0 && (
                    <button
                      key="need"
                      type="button"
                      onClick={() => onFilter('needs_you', null)}
                      className="font-semibold text-amber-300 hover:underline"
                    >
                      {t('{n} need you', { n: away.need_you })}
                    </button>
                  ),
                  away.finished > 0 && (
                    <button key="done" type="button" onClick={() => onFilter('done', null)} className="hover:underline hover:text-white">
                      {t('{n} finished', { n: away.finished })}
                    </button>
                  ),
                  away.failed > 0 && (
                    <button key="failed" type="button" onClick={() => onFilter('failed', null)} className="text-red-300 hover:underline">
                      {t('{n} failed', { n: away.failed })}
                    </button>
                  ),
                ]
                  .filter(Boolean)
                  .flatMap((part, n) => (n === 0 ? [part] : [<span key={`dot${n}`}> · </span>, part]))}
              </span>
            </span>
            <button
              type="button"
              onClick={onMarkSeen}
              aria-label={t('Mark seen')}
              title={t('Mark seen')}
              className="flex-shrink-0 h-6 min-w-6 flex items-center justify-center rounded-full text-[12px] text-neutral-400 hover:text-white transition-colors"
            >
              <Check className="w-3.5 h-3.5 sm:hidden" aria-hidden="true" />
              <span className="hidden sm:inline">{t('Mark seen')}</span>
            </button>
          </div>
        )}

        {rows.map((row) => (
          <button
            key={row.id}
            type="button"
            onClick={() => onOpen(row)}
            className="w-full flex items-center gap-2.5 px-4 py-[11px] text-left border-b border-white/[0.06] hover:bg-white/[0.04] transition-colors focus-visible:outline-none focus-visible:bg-white/[0.06]"
          >
            <span className="flex-1 min-w-0 flex flex-col gap-[3px]">
              <span className="flex items-center gap-1.5 min-w-0">
                <span className="text-[13.5px] font-semibold text-white truncate">{row.title}</span>
                {row.unread > 0 && (
                  <span
                    className="flex-shrink-0 min-w-[18px] h-4 px-1.5 rounded-full bg-white text-page text-[10.5px] font-semibold leading-4 text-center"
                    aria-label={t('{n} unread', { n: row.unread })}
                  >
                    {row.unread > 99 ? '99+' : row.unread}
                  </span>
                )}
              </span>
              <span className="text-[11.5px] text-neutral-400 truncate">{sessionMeta(row, t)}</span>
            </span>
            <span className="flex-shrink-0 flex items-center gap-2 text-[11.5px] text-neutral-500">
              {row.bot_name && <BotAvatar name={row.bot_name} id={row.bot_id ?? undefined} size={20} />}
              <span className="flex items-center gap-1 tabular-nums" title={t('{n} messages', { n: row.note_count })}>
                <MessageSquare className="w-3.5 h-3.5" aria-hidden="true" />
                {row.note_count}
              </span>
            </span>
          </button>
        ))}

        {rows.length === 0 && !loading && (
          <div className="px-6 py-12 text-center">
            <div className="text-sm font-medium text-neutral-300">
              {show === 'open' && !bot ? t('Nothing open') : t('No sessions here')}
            </div>
            <div className="text-xs text-neutral-400 mt-1 max-w-sm mx-auto">
              {show === 'open' && !bot
                ? t('Write below to start a session. Bots’ jobs, schedule runs and approvals show here too.')
                : t('Pick another filter to see more.')}
            </div>
          </div>
        )}

        {hasOlder && (
          <div className="flex justify-center py-2.5">
            <button
              type="button"
              disabled={loadingOlder}
              onClick={async () => {
                setLoadingOlder(true);
                try {
                  await onShowOlder();
                } finally {
                  setLoadingOlder(false);
                }
              }}
              className="h-7 px-3 rounded-full text-[12px] text-neutral-400 hover:text-white hover:bg-white/[0.05] transition-colors disabled:opacity-50"
            >
              {loadingOlder ? t('Loading…') : t('Show older sessions')}
            </button>
          </div>
        )}
      </div>
    </div>
  );
};
