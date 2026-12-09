// Helpers for the chat's message column: day dividers, unread marks and
// collapsed bot steps.
import type { Note } from '../types';
import { questionsIn } from './markdown';

/** How many messages the chat loads at a time. */
export const NOTES_PAGE = 50;

/** A run this long of short bot steps folds into one line. */
export const MIN_STEP_RUN = 3;

/** A bot note sent by a bot (not a person). */
export const isBotNote = (note: Note): boolean => note.author_kind === 'agent' || !note.author_user_id;

/** A bot's short progress step: one plain line with nothing to answer or
 *  press. Bots post every message as `status`, so the shape decides.
 *  Never a person's message, a question, buttons or a card. */
export function isStep(note: Note): boolean {
  if (!isBotNote(note)) return false;
  if (note.kind && note.kind !== 'status') return false;
  if (note.actions?.length || note.cards?.length) return false;
  const body = note.body.trim();
  if (!body || body.length > 200 || body.includes('\n')) return false;
  return questionsIn(body).questions.length === 0;
}

/** Local calendar day of a time, for day dividers. */
export const dayKey = (iso: string): string => {
  const d = new Date(iso);
  return `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
};

/** "Today", "Yesterday", or the date. `today` and `yesterday` are the
 *  translated words. */
export function dayLabel(iso: string, today: string, yesterday: string, now = new Date()): string {
  const d = new Date(iso);
  const start = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((start(now) - start(d)) / 86_400_000);
  if (days === 0) return today;
  if (days === 1) return yesterday;
  return d.toLocaleDateString(undefined, {
    weekday: 'short',
    day: 'numeric',
    month: 'short',
    ...(d.getFullYear() !== now.getFullYear() ? { year: 'numeric' } : {}),
  });
}

// The newest message seen in each room, on this device.
// TODO(air): kept in the browser until sessions store reads on the server;
// another device or browser shows the same messages as new again.
const seenKey = (threadId: string) => `air.lastSeen.${threadId}`;

export function readLastSeen(threadId: string): number | null {
  try {
    const raw = localStorage.getItem(seenKey(threadId));
    const n = raw === null ? NaN : Number(raw);
    return Number.isFinite(n) ? n : null;
  } catch {
    return null;
  }
}

export function writeLastSeen(threadId: string, seq: number): void {
  try {
    const prev = readLastSeen(threadId);
    if (prev === null || seq > prev) localStorage.setItem(seenKey(threadId), String(seq));
  } catch {
    // Private windows may refuse storage; the chat works without it.
  }
}

/** The newest `seq` among notes the server has numbered. */
export const newestSeq = (notes: Note[]): number | null =>
  notes.reduce<number | null>((m, n) => (typeof n.seq === 'number' && (m === null || n.seq > m) ? n.seq : m), null);

/** The oldest `seq` among notes the server has numbered. */
export const oldestSeq = (notes: Note[]): number | null =>
  notes.reduce<number | null>((m, n) => (typeof n.seq === 'number' && (m === null || n.seq < m) ? n.seq : m), null);
