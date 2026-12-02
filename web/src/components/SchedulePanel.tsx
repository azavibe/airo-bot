import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { ChevronLeft, ChevronRight, Plus, Trash2, Repeat, CalendarClock } from 'lucide-react';
import { Agent } from '../types';
import { BotAvatar } from './BotAvatar';
import { inputClass } from './Dialogs';
import { useT } from '../i18n';

// The office's schedule: a month of what its bots will do, from the jobs
// they repeat ("every Monday at 9") and the tasks set for one date. Pick a
// day to see its tasks, or add one: what to do, which bot, when, and
// whether it repeats. The bot picks it up at that hour in its room
// (GET/POST /api/offices/:id/schedule).

interface Item {
  id: string;
  agent_id: string;
  agent_name: string;
  job: string;
  every: 'once' | 'day' | 'week' | 'month';
  weekday: number | null;
  day_of_month: number | null;
  hour: number;
  status: 'proposed' | 'active' | 'stopped' | 'done';
  run_on: string | null;
  when: string;
  last_run_at: string | null;
  created_at: string;
  /** `task`: an office task of the bot, set for that date; `job`: one it repeats. */
  kind?: 'task' | 'job';
  /** A task's own status (scheduled, running, completed, failed). */
  task_status?: string;
}

const call = async (url: string, method = 'GET', body?: unknown): Promise<any> => {
  let res: Response;
  try {
    res = await fetch(url, {
      method,
      headers: { Accept: 'application/json', ...(body ? { 'Content-Type': 'application/json' } : {}) },
      body: body ? JSON.stringify(body) : undefined,
    });
  } catch {
    throw new Error('Could not reach Airobot. Check your connection and try again.');
  }
  const data = await res.json().catch(() => null);
  if (!res.ok) throw new Error(data?.error || 'That did not work. Please try again.');
  return data;
};

