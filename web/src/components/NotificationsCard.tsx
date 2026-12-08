import React, { useEffect, useState } from 'react';
import { Bell } from 'lucide-react';
import { useT } from '../i18n';
import { PushState, currentPushState, disablePush, enablePush } from '../utils/push';

// Settings → Account: how Airobot reaches you when something needs you
// (an approval, a bot's question, a job that failed): notifications on this
// phone or computer, and email (src/notify.rs).

interface ServerSettings {
  email: boolean;
  email_available: boolean;
  push_available: boolean;
}

const Switch: React.FC<{ on: boolean; label: string; disabled?: boolean; onChange: (on: boolean) => void }> = ({
  on,
  label,
  disabled,
  onChange,
}) => (
  <button
    type="button"
    role="switch"
    aria-checked={on}
    aria-label={label}
    disabled={disabled}
    onClick={() => onChange(!on)}
    className={`w-11 h-6 rounded-full transition-colors relative flex-shrink-0 disabled:opacity-40 ${on ? 'bg-white' : 'bg-white/20'}`}
  >
    <span
      className={`block w-4 h-4 rounded-full transition-transform transform ${
        on ? 'translate-x-6 bg-page' : 'translate-x-1 bg-[#fff]'
      }`}
    />
  </button>
);

const newKey = () => ('randomUUID' in crypto ? crypto.randomUUID() : `${Date.now()}-${Math.random()}`);

export const NotificationsCard: React.FC<{
  email?: string;
  onNotice: (kind: 'ok' | 'error', text: string) => void;
}> = ({ email, onNotice }) => {
  const t = useT();
  const [server, setServer] = useState<ServerSettings | null>(null);
  const [device, setDevice] = useState<PushState | null>(null);
  const [busy, setBusy] = useState<'device' | 'email' | null>(null);

  useEffect(() => {
    let live = true;
    fetch('/api/me/notifications', { headers: { Accept: 'application/json' } })
      .then((res) => (res.ok ? res.json() : null))
      .then((data) => live && data && setServer(data))
      .catch(() => {});
    currentPushState().then((state) => live && setDevice(state));
    return () => {
      live = false;
    };
  }, []);

  const toggleDevice = async (on: boolean) => {
    setBusy('device');
    try {
      if (!on) {
        await disablePush();
        setDevice('off');
        return;
      }
      const result = await enablePush();
      setDevice(await currentPushState());
      if (result === 'on') onNotice('ok', t('Notifications are on for this device.'));
      else if (result === 'denied') onNotice('error', t('Notifications are blocked for Airobot in this browser’s settings.'));
      else if (result === 'unavailable') onNotice('error', t('Phone notifications aren’t set up on this server yet.'));
      else onNotice('error', t('Notifications could not be turned on here. Try again.'));
    } finally {
      setBusy(null);
    }
  };

  const toggleEmail = async (on: boolean) => {
    if (!server) return;
    setBusy('email');
    const before = server;
    setServer({ ...server, email: on });
    try {
      const res = await fetch('/api/me/notifications', {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
        body: JSON.stringify({ email: on, idempotency_key: newKey() }),
      });
      if (!res.ok) throw new Error('not saved');
    } catch {
      setServer(before);
      onNotice('error', t('Not saved. Try again.'));
    } finally {
      setBusy(null);
    }
  };

  const deviceNote =
    device === 'unsupported'
      ? t('This browser can’t show notifications. On a phone, install the Airobot app, or add Airobot to your Home Screen and open it from there.')
      : device === 'denied'
      ? t('Notifications are blocked for Airobot in this browser’s settings. Allow them there, then come back.')
      : server && !server.push_available
      ? t('Phone notifications aren’t set up on this server yet.')
      : t('Turn this on on each phone or computer where you want them.');

  return (
    <section className="max-w-xl glass-card p-4 space-y-3" aria-label={t('Notifications')}>
      <div className="flex items-center gap-2">
        <Bell className="w-4 h-4 text-neutral-400" />
        <h3 className="text-sm font-semibold text-white">{t('Notifications')}</h3>
      </div>
      <p className="text-xs text-neutral-400 leading-relaxed">
        {t('When a bot needs your OK, asks you something, or a job is stuck, Airobot tells you.')}
      </p>
      <div className="flex items-center justify-between gap-3 pt-2 border-t border-white/5">
        <div className="min-w-0">
          <div className="text-sm text-white">{t('On this device')}</div>
          <div className="text-[11px] text-neutral-500 leading-relaxed">{deviceNote}</div>
        </div>
        <Switch
          on={device === 'on'}
          label={t('Notifications on this device')}
          disabled={busy !== null || device === null || device === 'unsupported' || device === 'denied' || (!!server && !server.push_available && device !== 'on')}
          onChange={(on) => void toggleDevice(on)}
        />
      </div>
      <div className="flex items-center justify-between gap-3 pt-2 border-t border-white/5">
        <div className="min-w-0">
          <div className="text-sm text-white">{t('Email')}</div>
          <div className="text-[11px] text-neutral-500 leading-relaxed">
            {server && !server.email_available
              ? t('Email isn’t set up on this server yet.')
              : email
              ? t('To {email}, when something has waited a few minutes. At most one email every 15 minutes.', { email })
              : t('When something has waited a few minutes. At most one email every 15 minutes.')}
          </div>
        </div>
        <Switch
          on={!!server?.email && !!server?.email_available}
          label={t('Email notifications')}
          disabled={busy !== null || !server || !server.email_available}
          onChange={(on) => void toggleEmail(on)}
        />
      </div>
    </section>
  );
};
