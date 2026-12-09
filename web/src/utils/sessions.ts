// The office chat's sessions: the API calls and the words a row shows.
import type { AwaySummary, Note, SessionCounts, SessionRow, SessionShow } from '../types';
import { timeAgo } from './format';

/** The filters of the list, in the menu's order. */
export const SESSION_SHOWS: SessionShow[] = ['open', 'needs_you', 'working', 'failed', 'done', 'all'];

/** Each filter's name in the menu and on its button (English, translated
 *  where shown). */
export const SHOW_LABELS: Record<SessionShow, string> = {
  open: 'Open',
  needs_you: 'Needs you',
  working: 'Working',
  failed: 'Failed',
  done: 'Done',
  all: 'All',
};

/** A filter's name on its button and in the menu. "Open" has its own
 *  dictionary key, since the word alone is the verb elsewhere. */
const OPEN_KEY = 'Open (still going)';
export function showLabel(show: SessionShow, t: (s: string) => string): string {
  if (show !== 'open') return t(SHOW_LABELS[show]);
  const word = t(OPEN_KEY);
  return word === OPEN_KEY ? SHOW_LABELS.open : word;
}

/** The words of a session's state on its pill. */
export const STATE_LABELS: Record<SessionRow['state'], string> = {
  needs_you: 'Needs you',
  working: 'Working',
  failed: 'Failed',
  done: 'Done',
};

const JSON_HEADERS = { Accept: 'application/json' };

export interface SessionsPage {
  sessions: SessionRow[];
  counts: SessionCounts;
  next_cursor: string | null;
}

/** A page of a room's sessions, newest activity first. */
export async function fetchSessions(
  threadId: string,
  show: SessionShow,
  bot: string | null,
  cursor?: string | null
): Promise<SessionsPage> {
  const params = new URLSearchParams({ show });
  if (bot) params.set('bot', bot);
  if (cursor) params.set('cursor', cursor);
  const res = await fetch(`/threads/${threadId}/sessions?${params}`, { headers: JSON_HEADERS });
  if (!res.ok) throw new Error(`sessions ${res.status}`);
  const data = await res.json();
  return {
    sessions: Array.isArray(data?.sessions) ? data.sessions : [],
    counts: data?.counts ?? { open: 0, needs_you: 0, working: 0, failed: 0, done: 0, all: 0 },
    next_cursor: typeof data?.next_cursor === 'string' ? data.next_cursor : null,
  };
}

export interface SessionNotesPage {
  session: SessionRow;
  notes: Note[];
  has_more: boolean;
  earlier: number | null;
  last_read_seq: number;
}

/** A page of a session's messages, oldest first: the newest ones, those
 *  before `beforeSeq`, or those matching `q`. */
export async function fetchSessionNotes(
  sessionId: string,
  opts: { beforeSeq?: number | null; q?: string; limit?: number } = {}
): Promise<SessionNotesPage> {
  const params = new URLSearchParams({ limit: String(opts.limit ?? 50) });
  if (opts.beforeSeq != null) params.set('before_seq', String(opts.beforeSeq));
  if (opts.q) params.set('q', opts.q);
  const res = await fetch(`/sessions/${sessionId}/notes?${params}`, { headers: JSON_HEADERS });
  if (!res.ok) throw new Error(`session notes ${res.status}`);
  const data = await res.json();
  return {
    session: data.session,
    notes: Array.isArray(data?.notes) ? data.notes : [],
    has_more: !!data?.has_more,
    earlier: typeof data?.earlier === 'number' ? data.earlier : null,
    last_read_seq: typeof data?.last_read_seq === 'number' ? data.last_read_seq : 0,
  };
}

/** The person has seen a session up to `seq`. */
export async function markSessionRead(sessionId: string, seq: number): Promise<void> {
  await fetch(`/sessions/${sessionId}/read`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', ...JSON_HEADERS },
    body: JSON.stringify({ seq }),
  }).catch(() => undefined);
}

export async function fetchAway(threadId: string): Promise<AwaySummary | null> {
  const res = await fetch(`/threads/${threadId}/away`, { headers: JSON_HEADERS }).catch(() => null);
  if (!res?.ok) return null;
  return res.json();
}

export async function markAwaySeen(threadId: string): Promise<void> {
  await fetch(`/threads/${threadId}/away/seen`, { method: 'POST', headers: JSON_HEADERS }).catch(() => undefined);
}

/** A fresh first page merged into the rows already shown: the first page's
 *  window is replaced (rows that left the filter go), older rows loaded
 *  with "Show older sessions" stay. */
export function mergeFirstPage(shown: SessionRow[], fresh: SessionRow[], freshIsAll: boolean): SessionRow[] {
  if (freshIsAll) return fresh;
  const oldestFresh = fresh[fresh.length - 1];
  const inFresh = new Set(fresh.map((r) => r.id));
  const older = shown.filter(
    (r) =>
      !inFresh.has(r.id) &&
      !!oldestFresh &&
      (r.activity_at < oldestFresh.activity_at || (r.activity_at === oldestFresh.activity_at && r.id < oldestFresh.id))
  );
  return [...fresh, ...older];
}

/** What a session is doing, in words, for the line under its title:
 *  "waiting for your OK", "asked a question", "8 found so far", … `t`
 *  translates. */
export function stateWords(row: SessionRow, t: (s: string, v?: Record<string, string | number>) => string): string {
  switch (row.state) {
    case 'needs_you':
      if (row.status === 'waiting_approval' || row.outcome === 'needs_ok') return t('waiting for your OK');
      if (row.outcome === 'blocked') return row.outcome_note || t('blocked');
      return t('asked a question');
    case 'working':
      // The newest message, unless it only repeats the title (a chat just
      // started from the list).
      if (row.preview && row.preview.trim() !== row.title.trim()) return row.preview;
      return row.status === 'queued' ? t('waiting to start') : t('working');
    case 'failed':
      return row.outcome_note || (row.status === 'cancelled' ? t('cancelled') : t('failed'));
    default:
      if (row.outcome === 'nothing_to_do') return row.outcome_note || t('nothing to do');
      return t('done');
  }
}

/** The line under a session's title: "Ada · waiting for your OK · 25 min
 *  ago", or "Leo · 8 found so far · started 40 min ago". */
export function sessionMeta(row: SessionRow, t: (s: string, v?: Record<string, string | number>) => string): string {
  const who = row.bot_name || t('You');
  const when =
    row.state === 'working' ? t('started {when}', { when: timeAgo(row.created_at) }) : timeAgo(row.activity_at);
  return [who, stateWords(row, t), when].filter(Boolean).join(' · ');
}
