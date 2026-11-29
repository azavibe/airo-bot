import React, { useCallback, useEffect, useState } from 'react';
import { MessageCircle, ThumbsUp, ThumbsDown, X } from 'lucide-react';

// Admin → Front desk: who answers website visitors (Airo, in an office the
// admin owns), its limits, the funnel from visit to first task, and the
// conversations. Plain bars, no chart library. Like the rest of the admin
// page, it is in English only.

interface Settings {
  enabled: boolean;
  office_id: string | null;
  room_id: string | null;
  daily_cap_credits: number;
  visitor_daily_messages: number;
  model: string;
  spent_today: number;
  turn_credits: number;
}

interface Stats {
  days: number;
  funnel: { step: string; count: number }[];
  credits: { today: number; month: number; period: number; per_signup: number | null };
  survey: Record<string, unknown>[];
}

interface Conversation {
  visitor_id: string;
  last_seen_at: string;
  referrer: string | null;
  messages: number;
  thumbs_up: number;
  thumbs_down: number;
  outcome: 'signed_up' | 'handed_over' | 'left';
  first_message: string | null;
}

interface Transcript {
  profile: Record<string, unknown>;
  referrer: string | null;
  utm_source: string | null;
  messages: { id: string; from: string; text: string; rating: number | null; created_at: string }[];
}

const STEP_LABELS: Record<string, string> = {
  visits: 'Visited',
  chatted: 'Started a chat',
  three_messages: 'Wrote 3+ messages',
  office_in_chat: 'Set up an office in the chat',
  saw_get_started: 'Saw Get started',
  clicked_get_started: 'Clicked Get started',
  signed_up: 'Signed up',
  set_up_office: 'Set up an office',
  first_task: 'First task done',
};

const SURVEY_LABELS: Record<string, string> = {
  customers: 'Answering customers',
  leads: 'Leads and sales',
  invoices: 'Invoices and payments',
  other: 'Something else',
};

const OUTCOME_LABELS: Record<Conversation['outcome'], string> = {
  signed_up: 'Signed up',
  handed_over: 'Wants a person',
  left: 'Left',
};

const getJson = async (url: string) => {
  const res = await fetch(url, { headers: { Accept: 'application/json' } });
  if (!res.ok) throw new Error((await res.json().catch(() => ({}))).error || 'That did not load.');
  return res.json();
};

const fieldClass =
  'w-full px-3 py-2 rounded-xl bg-white/5 border border-white/10 text-white text-xs outline-none focus:border-white/30';

