// Notifications on this device: Web Push through the service worker at
// /sw.js (src/handlers/web.rs). Works in Chrome and the Android app (Chrome
// underneath), desktop browsers, and Safari on iPhone once Airobot is on
// the Home Screen. The server sends what needs the owner (src/notify.rs).

export type PushState = 'unsupported' | 'denied' | 'off' | 'on';
export type EnableResult = 'on' | 'denied' | 'unavailable' | 'error';

const inDesktopApp = () => typeof window !== 'undefined' && !!(window as any).__TAURI__;

export const pushSupported = (): boolean =>
  typeof window !== 'undefined' &&
  !inDesktopApp() &&
  'Notification' in window &&
  'serviceWorker' in navigator &&
  'PushManager' in window;

/** Registers the service worker (once per page load is enough). */
export const registerServiceWorker = async (): Promise<ServiceWorkerRegistration | null> => {
  if (typeof navigator === 'undefined' || !('serviceWorker' in navigator) || inDesktopApp()) return null;
  try {
    return await navigator.serviceWorker.register('/sw.js', { scope: '/' });
  } catch (err) {
    console.warn('Service worker not registered:', err);
    return null;
  }
};

export const currentPushState = async (): Promise<PushState> => {
  if (!pushSupported()) return 'unsupported';
  if (Notification.permission === 'denied') return 'denied';
  if (Notification.permission !== 'granted') return 'off';
  try {
    const reg = await navigator.serviceWorker.getRegistration('/');
    const sub = await reg?.pushManager.getSubscription();
    return sub ? 'on' : 'off';
  } catch {
    return 'off';
  }
};

const keyBytes = (key: string): Uint8Array => {
  const padding = '='.repeat((4 - (key.length % 4)) % 4);
  const raw = window.atob((key + padding).replace(/-/g, '+').replace(/_/g, '/'));
  const bytes = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; ++i) bytes[i] = raw.charCodeAt(i);
  return bytes;
};

const newKey = () => ('randomUUID' in crypto ? crypto.randomUUID() : `${Date.now()}-${Math.random()}`);

/** Asks to show notifications and subscribes this device. */
export const enablePush = async (): Promise<EnableResult> => {
  if (!pushSupported()) return 'unavailable';
  try {
    const permission = await Notification.requestPermission();
    if (permission !== 'granted') return 'denied';
    const keyRes = await fetch('/push/public-key', { headers: { Accept: 'application/json' } });
    if (!keyRes.ok) return 'unavailable';
    const publicKey: string | undefined = (await keyRes.json())?.public_key;
    if (!publicKey) return 'unavailable';
    if (!(await registerServiceWorker())) return 'error';
    const reg = await navigator.serviceWorker.ready;
    const sub =
      (await reg.pushManager.getSubscription()) ??
      (await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: keyBytes(publicKey) as BufferSource }));
    const json = sub.toJSON();
    const saved = await fetch('/push/subscriptions', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
      body: JSON.stringify({
        endpoint: sub.endpoint,
        keys: { p256dh: json.keys?.p256dh ?? '', auth: json.keys?.auth ?? '' },
        idempotency_key: newKey(),
      }),
    });
    return saved.ok ? 'on' : 'error';
  } catch (err) {
    console.warn('Push not enabled:', err);
    return 'error';
  }
};

/** Stops notifications on this device. */
export const disablePush = async (): Promise<void> => {
  if (!pushSupported()) return;
  try {
    const reg = await navigator.serviceWorker.getRegistration('/');
    const sub = await reg?.pushManager.getSubscription();
    if (!sub) return;
    await fetch('/push/subscriptions', {
      method: 'DELETE',
      headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
      body: JSON.stringify({ endpoint: sub.endpoint, idempotency_key: newKey() }),
    }).catch(() => {});
    await sub.unsubscribe();
  } catch (err) {
    console.warn('Push not turned off:', err);
  }
};
