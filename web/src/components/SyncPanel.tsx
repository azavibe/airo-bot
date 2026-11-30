import React, { useCallback, useEffect, useState } from 'react';
import { Check, Cloud, ExternalLink, Loader2, RefreshCw, X } from 'lucide-react';
import { useT, translate } from '../i18n';
import { timeAgo } from '../utils/format';
import { SYNC_CODE_KEY } from './settingsPaths';

// Desktop and cloud sync (issue #28), in Settings → Account.
// - On the desktop: link this computer to an Airobot Cloud account, see when
//   it last synced, sync now, stop.
// - In the cloud: allow a computer that asked to link (its code arrives in
//   the link it opened, ?sync_code=…), and see or remove linked computers.

const DEFAULT_CLOUD = 'https://airo-bot.com';

const newKey = () =>
  'randomUUID' in crypto ? crypto.randomUUID() : `${Date.now()}-${Math.random().toString(36).slice(2)}`;

const call = async (url: string, method = 'GET', body?: unknown): Promise<any> => {
  let res: Response;
  try {
    res = await fetch(url, {
      method,
      headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    throw new Error(translate('Could not reach the server. Check your connection.'));
  }
  const data = await res.json().catch(() => null);
  if (!res.ok) throw new Error(data?.error || translate('That did not work. Please try again.'));
  return data;
};

const card = 'glass-card p-4 space-y-3 border-white/10';
const fieldClass =
  'w-full px-3 py-2 rounded-xl bg-white/5 border border-white/10 text-white text-xs outline-none focus:border-white/30';
const primary =
  'flex items-center gap-1.5 px-3.5 py-1.5 rounded-xl text-xs font-semibold bg-accent text-accent-fg hover:bg-accent/90 transition-all disabled:opacity-40';
const quiet = 'px-3 py-1.5 rounded-xl text-xs text-neutral-400 hover:text-red-300 disabled:opacity-40';

interface SyncStatus {
  available: boolean;
  linked?: boolean;
  pending?: { code: string; link_url: string } | null;
  cloud_url?: string | null;
  cloud_handle?: string | null;
  last_synced_at?: string | null;
  last_error?: string | null;
}

/** Opens a page in the computer's own browser (the desktop app), or a new tab. */
const openInBrowser = async (url: string) => {
  const invoke = (window as any).__TAURI__?.core?.invoke;
  if (invoke) {
    try {
      await invoke('open_external', { url });
      return;
    } catch {
      // Not https (a self-hosted test server): the window can still open it.
    }
  }
  window.open(url, '_blank', 'noopener');
};

/** The desktop's account: a guest on this computer until it signs in to
 *  Airobot Cloud, which links it and keeps its offices in sync. */
export const DesktopAccount: React.FC<{
  cloud: { url: string; handle: string | null } | null | undefined;
  onChanged: () => void;
}> = ({ cloud, onChanged }) => {
  const t = useT();
  const handle = cloud?.handle;
  return (
    <div className="space-y-4">
      <div className="glass-card p-4 border-white/10 flex items-center gap-3">
        <div className="w-10 h-10 rounded-full bg-white/10 border border-white/15 flex items-center justify-center text-sm font-bold text-white uppercase flex-shrink-0">
          {handle ? handle.charAt(0) : 'G'}
        </div>
        <div className="min-w-0">
          <div className="text-sm font-semibold text-white truncate">{handle ? `@${handle}` : t('Guest')}</div>
          <div className="text-xs text-neutral-400">
            {cloud
              ? t('Signed in to Airobot Cloud. This computer’s offices sync with your account.')
              : t('Your offices run privately on this computer, with the AI tools you already have.')}
          </div>
        </div>
      </div>
      <DesktopSync onChanged={onChanged} />
    </div>
  );
};

/** The desktop's link to the cloud. */
export const DesktopSync: React.FC<{ onChanged?: () => void }> = ({ onChanged }) => {
  const t = useT();
  const [status, setStatus] = useState<SyncStatus | null>(null);
  const [address, setAddress] = useState(DEFAULT_CLOUD);
  const [otherAddress, setOtherAddress] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const next: SyncStatus = await call('/api/sync/status');
      setStatus((before) => {
        // Linked or unlinked just now: who this is changed.
        if (before && !!before.linked !== !!next.linked) onChanged?.();
        return next;
      });
    } catch (e) {
      setError(e instanceof Error ? e.message : translate('That did not work. Please try again.'));
    }
  }, [onChanged]);
  useEffect(() => {
    void load();
  }, [load]);
  // While the person allows the link in the cloud, check every few seconds.
  useEffect(() => {
    if (!status?.pending) return;
    const timer = window.setInterval(() => void load(), 3000);
    return () => window.clearInterval(timer);
  }, [status?.pending, load]);

  const run = async (work: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await work();
      await load();
    } catch (e) {
      setError(e instanceof Error ? e.message : t('That did not work. Please try again.'));
    } finally {
      setBusy(false);
    }
  };

  // One step: ask the cloud for a code, then finish in the browser, where
  // the person signs in (or creates their account) and allows this computer.
  const signIn = (cloudUrl: string) =>
    run(async () => {
      const made = await call('/api/sync/connect', 'POST', {
        cloud_url: cloudUrl,
        name: t('Desktop app'),
        idempotency_key: newKey(),
      });
      const link: string | undefined = made?.link_url ?? made?.pending?.link_url;
      if (link) await openInBrowser(link);
    });

  if (!status?.available) return null;
  return (
    <div className={status.linked || status.pending ? card : 'glass-card p-5 space-y-4 border-white/20'}>
      {status.linked ? (
        <>
          <h3 className="text-xs font-semibold text-white">{t('Synced with Airobot Cloud')}</h3>
          <p className="text-[12.5px] text-neutral-200">
            {t('Synced with {address} as @{handle}.', {
              address: status.cloud_url ?? '',
              handle: status.cloud_handle ?? '',
            })}{' '}
            {status.last_synced_at
              ? t('Last synced {when}.', { when: timeAgo(status.last_synced_at) })
              : t('Not synced yet.')}
          </p>
          <p className="text-[11px] text-neutral-500 leading-relaxed">
            {t('Offices, rooms, messages, bots, apps, contacts, memory and documents stay the same here and in the cloud. The cloud runs the morning plan and reports. Your AI tool settings and keys stay on this computer.')}
          </p>
          <div className="flex items-center gap-2">
            <button type="button" disabled={busy} onClick={() => void run(() => call('/api/sync/now', 'POST'))} className={primary}>
              {busy ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <RefreshCw className="w-3.5 h-3.5" />}
              {t('Sync now')}
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() => void run(() => call('/api/sync/disconnect', 'POST'))}
              className={`ml-auto ${quiet}`}
            >
              {t('Stop syncing')}
            </button>
          </div>
        </>
      ) : status.pending ? (
        <>
          <h3 className="text-xs font-semibold text-white">{t('Finish in your browser')}</h3>
          <p className="text-[12.5px] text-neutral-200 leading-relaxed">
            {t('Sign in to Airobot Cloud there (or create your account) and allow this computer. Its code is {code}.', {
              code: status.pending.code,
            })}
          </p>
          <div className="flex items-center gap-2">
            <button type="button" onClick={() => void openInBrowser(status.pending!.link_url)} className={primary}>
              <ExternalLink className="w-3.5 h-3.5" />
              {t('Open the page again')}
            </button>
            <span className="flex items-center gap-1.5 text-[11px] text-neutral-400" role="status">
              <Loader2 className="w-3.5 h-3.5 animate-spin" /> {t('Waiting…')}
            </span>
            <button
              type="button"
              disabled={busy}
              onClick={() => void run(() => call('/api/sync/disconnect', 'POST'))}
              className={`ml-auto ${quiet}`}
            >
              {t('Cancel')}
            </button>
          </div>
        </>
      ) : (
        <>
          <div className="flex items-center gap-2.5">
            <span className="w-9 h-9 rounded-xl bg-white/10 border border-white/15 flex items-center justify-center text-white flex-shrink-0">
              <Cloud className="w-4 h-4" />
            </span>
            <div className="min-w-0">
              <h3 className="text-sm font-semibold text-white">{t('Airobot Cloud')}</h3>
              <p className="text-[11px] text-neutral-400">{t('Your office, everywhere you are')}</p>
            </div>
          </div>
          <ul className="space-y-1.5">
            {[
              t('Use your offices from your phone and any browser'),
              t('Bots keep working while this computer is off'),
              t('Everything kept in sync and backed up'),
            ].map((line) => (
              <li key={line} className="flex items-start gap-2 text-[12.5px] text-neutral-200">
                <Check className="w-3.5 h-3.5 mt-0.5 text-emerald-400 flex-shrink-0" aria-hidden="true" />
                {line}
              </li>
            ))}
          </ul>
          {otherAddress && (
            <label className="block space-y-1.5">
              <span className="text-[11px] text-neutral-400">{t('Airobot address')}</span>
              <input value={address} onChange={(e) => setAddress(e.target.value)} placeholder={DEFAULT_CLOUD} className={fieldClass} />
            </label>
          )}
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              disabled={busy || !address.trim()}
              onClick={() => void signIn(otherAddress ? address.trim() : DEFAULT_CLOUD)}
              className="flex items-center gap-1.5 px-4 py-2 rounded-full text-xs font-semibold bg-accent text-accent-fg hover:bg-accent/90 transition-all disabled:opacity-40 shadow-glow-white"
            >
              {busy && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
              {t('Sign in to Airobot Cloud')}
            </button>
            {!otherAddress && (
              <button
                type="button"
                onClick={() => setOtherAddress(true)}
                className="px-3 py-2 rounded-full text-[11px] text-neutral-400 hover:text-white transition-colors"
              >
                {t('Use another Airobot address')}
              </button>
            )}
          </div>
          <p className="text-[11px] text-neutral-500 leading-relaxed">
            {t('New to Airobot Cloud? Create your account on the same page. Your AI tools and keys stay on this computer.')}
          </p>
        </>
      )}
      {(error || status.last_error) && <p className="text-[11px] text-amber-300">{error || status.last_error}</p>}
    </div>
  );
};

