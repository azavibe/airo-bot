import { useCallback, useEffect, useRef, useState } from 'react';

// The front desk (docs/plans/front-desk.md): for someone who isn't signed
// in, Airo leads the conversation in the chat with quick replies, and
// answers what they type. This holds its state: whether it's open, the
// conversation (kept on the server, tied to this browser's cookie), the
// quick replies for where it is, and sending. When it's switched off,
// `send` says so and the app falls back to keeping the message and
// opening sign-up.

export interface DeskMessage {
  id: string;
  from: 'visitor' | 'airo' | 'person';
  text: string;
  rating?: number | null;
  /** Airo suggested getting started with this reply. */
  cta?: boolean;
  /** Written by AI (not the scripted flow); only these can be rated. */
  ai?: boolean;
  /** Arrived in this visit (not loaded from earlier), so it may be read aloud. */
  fresh?: boolean;
}

/** A quick reply under Airo's latest message. Tapping one answers at once.
 *  `signup` and `apps` are done by the page; `setup` asks the server first,
 *  which answers with what to set up. */
export interface DeskChip {
  id: string;
  label: string;
  action?: 'setup' | 'signup' | 'apps' | null;
}

/** What to set up for a guest, from what they chose in the chat. */
export interface DeskSetup {
  kind: 'setup';
  business_type: string;
  teams: string[];
  goals: string;
  /** "My salon", or what they typed. */
  company_name: string;
}

export interface FrontDesk {
  enabled: boolean;
  name: string;
  keepDays: number;
  messages: DeskMessage[];
  /** Quick replies for where the conversation is now. */
  chips: DeskChip[];
  /** That place in the conversation (a step of src/front_desk_flow.json). */
  step: string;
  waiting: boolean;
  /** Sends a message; resolves false when Airo can't answer (closed or limited). */
  send: (text: string) => Promise<boolean>;
  /** Taps a quick reply (or the page's own `system.done` / `system.setup_failed`);
   *  resolves with what the page should set up, if anything. */
  choose: (chipId: string) => Promise<{ ok: boolean; setup?: DeskSetup }>;
  rate: (id: string, rating: 1 | -1) => void;
  event: (kind: 'cta_clicked' | 'survey_answer', data?: Record<string, unknown>) => void;
}

const json = (body: unknown) => ({
  method: 'POST',
  headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
  body: JSON.stringify(body),
});

const newKey = () =>
  typeof crypto !== 'undefined' && 'randomUUID' in crypto ? crypto.randomUUID() : `${Date.now()}-${Math.random()}`;

/** Where this visit came from, for the admin's funnel (no third party sees it). */
function origin() {
  const params = new URLSearchParams(window.location.search);
  return {
    referrer: document.referrer || undefined,
    utm_source: params.get('utm_source') || undefined,
    utm_medium: params.get('utm_medium') || undefined,
    utm_campaign: params.get('utm_campaign') || undefined,
    path: window.location.pathname,
  };
}

export function useFrontDesk(isGuest: boolean): FrontDesk {
  const [enabled, setEnabled] = useState(false);
  const [name, setName] = useState('Airo');
  const [keepDays, setKeepDays] = useState(90);
  const [messages, setMessages] = useState<DeskMessage[]>([]);
  const [chips, setChips] = useState<DeskChip[]>([]);
  const [step, setStep] = useState('start');
  const [waiting, setWaiting] = useState(false);
  const started = useRef(false);

  useEffect(() => {
    if (!isGuest || started.current) return;
    started.current = true;
    (async () => {
      try {
        const res = await fetch('/api/front-desk', { headers: { Accept: 'application/json' } });
        if (!res.ok) return;
        const data = await res.json();
        setName(data.name || 'Airo');
        setKeepDays(data.keep_days || 90);
        if (!data.enabled) return;
        // Airo speaks first: its greeting is the first message, not stored.
        const greeting: DeskMessage = { id: 'greeting', from: 'airo', text: data.greeting || '' };
        setMessages(data.greeting ? [greeting] : []);
        setChips((data.chips || []) as DeskChip[]);
        setEnabled(true);
        await fetch('/api/front-desk/visit', json({ ...origin(), idempotency_key: newKey() }));
        const list = await fetch('/api/front-desk/messages', { headers: { Accept: 'application/json' } });
        if (list.ok) {
          const body = await list.json();
          const earlier = (body.messages || []) as DeskMessage[];
          setMessages(data.greeting ? [greeting, ...earlier] : earlier);
          if (body.step) setStep(body.step);
          if (Array.isArray(body.chips)) setChips(body.chips as DeskChip[]);
        }
      } catch {
        // The front desk is optional; without it the guest pages still work.
      }
    })();
  }, [isGuest]);

  // One message (typed, or a quick reply shown as its label) and Airo's
  // answer. Quick replies hide until the answer brings the next ones.
  const post = useCallback(
    async (body: { text?: string; chip?: string }, shown: string | null) => {
      if (!enabled) return { ok: false };
      const tempId = `local-${newKey()}`;
      const before = chips;
      if (shown !== null) setMessages((prev) => [...prev, { id: tempId, from: 'visitor', text: shown }]);
      setChips([]);
      setWaiting(true);
      try {
        const res = await fetch('/api/front-desk/messages', json({ ...body, idempotency_key: newKey() }));
        const data = res.ok ? await res.json() : null;
        if (!data || data.limited || !data.reply) {
          setMessages((prev) => prev.filter((m) => m.id !== tempId));
          setChips(before);
          if (data?.why === 'closed') setEnabled(false);
          return { ok: false };
        }
        setMessages((prev) => [...prev, { id: data.reply_id, from: 'airo', text: data.reply, cta: !!data.cta, ai: !!data.ai, fresh: true }]);
        setChips((data.chips || []) as DeskChip[]);
        if (data.step) setStep(data.step);
        return { ok: true, setup: data.action?.kind === 'setup' ? (data.action as DeskSetup) : undefined };
      } catch {
        setMessages((prev) => prev.filter((m) => m.id !== tempId));
        setChips(before);
        return { ok: false };
      } finally {
        setWaiting(false);
      }
    },
    [enabled, chips]
  );

  const send = useCallback(async (text: string) => (await post({ text }, text)).ok, [post]);

  const choose = useCallback(
    (chipId: string) => {
      // The page's own steps aren't something the visitor said.
      const label = chipId.startsWith('system.') ? null : chips.find((c) => c.id === chipId)?.label ?? null;
      return post({ chip: chipId }, label);
    },
    [post, chips]
  );

  const rate = useCallback((id: string, rating: 1 | -1) => {
    setMessages((prev) => prev.map((m) => (m.id === id ? { ...m, rating } : m)));
    fetch(`/api/front-desk/messages/${id}/rating`, json({ rating })).catch(() => undefined);
  }, []);

  const event = useCallback((kind: 'cta_clicked' | 'survey_answer', data?: Record<string, unknown>) => {
    fetch('/api/front-desk/events', json({ kind, data: data ?? {} })).catch(() => undefined);
  }, []);

  return { enabled: enabled && isGuest, name, keepDays, messages, chips, step, waiting, send, choose, rate, event };
}

/** After sign-up: what Airo learned about the business, once. */
export async function takeHandoff(): Promise<{ business?: string; needs?: string[] } | null> {
  try {
    const res = await fetch('/api/front-desk/handoff', { headers: { Accept: 'application/json' } });
    if (!res.ok) return null;
    const data = await res.json();
    return data.profile ?? null;
  } catch {
    return null;
  }
}