export const FrontDeskAdmin: React.FC = () => {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [offices, setOffices] = useState<{ id: string; name: string }[]>([]);
  const [hasKey, setHasKey] = useState(true);
  const [stats, setStats] = useState<Stats | null>(null);
  const [days, setDays] = useState(7);
  const [conversations, setConversations] = useState<Conversation[]>([]);
  const [open, setOpen] = useState<{ id: string; transcript: Transcript } | null>(null);
  const [draft, setDraft] = useState({ cap: '', perVisitor: '', model: '' });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const [desk, st, conv] = await Promise.all([
        getJson('/api/admin/front-desk'),
        getJson(`/api/admin/front-desk/stats?days=${days}`),
        getJson(`/api/admin/front-desk/conversations?days=${Math.max(days, 30)}`),
      ]);
      setSettings(desk.settings);
      setOffices(desk.offices || []);
      setHasKey(!!desk.has_ai_key);
      setDraft({
        cap: String(desk.settings.daily_cap_credits),
        perVisitor: String(desk.settings.visitor_daily_messages),
        model: desk.settings.model,
      });
      setStats(st);
      setConversations(conv.conversations || []);
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'That did not load.');
    }
  }, [days]);

  useEffect(() => {
    load();
  }, [load]);

  const save = async (patch: Record<string, unknown>) => {
    setBusy(true);
    try {
      const res = await fetch('/api/admin/front-desk', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
        body: JSON.stringify(patch),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(data.error || 'That did not save.');
      setSettings(data.settings);
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'That did not save.');
    } finally {
      setBusy(false);
    }
  };

  const openConversation = async (id: string) => {
    try {
      setOpen({ id, transcript: await getJson(`/api/admin/front-desk/conversations/${id}`) });
    } catch (e) {
      setError(e instanceof Error ? e.message : 'That did not load.');
    }
  };

  if (!settings) {
    return (
      <section className="space-y-2">
        <h2 className="text-xs font-semibold text-neutral-300 uppercase tracking-wider">Front desk</h2>
        <p className="text-xs text-neutral-500">{error ?? 'Loading…'}</p>
      </section>
    );
  }

  const top = stats?.funnel[0]?.count || 0;
  const capReached = settings.spent_today + settings.turn_credits > settings.daily_cap_credits;

  return (
    <section className="space-y-4">
      <div className="flex items-center justify-between gap-3">
        <h2 className="text-xs font-semibold text-neutral-300 uppercase tracking-wider">Front desk</h2>
        <label className="flex items-center gap-2 text-xs text-neutral-300">
          <input
            type="checkbox"
            checked={settings.enabled}
            disabled={busy || !settings.office_id}
            onChange={(e) => save({ enabled: e.target.checked })}
          />
          Airo answers visitors
        </label>
      </div>
      <p className="text-[11px] text-neutral-500 max-w-2xl">
        People who aren’t signed in chat with Airo, a sales bot in the office you choose, paid from that office’s credits.
        Airo answers only from that office’s profile and documents, so put there only what visitors may read. Every chat
        shows in the office’s Website room.
      </p>
      {!hasKey && (
        <p className="text-[11px] text-amber-300">This server has no OpenRouter key (OPENROUTER_API_KEY), so Airo can’t answer.</p>
      )}
      {error && <p className="text-[11px] text-red-300">{error}</p>}

      <div className="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-4 gap-3">
        <label className="space-y-1">
          <span className="text-[11px] text-neutral-400">Office that answers</span>
          <select
            className={fieldClass}
            value={settings.office_id ?? ''}
            disabled={busy}
            onChange={(e) => e.target.value && save({ office_id: e.target.value })}
          >
            <option value="">Choose an office…</option>
            {offices.map((o) => (
              <option key={o.id} value={o.id}>
                {o.name}
              </option>
            ))}
          </select>
        </label>
        <label className="space-y-1">
          <span className="text-[11px] text-neutral-400">
            Daily cap (credits; {settings.turn_credits} a reply)
          </span>
          <input
            className={fieldClass}
            inputMode="numeric"
            value={draft.cap}
            onChange={(e) => setDraft({ ...draft, cap: e.target.value })}
            onBlur={() => Number(draft.cap) !== settings.daily_cap_credits && save({ daily_cap_credits: Number(draft.cap) })}
          />
        </label>
        <label className="space-y-1">
          <span className="text-[11px] text-neutral-400">Messages per visitor a day</span>
          <input
            className={fieldClass}
            inputMode="numeric"
            value={draft.perVisitor}
            onChange={(e) => setDraft({ ...draft, perVisitor: e.target.value })}
            onBlur={() =>
              Number(draft.perVisitor) !== settings.visitor_daily_messages &&
              save({ visitor_daily_messages: Number(draft.perVisitor) })
            }
          />
        </label>
        <label className="space-y-1">
          <span className="text-[11px] text-neutral-400">Model (OpenRouter)</span>
          <input
            className={`${fieldClass} font-mono`}
            value={draft.model}
            onChange={(e) => setDraft({ ...draft, model: e.target.value })}
            onBlur={() => draft.model.trim() !== settings.model && save({ model: draft.model.trim() })}
          />
        </label>
      </div>

      <div className="flex flex-wrap items-center gap-x-5 gap-y-1 text-[11px] text-neutral-400">
        <span>
          Today: <span className="text-white">{settings.spent_today.toLocaleString()}</span> of{' '}
          {settings.daily_cap_credits.toLocaleString()} credits{capReached ? ' (reached: visitors get sign-up instead)' : ''}
        </span>
        {stats && (
          <>
            <span>
              This month: <span className="text-white">{stats.credits.month.toLocaleString()}</span>
            </span>
            <span>
              Per sign-up ({days} days):{' '}
              <span className="text-white">
                {stats.credits.per_signup == null ? '—' : stats.credits.per_signup.toLocaleString()}
              </span>
            </span>
          </>
        )}
      </div>

      {/* Funnel */}
      <div className="space-y-2">
        <div className="flex items-center gap-1">
          {[7, 30].map((d) => (
            <button
              key={d}
              onClick={() => setDays(d)}
              aria-pressed={days === d}
              className={`px-3 py-1 rounded-full text-[11px] ${
                days === d ? 'bg-white/10 text-white' : 'text-neutral-400 hover:text-white'
              }`}
            >
              {d} days
            </button>
          ))}
        </div>
        <div className="space-y-1.5">
          {stats?.funnel.map((s, i) => {
            const prev = i > 0 ? stats.funnel[i - 1].count : 0;
            const width = top > 0 ? Math.max(2, Math.round((s.count / top) * 100)) : 0;
            return (
              <div key={s.step} className="grid grid-cols-[140px_1fr_90px] items-center gap-3 text-[11px]">
                <span className="text-neutral-300 truncate">{STEP_LABELS[s.step] ?? s.step}</span>
                <span className="h-2 rounded-full bg-white/[0.06] overflow-hidden">
                  <span className="block h-full rounded-full bg-accent" style={{ width: `${width}%` }} />
                </span>
                <span className="text-right text-neutral-400">
                  <span className="text-white">{s.count}</span>
                  {i > 0 && prev > 0 ? ` · ${Math.round((s.count / prev) * 100)}%` : ''}
                </span>
              </div>
            );
          })}
        </div>
      </div>

      {stats && stats.survey.length > 0 && (
        <div className="space-y-2">
          <h3 className="text-[11px] font-semibold text-neutral-300">What visitors said</h3>
          <div className="flex flex-wrap gap-2">
            {Object.entries(
              stats.survey
                .filter((a) => a.moment !== 'signup' && typeof a.answer === 'string')
                .reduce<Record<string, number>>((acc, a) => {
                  const key = String(a.answer);
                  acc[key] = (acc[key] ?? 0) + 1;
                  return acc;
                }, {})
            )
              .sort((x, y) => y[1] - x[1])
              .map(([answer, count]) => (
                <span key={answer} className="px-2.5 py-1 rounded-full border border-white/10 text-[11px] text-neutral-300">
                  {SURVEY_LABELS[answer] ?? answer} <span className="text-white">{count}</span>
                </span>
              ))}
          </div>
          <ul className="text-[11px] text-neutral-400 space-y-0.5">
            {stats.survey
              .filter((a) => typeof a.text === 'string' && a.text)
              .slice(0, 20)
              .map((a, i) => (
                <li key={i}>
                  <span className="text-neutral-500">{a.moment === 'signup' ? 'Almost stopped them: ' : 'Would use it for: '}</span>
                  {String(a.text)}
                </li>
              ))}
          </ul>
        </div>
      )}

      {/* Conversations */}
      <div className="space-y-1.5">
        <h3 className="text-[11px] font-semibold text-neutral-300">Conversations</h3>
        {conversations.length === 0 ? (
          <p className="text-[11px] text-neutral-500">No visitor has written yet.</p>
        ) : (
          <ul className="glass-card divide-y divide-white/[0.06]">
            {conversations.slice(0, 50).map((c) => (
              <li key={c.visitor_id}>
                <button
                  onClick={() => openConversation(c.visitor_id)}
                  className="w-full text-left px-3 py-2 flex items-center gap-3 hover:bg-white/[0.03]"
                >
                  <MessageCircle className="w-3.5 h-3.5 text-neutral-500 flex-shrink-0" />
                  <span className="min-w-0 flex-1">
                    <span className="block text-[12px] text-neutral-200 truncate">{c.first_message || '…'}</span>
                    <span className="block text-[10.5px] text-neutral-500">
                      {new Date(c.last_seen_at).toLocaleString()} · {c.messages} messages
                      {c.referrer ? ` · from ${c.referrer}` : ''}
                    </span>
                  </span>
                  {(c.thumbs_up > 0 || c.thumbs_down > 0) && (
                    <span className="flex items-center gap-1.5 text-[10.5px] text-neutral-400 flex-shrink-0">
                      <ThumbsUp className="w-3 h-3" /> {c.thumbs_up}
                      <ThumbsDown className="w-3 h-3" /> {c.thumbs_down}
                    </span>
                  )}
                  <span
                    className={`text-[10.5px] px-2 py-0.5 rounded-full border flex-shrink-0 ${
                      c.outcome === 'signed_up'
                        ? 'border-emerald-400/40 text-emerald-300'
                        : c.outcome === 'handed_over'
                        ? 'border-amber-400/40 text-amber-300'
                        : 'border-white/10 text-neutral-400'
                    }`}
                  >
                    {OUTCOME_LABELS[c.outcome]}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>

      {open && (
        <div className="glass-card p-4 space-y-3">
          <div className="flex items-start justify-between gap-3">
            <div className="text-[11px] text-neutral-400 space-y-0.5">
              {Object.keys(open.transcript.profile || {}).length > 0 && (
                <div>
                  Learned: <span className="text-neutral-200">{JSON.stringify(open.transcript.profile)}</span>
                </div>
              )}
              {(open.transcript.referrer || open.transcript.utm_source) && (
                <div>
                  From: {open.transcript.referrer ?? '—'}
                  {open.transcript.utm_source ? ` (utm_source=${open.transcript.utm_source})` : ''}
                </div>
              )}
            </div>
            <button onClick={() => setOpen(null)} aria-label="Close" className="text-neutral-400 hover:text-white">
              <X className="w-4 h-4" />
            </button>
          </div>
          <div className="space-y-2 max-h-96 overflow-y-auto">
            {open.transcript.messages.map((m) => (
              <div key={m.id} className={`text-[12px] ${m.from === 'visitor' ? 'text-right' : ''}`}>
                <span className="text-[10.5px] text-neutral-500 block">
                  {m.from === 'visitor' ? 'Visitor' : m.from === 'airo' ? 'Airo' : 'Team'}
                  {m.rating === 1 ? ' · 👍' : m.rating === -1 ? ' · 👎' : ''}
                </span>
                <span className="text-neutral-200 whitespace-pre-wrap">{m.text}</span>
              </div>
            ))}
          </div>
        </div>
      )}
    </section>
  );
};
