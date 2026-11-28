import { useCallback, useEffect, useRef, useState } from 'react';

// The front desk (docs/plans/front-desk.md): for someone who isn't signed
// in, Airo answers in the chat. This holds its state: whether it's open,
// the conversation (kept on the server, tied to this browser's cookie) and
// sending. When it's closed or a limit is reached, `send` says so and the
// app falls back to keeping the message and opening sign-up.

export interface DeskMessage {
  id: string;
  from: 'visitor' | 'airo' | 'person';
  text: string;
  rating?: number | null;
  /** Airo suggested getting started with this reply. */
  cta?: boolean;
  /** Arrived in this visit (not loaded from earlier), so it may be read aloud. */
  fresh?: boolean;
}

export interface FrontDesk {
  enabled: boolean;
  name: string;
  greeting: string;
  keepDays: number;
  messages: DeskMessage[];
  waiting: boolean;
  /** Sends a message; resolves false when Airo can't answer (closed or limited). */
  send: (text: string) => Promise<boolean>;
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
  const [greeting, setGreeting] = useState('');
  const [keepDays, setKeepDays] = useState(90);
  const [messages, setMessages] = useState<DeskMessage[]>([]);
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
        setGreeting(data.greeting || '');
        setKeepDays(data.keep_days || 90);
        setEnabled(!!data.enabled);
        if (!data.enabled) return;
        await fetch('/api/front-desk/visit', json({ ...origin(), idempotency_key: newKey() }));
        const list = await fetch('/api/front-desk/messages', { headers: { Accept: 'application/json' } });
        if (list.ok) {
          const body = await list.json();
          setMessages((body.messages || []) as DeskMessage[]);
        }
      } catch {
        // The front desk is optional; without it the guest pages still work.
      }
    })();
  }, [isGuest]);

  const send = useCallback(
    async (text: string) => {
      if (!enabled) return false;
      const tempId = `local-${newKey()}`;
      setMessages((prev) => [...prev, { id: tempId, from: 'visitor', text }]);
      setWaiting(true);
      try {
        const res = await fetch('/api/front-desk/messages', json({ text, idempotency_key: newKey() }));
        const data = res.ok ? await res.json() : null;
        if (!data || data.limited || !data.reply) {
          setMessages((prev) => prev.filter((m) => m.id !== tempId));
          if (data?.why === 'closed') setEnabled(false);
          return false;
        }
        setMessages((prev) => [...prev, { id: data.reply_id, from: 'airo', text: data.reply, cta: !!data.cta, fresh: true }]);
        return true;
      } catch {
        setMessages((prev) => prev.filter((m) => m.id !== tempId));
        return false;
      } finally {
        setWaiting(false);
      }
    },
    [enabled]
  );

  const rate = useCallback((id: string, rating: 1 | -1) => {
    setMessages((prev) => prev.map((m) => (m.id === id ? { ...m, rating } : m)));
    fetch(`/api/front-desk/messages/${id}/rating`, json({ rating })).catch(() => undefined);
  }, []);

  const event = useCallback((kind: 'cta_clicked' | 'survey_answer', data?: Record<string, unknown>) => {
    fetch('/api/front-desk/events', json({ kind, data: data ?? {} })).catch(() => undefined);
  }, []);

  return { enabled: enabled && isGuest, name, greeting, keepDays, messages, waiting, send, rate, event };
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
