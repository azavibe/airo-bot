// Updates for the desktop app (issue #54). The app checks at start and every
// 6 hours. The title bar shows "Updates available" when there is one (no
// version number); clicking it downloads the update inside the app with a
// progress bar, installs it without questions and restarts Airobot.
//
// That needs signed releases (desktop_update_* in src-tauri). A build
// without the signing key falls back to the server's check
// (GET /api/app/update) and opens the download in the browser.
import { useEffect, useState } from 'react';

export interface UpdateInfo {
  current: string;
  latest: string | null;
  available: boolean;
  release_url: string | null;
  download_url: string | null;
  published_at: string | null;
  disabled: boolean;
}

/** Where an update is: none or one waiting, downloading, installing (the
 *  app then restarts), or failed (and can be tried again). */
export type UpdatePhase = 'idle' | 'downloading' | 'installing' | 'failed';

interface UpdateState {
  /** An update is waiting. */
  available: boolean;
  /** The version running now (shown in Settings only). */
  current: string | null;
  /** Installed from inside the app (signed releases) rather than downloaded. */
  inApp: boolean;
  /** The server's answer, for the browser download when not in the app. */
  info: UpdateInfo | null;
  phase: UpdatePhase;
  /** Downloaded so far, 0 to 1; null when the size isn't known. */
  progress: number | null;
  checking: boolean;
  error: string | null;
  checkedAt: number | null;
}

const EVERY_MS = 6 * 60 * 60 * 1000;

let state: UpdateState = {
  available: false,
  current: null,
  inApp: false,
  info: null,
  phase: 'idle',
  progress: null,
  checking: false,
  error: null,
  checkedAt: null,
};
const listeners = new Set<() => void>();
const set = (next: Partial<UpdateState>) => {
  state = { ...state, ...next };
  listeners.forEach((fn) => fn());
};

type Invoke = (command: string, args?: Record<string, unknown>) => Promise<any>;
const tauri = () => (window as any).__TAURI__;
const invokeFn = (): Invoke | null => tauri()?.core?.invoke ?? null;

const message = (err: unknown, fallback: string) =>
  err instanceof Error ? err.message : typeof err === 'string' && err ? err : fallback;

/** Checks for an update; `now` skips the server's hourly memory (Check now). */
export async function checkForUpdates(now = false): Promise<void> {
  if (state.checking || state.phase === 'downloading' || state.phase === 'installing') return;
  set({ checking: true, error: null });
  try {
    // The app itself first: it compares its own version with the newest
    // signed release. An older app, or one built without the signing key,
    // says it can't, and the server's check is used instead.
    const invoke = invokeFn();
    if (invoke) {
      const answer = await invoke('desktop_update_check').catch(() => null);
      if (answer?.supported) {
        set({
          inApp: true,
          available: !!answer.available,
          current: answer.version ?? state.current,
          checkedAt: Date.now(),
          phase: state.phase === 'failed' && answer.available ? 'failed' : 'idle',
        });
        return;
      }
    }
    const res = await fetch(`/api/app/update${now ? '?refresh=1' : ''}`, { headers: { Accept: 'application/json' } });
    const data = await res.json().catch(() => null);
    if (!res.ok) throw new Error(data?.error || 'Couldn’t check for updates.');
    const info = data as UpdateInfo;
    set({ inApp: false, info, available: info.available, current: info.current, checkedAt: Date.now() });
  } catch (err) {
    set({ error: message(err, 'Couldn’t check for updates.') });
  } finally {
    set({ checking: false });
  }
}

/** Downloads and installs the update inside the app, then the app
 *  restarts. Without in-app updates, opens the download in the browser. */
export async function installUpdate(): Promise<void> {
  if (state.phase === 'downloading' || state.phase === 'installing') return;
  const invoke = invokeFn();
  if (!state.inApp || !invoke) {
    if (state.info) await openUpdate(state.info);
    return;
  }
  set({ phase: 'downloading', progress: 0, error: null });
  let unlisten: (() => void) | undefined;
  try {
    const listen = tauri()?.event?.listen;
    if (listen) {
      unlisten = await listen('desktop-update', (event: { payload: any }) => {
        const p = event.payload ?? {};
        if (p.phase === 'downloading') {
          set({ phase: 'downloading', progress: p.total ? Math.min(1, p.downloaded / p.total) : null });
        } else if (p.phase === 'installing') {
          set({ phase: 'installing', progress: 1 });
        }
      });
    }
    // Resolves only if something went wrong: on success the app restarts.
    await invoke('desktop_update_install');
    set({ phase: 'installing', progress: 1 });
  } catch (err) {
    set({ phase: 'failed', progress: null, error: message(err, 'The update didn’t install.') });
  } finally {
    unlisten?.();
  }
}

let timer: number | null = null;

/** Checks now and every 6 hours; returns a stop function. */
export function startUpdateChecks(): () => void {
  void checkForUpdates();
  if (timer === null) timer = window.setInterval(() => void checkForUpdates(), EVERY_MS);
  return () => {
    if (timer !== null) window.clearInterval(timer);
    timer = null;
  };
}

export function useUpdates(): UpdateState {
  const [, tick] = useState(0);
  useEffect(() => {
    const fn = () => tick((n) => n + 1);
    listeners.add(fn);
    return () => {
      listeners.delete(fn);
    };
  }, []);
  return state;
}

/** Downloads the installer for this computer (or opens the release page)
 *  in the computer's browser, for builds that can't update themselves. */
export async function openUpdate(info: UpdateInfo): Promise<void> {
  const url = info.download_url || info.release_url;
  if (!url) return;
  const invoke = invokeFn();
  if (invoke) {
    await invoke('open_external', { url });
  } else {
    window.open(url, '_blank', 'noopener');
  }
}