/** YYYY-MM-DD of a local date. */
const iso = (d: Date) =>
  `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
/** Monday = 1 … Sunday = 7. */
const isoWeekday = (d: Date) => ((d.getDay() + 6) % 7) + 1;

/** Whether a job or task happens on a day. */
const happensOn = (item: Item, day: Date) => {
  if (item.status === 'stopped') return false;
  const key = iso(day);
  if (item.every === 'once') return item.run_on === key;
  // A repeating job shows from the day it was made.
  if (key < iso(new Date(item.created_at))) return false;
  if (item.every === 'day') return true;
  if (item.every === 'week') return isoWeekday(day) === item.weekday;
  return day.getDate() === item.day_of_month;
};

const HOURS = Array.from({ length: 24 }, (_, h) => h);

export const SchedulePanel: React.FC<{
  officeId: string;
  /** The office's bots, which tasks can be given to. */
  bots: Agent[];
  /** The owner adds and removes tasks; others look. */
  canEdit: boolean;
  onNotice?: (kind: 'ok' | 'error', text: string) => void;
}> = ({ officeId, bots, canEdit, onNotice }) => {
  const t = useT();
  const [items, setItems] = useState<Item[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const today = useMemo(() => new Date(), []);
  const [month, setMonth] = useState(() => new Date(today.getFullYear(), today.getMonth(), 1));
  const [selected, setSelected] = useState(() => iso(today));
  const [adding, setAdding] = useState(false);
  const [job, setJob] = useState('');
  const [bot, setBot] = useState('');
  const [hour, setHour] = useState(9);
  const [repeat, setRepeat] = useState<'once' | 'day' | 'week' | 'month'>('once');
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const data = await call(`/api/offices/${officeId}/schedule`);
      setItems(data.schedules ?? []);
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : t('That did not work. Please try again.'));
    }
  }, [officeId, t]);
  useEffect(() => {
    void load();
  }, [load]);
  useEffect(() => {
    if (!bot && bots.length > 0) setBot(bots.find((b) => b.name !== 'Architect')?.id ?? bots[0].id);
  }, [bots, bot]);

  // The month's days, from the Monday of its first week to the Sunday of its last.
  const days = useMemo(() => {
    const start = new Date(month);
    start.setDate(1 - (isoWeekday(start) - 1));
    const out: Date[] = [];
    for (let i = 0; i < 42; i++) {
      const d = new Date(start);
      d.setDate(start.getDate() + i);
      if (i >= 35 && d.getMonth() !== month.getMonth()) break;
      out.push(d);
    }
    return out;
  }, [month]);

  const selectedDate = useMemo(() => {
    const [y, m, d] = selected.split('-').map(Number);
    return new Date(y, m - 1, d);
  }, [selected]);
  const onDay = (day: Date) =>
    (items ?? []).filter((i) => happensOn(i, day)).sort((a, b) => a.hour - b.hour);
  const dayItems = onDay(selectedDate);
  const isPast = selected < iso(today);

  const add = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!job.trim() || !bot || busy) return;
    setBusy(true);
    try {
      await call(`/api/offices/${officeId}/schedule`, 'POST', {
        agent_id: bot,
        job: job.trim(),
        date: selected,
        hour,
        repeat,
        idempotency_key: `task-${Date.now()}-${Math.random().toString(36).slice(2)}`,
      });
      setJob('');
      setAdding(false);
      onNotice?.('ok', t('Added to the schedule.'));
      await load();
    } catch (err) {
      onNotice?.('error', err instanceof Error ? err.message : t('That did not work. Please try again.'));
    } finally {
      setBusy(false);
    }
  };

  const remove = async (item: Item) => {
    try {
      await call(`/api/schedules/${item.id}/delete`, 'POST', {});
      await load();
    } catch (err) {
      onNotice?.('error', err instanceof Error ? err.message : t('That did not work. Please try again.'));
    }
  };

  const monthName = month.toLocaleDateString(undefined, { month: 'long', year: 'numeric' });
  const weekdayNames = Array.from({ length: 7 }, (_, i) =>
    new Date(2024, 0, 1 + i).toLocaleDateString(undefined, { weekday: 'narrow' })
  );

  return (
    <div className="space-y-3">
      {/* Month */}
      <div className="glass-card p-3">
        <div className="flex items-center justify-between mb-2">
          <button
            type="button"
            onClick={() => setMonth(new Date(month.getFullYear(), month.getMonth() - 1, 1))}
            aria-label={t('Previous month')}
            className="w-7 h-7 rounded-lg flex items-center justify-center text-neutral-400 hover:text-white hover:bg-white/10"
          >
            <ChevronLeft className="w-4 h-4" />
          </button>
          <span className="text-[13px] font-semibold text-white capitalize">{monthName}</span>
          <button
            type="button"
            onClick={() => setMonth(new Date(month.getFullYear(), month.getMonth() + 1, 1))}
            aria-label={t('Next month')}
            className="w-7 h-7 rounded-lg flex items-center justify-center text-neutral-400 hover:text-white hover:bg-white/10"
          >
            <ChevronRight className="w-4 h-4" />
          </button>
        </div>
        <div className="grid grid-cols-7 gap-1 text-center" role="grid" aria-label={monthName}>
          {weekdayNames.map((w, i) => (
            <div key={i} className="text-[10px] text-neutral-500 pb-1">
              {w}
            </div>
          ))}
          {days.map((d) => {
            const key = iso(d);
            const count = items ? onDay(d).length : 0;
            const inMonth = d.getMonth() === month.getMonth();
            const on = key === selected;
            const isToday = key === iso(today);
            return (
              <button
                key={key}
                type="button"
                role="gridcell"
                aria-selected={on}
                aria-label={`${d.toLocaleDateString()}${count ? `, ${count}` : ''}`}
                onClick={() => setSelected(key)}
                className={`relative h-9 rounded-lg text-[12px] transition-colors ${
                  on
                    ? 'bg-accent text-accent-fg font-semibold'
                    : isToday
                      ? 'bg-white/10 text-white font-semibold'
                      : inMonth
                        ? 'text-neutral-200 hover:bg-white/[0.06]'
                        : 'text-neutral-600 hover:bg-white/[0.04]'
                }`}
              >
                {d.getDate()}
                {count > 0 && (
                  <span
                    aria-hidden="true"
                    className={`absolute bottom-1 left-1/2 -translate-x-1/2 flex gap-0.5`}
                  >
                    {Array.from({ length: Math.min(count, 3) }, (_, i) => (
                      <span key={i} className={`w-1 h-1 rounded-full ${on ? 'bg-accent-fg' : 'bg-sky-400'}`} />
                    ))}
                  </span>
                )}
              </button>
            );
          })}
        </div>
      </div>

      {/* The day */}
      <div className="flex items-center justify-between">
        <h3 className="text-[13px] font-semibold text-white">
          {selectedDate.toLocaleDateString(undefined, { weekday: 'long', day: 'numeric', month: 'long' })}
        </h3>
        {canEdit && bots.length > 0 && !adding && !isPast && (
          <button
            type="button"
            onClick={() => setAdding(true)}
            className="flex items-center gap-1 px-2.5 py-1 rounded-full bg-accent text-accent-fg text-[11.5px] font-semibold hover:bg-accent/90"
          >
            <Plus className="w-3.5 h-3.5 stroke-[2.5]" /> {t('Add task')}
          </button>
        )}
      </div>

      {adding && (
        <form onSubmit={add} className="glass-card p-3 space-y-2.5">
          <textarea
            autoFocus
            rows={2}
            value={job}
            onChange={(e) => setJob(e.target.value)}
            maxLength={500}
            placeholder={t('What should be done? e.g. Send the quote reminders')}
            aria-label={t('What should be done?')}
            className={`${inputClass} resize-none`}
          />
          <div className="grid grid-cols-2 gap-2">
            <label className="space-y-1">
              <span className="text-[10.5px] text-neutral-400">{t('Bot')}</span>
              <select value={bot} onChange={(e) => setBot(e.target.value)} className={inputClass}>
                {bots.map((b) => (
                  <option key={b.id} value={b.id}>
                    {b.name}
                  </option>
                ))}
              </select>
            </label>
            <label className="space-y-1">
              <span className="text-[10.5px] text-neutral-400">{t('Time')}</span>
              <select value={hour} onChange={(e) => setHour(Number(e.target.value))} className={inputClass}>
                {HOURS.map((h) => (
                  <option key={h} value={h}>
                    {`${String(h).padStart(2, '0')}:00`}
                  </option>
                ))}
              </select>
            </label>
          </div>
          <label className="block space-y-1">
            <span className="text-[10.5px] text-neutral-400">{t('Repeat')}</span>
            <select value={repeat} onChange={(e) => setRepeat(e.target.value as typeof repeat)} className={inputClass}>
              <option value="once">{t('Only this day')}</option>
              <option value="day">{t('Every day')}</option>
              <option value="week">{t('Every week on this weekday')}</option>
              <option value="month">{t('Every month on this date')}</option>
            </select>
          </label>
          <div className="flex justify-end gap-2 pt-0.5">
            <button type="button" onClick={() => setAdding(false)} className="px-3 py-1.5 rounded-xl text-xs text-neutral-300 hover:text-white hover:bg-white/10">
              {t('Cancel')}
            </button>
            <button
              type="submit"
              disabled={busy || !job.trim() || !bot}
              className="px-3.5 py-1.5 rounded-xl bg-accent text-accent-fg text-xs font-semibold hover:bg-accent/90 disabled:opacity-40"
            >
              {busy ? t('Working…') : t('Add task')}
            </button>
          </div>
        </form>
      )}

      {error && <p className="text-[12px] text-amber-300">{error}</p>}
      {items && dayItems.length === 0 && !adding && (
        <div className="glass-card p-4 text-center space-y-1.5">
          <CalendarClock className="w-5 h-5 text-neutral-500 mx-auto" />
          <p className="text-[12px] text-neutral-400">
            {canEdit && !isPast
              ? t('Nothing planned. Add a task, and its bot picks it up at that time.')
              : t('Nothing planned for this day.')}
          </p>
        </div>
      )}
      {dayItems.length > 0 && (
        <ul className="space-y-1.5">
          {dayItems.map((item) => (
            <li key={item.id} className="glass-card px-3 py-2.5 flex items-start gap-2.5">
              <span className="text-[11.5px] font-mono text-neutral-400 pt-0.5 w-10 flex-shrink-0">
                {`${String(item.hour).padStart(2, '0')}:00`}
              </span>
              <div className="flex-1 min-w-0">
                <div className={`text-[12.5px] ${item.status === 'done' ? 'text-neutral-500 line-through' : 'text-neutral-100'}`}>
                  {item.job}
                </div>
                <div className="mt-1 flex items-center gap-1.5 text-[11px] text-neutral-500">
                  <BotAvatar name={item.agent_name} id={item.agent_id} size={14} />
                  <span className="truncate">{item.agent_name}</span>
                  {item.every !== 'once' && (
                    <span className="flex items-center gap-0.5" title={item.when}>
                      · <Repeat className="w-3 h-3" /> {item.when}
                    </span>
                  )}
                  {item.status === 'proposed' && <span>· {t('waiting for your Start')}</span>}
                  {item.task_status === 'running' && <span>· {t('working on it')}</span>}
                  {item.task_status === 'failed' ? (
                    <span>· {t('failed')}</span>
                  ) : (
                    item.status === 'done' && <span>· {t('done')}</span>
                  )}
                </div>
              </div>
              {canEdit && item.status !== 'done' && item.task_status !== 'running' && (
                <button
                  type="button"
                  onClick={() => void remove(item)}
                  title={item.every === 'once' ? t('Delete') : t('Delete (every time)')}
                  aria-label={t('Delete {job}', { job: item.job })}
                  className="p-1 rounded-md text-neutral-500 hover:text-red-300"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
};