interface Computer {
  id: string;
  name: string;
  last_synced_at: string | null;
}

/** In the cloud: a computer asking to link, and the linked ones. */
export const LinkedComputers: React.FC = () => {
  const t = useT();
  const [computers, setComputers] = useState<Computer[] | null>(null);
  const [asking, setAsking] = useState<{ code: string; name: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);

  const forgetCode = () => {
    try {
      localStorage.removeItem(SYNC_CODE_KEY);
    } catch {}
    setAsking(null);
  };

  const load = useCallback(async () => {
    try {
      const data = await call('/api/sync/computers');
      setComputers(data.computers ?? []);
    } catch {
      setComputers([]);
    }
  }, []);
  useEffect(() => {
    void load();
    let code: string | null = null;
    try {
      code = localStorage.getItem(SYNC_CODE_KEY);
    } catch {}
    if (!code) return;
    call(`/api/sync/link?code=${encodeURIComponent(code)}`)
      .then((data) => setAsking({ code: data.code, name: data.name }))
      .catch(() => {
        setMessage(translate('That code expired. Start again on the computer.'));
        try {
          localStorage.removeItem(SYNC_CODE_KEY);
        } catch {}
      });
  }, [load]);

  const decide = async (allow: boolean) => {
    if (!asking) return;
    setBusy(true);
    try {
      await call(allow ? '/api/sync/link/approve' : '/api/sync/link/deny', 'POST', {
        code: asking.code,
        idempotency_key: newKey(),
      });
      setMessage(allow ? t('Allowed. The computer starts syncing in a moment.') : t('Not allowed.'));
      forgetCode();
      await load();
    } catch (e) {
      setMessage(e instanceof Error ? e.message : t('That did not work. Please try again.'));
    } finally {
      setBusy(false);
    }
  };

  if (!asking && !message && !computers?.length) return null;
  return (
    <div className={card}>
      <h3 className="text-xs font-semibold text-white">{t('Computers that sync')}</h3>
      {asking && (
        <div className="space-y-2.5 p-3 rounded-xl border border-accent/40 bg-accent/5">
          <p className="text-[12.5px] text-white">
            {t('Allow “{name}” ({code}) to sync your offices?', { name: asking.name, code: asking.code })}
          </p>
          <p className="text-[11px] text-neutral-400 leading-relaxed">
            {t('It keeps a copy of your offices, rooms, messages, bots, apps, contacts, memory and documents, and sends its changes here.')}
          </p>
          <div className="flex items-center gap-2">
            <button type="button" disabled={busy} onClick={() => void decide(true)} className={primary}>
              <Check className="w-3.5 h-3.5" />
              {t('Allow')}
            </button>
            <button type="button" disabled={busy} onClick={() => void decide(false)} className="flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-xs text-neutral-300 hover:bg-white/10">
              <X className="w-3.5 h-3.5" />
              {t('Don’t allow')}
            </button>
          </div>
        </div>
      )}
      {message && <p className="text-[11px] text-neutral-300">{message}</p>}
      {!!computers?.length && (
        <ul className="space-y-1">
          {computers.map((c) => (
            <li key={c.id} className="flex items-center gap-2 text-[12.5px] text-neutral-200">
              <span className="flex-1 truncate">{c.name}</span>
              <span className="text-[11px] text-neutral-500">
                {c.last_synced_at ? t('Last synced {when}.', { when: timeAgo(c.last_synced_at) }) : t('Not synced yet.')}
              </span>
              <button
                type="button"
                disabled={busy}
                onClick={() =>
                  void (async () => {
                    setBusy(true);
                    try {
                      await call(`/api/sync/computers/${c.id}/revoke`, 'POST');
                      await load();
                    } catch (e) {
                      setMessage(e instanceof Error ? e.message : t('That did not work. Please try again.'));
                    } finally {
                      setBusy(false);
                    }
                  })()
                }
                className={quiet}
              >
                {t('Remove')}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
};
