import React, { useCallback, useEffect, useRef, useState } from 'react';
import { Office, Thread, UserProfile } from '../types';
import type { SettingsSection } from './settingsPaths';
import { AppearancePanel } from './AppearancePanel';
import { PageHeader } from './PageHeader';
import { Theme } from '../utils/theme';
import { VoicePanel } from './VoicePanel';
import { VoiceSettings } from '../utils/voice';
import { ConnectionsView } from './ConnectionsView';
import { AdminView } from './AdminView';
import { DesktopAccount, LinkedComputers } from './SyncPanel';
import { checkForUpdates, useUpdates } from '../state/updates';
import { UpdateButton } from './UpdateButton';
import { NotificationsCard } from './NotificationsCard';
import { RefreshCw, CheckCircle2, Languages } from 'lucide-react';
import { LANGUAGE_NAMES, UI_LANGUAGES, UiLanguage, setLanguage, useLanguage, useT } from '../i18n';

/** The app's version and "Check for updates" (desktop app). */
const UpdatesCard: React.FC = () => {
  const { available, current, inApp, info, phase, checking, error, checkedAt } = useUpdates();
  const t = useT();
  useEffect(() => {
    if (!checkedAt && !checking) void checkForUpdates();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const busy = phase === 'downloading' || phase === 'installing';
  const disabled = !inApp && !!info?.disabled;
  return (
    <section className="max-w-2xl glass-card p-4 space-y-3" aria-label={t('Updates')}>
      <div className="flex items-center justify-between gap-3">
        <div className="min-w-0">
          <h3 className="text-sm font-semibold text-white">{t('Updates')}</h3>
          <p className="text-xs text-neutral-400">
            Airobot {current ?? '…'}
            {available ? ` · ${t('Updates available')}` : checkedAt && !disabled && !error ? ` · ${t('up to date')}` : ''}
            {checkedAt
              ? ` · ${t('checked {time}', { time: new Date(checkedAt).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }) })}`
              : ''}
          </p>
        </div>
        <div className="flex items-center gap-2 flex-shrink-0">
          <UpdateButton place="card" />
          {!disabled && !busy && (
            <button
              onClick={() => void checkForUpdates(true)}
              disabled={checking}
              className="manage-btn border border-white/10 disabled:opacity-50"
            >
              <RefreshCw className={`w-3 h-3 ${checking ? 'animate-spin' : ''}`} />
              {checking ? t('Checking…') : t('Check for updates')}
            </button>
          )}
        </div>
      </div>
      {available || busy ? (
        <p className="text-[11px] text-neutral-400">
          {busy
            ? t('Airobot restarts by itself when the update is installed.')
            : inApp
            ? t('Downloads and installs the update, then restarts Airobot. Your offices and data stay as they are.')
            : info?.download_url
            ? t('Downloads the installer for this computer. Open it to update; your offices and data stay as they are.')
            : t('Opens the release page; pick the installer for this computer.')}
        </p>
      ) : checkedAt && !disabled && !error ? (
        <p className="text-[11px] text-neutral-500 flex items-center gap-1.5">
          <CheckCircle2 className="w-3 h-3 text-emerald-400" /> {t('The app checks by itself at start and every 6 hours.')}
        </p>
      ) : null}
      {disabled && <p className="text-[11px] text-neutral-500">{t('Update checks are turned off on this server.')}</p>}
      {error && <p className="text-[11px] text-amber-300">{error}</p>}
    </section>
  );
};

/** The language the app is shown in: automatic (the browser's or
 *  computer's) or one of the translated languages, kept on the account. */
const LanguageCard: React.FC<{
  canSaveToAccount: boolean;
  onNotice: (kind: 'ok' | 'error', text: string) => void;
}> = ({ canSaveToAccount, onNotice }) => {
  const t = useT();
  const { lang, choice } = useLanguage();
  const [saving, setSaving] = useState(false);
  const pick = async (value: string) => {
    const next = (UI_LANGUAGES as readonly string[]).includes(value) ? (value as UiLanguage) : null;
    const before = choice;
    await setLanguage(next);
    if (!canSaveToAccount) return;
    setSaving(true);
    try {
      const res = await fetch('/api/me/language', {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
        body: JSON.stringify({
          language: next,
          idempotency_key: 'randomUUID' in crypto ? crypto.randomUUID() : `${Date.now()}-${Math.random()}`,
        }),
      });
      if (!res.ok) throw new Error('not saved');
    } catch {
      await setLanguage(before);
      onNotice('error', t('The language was not saved. Try again.'));
    } finally {
      setSaving(false);
    }
  };
  return (
    <section className="glass-card p-4 space-y-2.5" aria-label={t('Language')}>
      <div className="flex items-center gap-2">
        <Languages className="w-4 h-4 text-neutral-400" />
        <h3 className="text-sm font-semibold text-white">{t('Language')}</h3>
      </div>
      <select
        value={choice ?? ''}
        onChange={(e) => void pick(e.target.value)}
        disabled={saving}
        aria-label={t('App language')}
        className="w-full sm:w-72 px-3 py-2 rounded-xl bg-white/5 border border-white/10 text-white text-sm outline-none focus:border-white/30 disabled:opacity-60"
      >
        <option value="">{t('Automatic ({language})', { language: LANGUAGE_NAMES[lang] })}</option>
        {UI_LANGUAGES.map((code) => (
          <option key={code} value={code}>
            {LANGUAGE_NAMES[code]}
          </option>
        ))}
      </select>
      <p className="text-[11px] text-neutral-500 leading-relaxed">
        {t('The language of the app on all your devices. Automatic follows your browser or computer. What your bots write to customers is set per office, in Edit office.')}
      </p>
    </section>
  );
};

interface SettingsViewProps {
  section: SettingsSection;
  onChangeSection: (s: SettingsSection) => void;
  userProfile: UserProfile | null;
  onRefreshProfile: () => Promise<void>;
  theme: Theme;
  onThemeSaved: (theme: Theme) => void;
  voiceSettings: VoiceSettings;
  onVoiceSettingsChange: (s: VoiceSettings) => void;
  offices: Office[];
  threads: Thread[];
  initialOfficeId?: string;
  isGuest: boolean;
  /** A guest account: trying Airobot, with an office kept until it's claimed. */
  isTrial?: boolean;
  onRequireAuth: () => void;
  /** Sign-up ('start') or sign-in ('signin'). */
  onAuth?: (intent: 'start' | 'signin') => void;
  onNotice: (kind: 'ok' | 'error', text: string) => void;
  onOpenDevices: () => void;
  bottomDock?: React.ReactNode;
}

/** The Account tab for someone without an account yet: what an account
 *  keeps, and the way in. */
const GuestAccount: React.FC<{ trial: boolean; until?: string | null; onAuth: (intent: 'start' | 'signin') => void }> = ({
  trial,
  until,
  onAuth,
}) => {
  const t = useT();
  const date = until ? new Date(until).toLocaleDateString(undefined, { day: 'numeric', month: 'long' }) : null;
  return (
    <div className="max-w-xl space-y-4">
      <div className="glass-card p-5 border-white/10 space-y-4">
        <div className="flex items-center gap-3">
          <div className="w-10 h-10 rounded-full bg-white/10 border border-white/15 flex items-center justify-center text-sm font-bold text-white flex-shrink-0">
            G
          </div>
          <div className="min-w-0">
            <div className="text-sm font-semibold text-white">{t('Guest')}</div>
            <div className="text-xs text-neutral-400">
              {trial && date
                ? t('Your guest office is kept on this browser until {date}.', { date })
                : t('You’re not signed in.')}
            </div>
          </div>
        </div>
        <p className="text-xs text-neutral-300 leading-relaxed">
          {trial
            ? t('Create your account to keep your office for good and let your bots start working. Everything you’ve made comes with you.')
            : t('With an account your office, its bots, apps and contacts are kept, and your bots can work for you. There’s no password: we email you a link.')}
        </p>
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            onClick={() => onAuth('start')}
            className="px-4 py-2 rounded-full bg-accent text-accent-fg text-xs font-semibold hover:bg-accent/90 transition-colors"
          >
            {t('Create your account')}
          </button>
          <button
            type="button"
            onClick={() => onAuth('signin')}
            className="px-4 py-2 rounded-full border border-white/10 text-xs text-neutral-300 hover:text-white hover:border-white/20 transition-colors"
          >
            {t('Sign in')}
          </button>
        </div>
      </div>
    </div>
  );
};

const AccountPanel: React.FC<{ userProfile: UserProfile | null; onRefreshProfile: () => Promise<void> }> = ({
  userProfile,
  onRefreshProfile,
}) => {
  const isSignedIn = !!userProfile?.authenticated;
  const [openRouterKey, setOpenRouterKey] = useState('');
  const [model, setModel] = useState('anthropic/claude-3.5-sonnet');
  const [isSaving, setIsSaving] = useState(false);
  const [saveSuccess, setSaveSuccess] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [isSigningOut, setIsSigningOut] = useState(false);
  const t = useT();

  const handleSaveOpenRouter = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!openRouterKey.trim()) return;
    setIsSaving(true);
    setSaveSuccess(false);
    setSaveError(null);
    try {
      const res = await fetch('/connect/openrouter', {
        method: 'POST',
        headers: { 'Content-Type': 'application/x-www-form-urlencoded', Accept: 'application/json' },
        body: new URLSearchParams({ api_key: openRouterKey, model }),
      });
      if (res.ok) {
        setSaveSuccess(true);
        setOpenRouterKey('');
        await onRefreshProfile();
      } else {
        const err = await res.json().catch(() => null);
        setSaveError(err?.error || t('The key was not saved. Check it and try again.'));
      }
    } catch {
      setSaveError(t('Could not reach the server. Check your connection.'));
    } finally {
      setIsSaving(false);
    }
  };

  const handleLogout = async () => {
    setIsSigningOut(true);
    try {
      await fetch('/auth/logout', { method: 'POST', headers: { Accept: 'application/json' } });
    } catch {}
    window.location.href = '/';
  };

  const displayHandle = userProfile?.handle || (userProfile?.email ? userProfile.email.split('@')[0] : 'you');

  // The desktop app has no account of its own: a guest on this computer
  // until it signs in to Airobot Cloud (nothing to sign out of).
  if (userProfile?.local_mode) {
    return (
      <div className="max-w-xl">
        <DesktopAccount cloud={userProfile.cloud} onChanged={() => void onRefreshProfile()} />
      </div>
    );
  }

  return (
    <div className="max-w-xl space-y-5">
      <div className="glass-card p-4 border-white/10 flex items-center justify-between gap-3">
        <div className="flex items-center gap-3 min-w-0">
          <div className="w-10 h-10 rounded-full bg-white/10 border border-white/15 flex items-center justify-center text-sm font-bold text-white uppercase flex-shrink-0">
            {displayHandle.charAt(0)}
          </div>
          <div className="min-w-0">
            <div className="text-sm font-semibold text-white truncate">@{displayHandle}</div>
            {userProfile?.email && <div className="text-xs text-neutral-400 truncate">{userProfile.email}</div>}
          </div>
        </div>
        <span className="text-[11px] text-neutral-300 bg-white/5 px-2.5 py-1 rounded-full border border-white/10">
          {userProfile?.is_admin ? t('Owner') : t('Member')}
        </span>
      </div>

      {!userProfile?.local_mode && (
        <form onSubmit={handleSaveOpenRouter} className="glass-card p-4 space-y-3.5 border-white/10">
          <div className="flex items-center justify-between">
            <h3 className="text-xs font-semibold text-white">{t('AI model (OpenRouter)')}</h3>
            <span className="text-[10px] text-neutral-500">{t('Stored encrypted')}</span>
          </div>
          <label className="block space-y-1.5">
            <span className="text-[11px] text-neutral-400">{t('OpenRouter API key')}</span>
            <input
              type="password"
              autoComplete="off"
              value={openRouterKey}
              onChange={(e) => setOpenRouterKey(e.target.value)}
              placeholder="sk-or-v1-…"
              className="w-full px-3 py-2 rounded-xl bg-white/5 border border-white/10 text-white text-xs outline-none focus:border-white/30 font-mono"
            />
          </label>
          <label className="block space-y-1.5">
            <span className="text-[11px] text-neutral-400">{t('Default model')}</span>
            <input
              type="text"
              value={model}
              onChange={(e) => setModel(e.target.value)}
              className="w-full px-3 py-2 rounded-xl bg-white/5 border border-white/10 text-white text-xs outline-none focus:border-white/30 font-mono"
            />
          </label>
          <div className="flex items-center justify-between pt-1">
            <span className="text-[11px] text-neutral-400">
              {saveError ? saveError : saveSuccess ? t('Key saved.') : t('Used by all your bots')}
            </span>
            <button
              type="submit"
              disabled={isSaving || !openRouterKey.trim()}
              className="px-3.5 py-1.5 rounded-xl text-xs font-semibold bg-accent text-accent-fg hover:bg-accent/90 transition-all disabled:opacity-40"
            >
              {isSaving ? t('Saving…') : t('Save key')}
            </button>
          </div>
        </form>
      )}

      {isSignedIn && <LinkedComputers />}

      {isSignedIn && (
        <button
          onClick={handleLogout}
          disabled={isSigningOut}
          className="px-4 py-2 rounded-xl text-xs font-medium border border-red-400/40 text-red-400 hover:bg-red-400/10 transition-colors"
        >
          {isSigningOut ? t('Signing out…') : t('Sign out')}
        </button>
      )}
    </div>
  );
};

/** Settings as a page like the others: account, appearance, voice,
 *  connections (with devices), and admin for admins. */
export const SettingsView: React.FC<SettingsViewProps> = (props) => {
  const { section, onChangeSection, userProfile, isGuest } = props;
  const t = useT();
  const revertPreview = useRef<() => void>(() => {});
  const registerRevert = useCallback((fn: () => void) => {
    revertPreview.current = fn;
  }, []);
  // An unsaved theme preview is dropped when leaving Appearance.
  useEffect(() => {
    if (section !== 'appearance') revertPreview.current();
  }, [section]);
  useEffect(() => () => revertPreview.current(), []);

  const canManageApps = !!userProfile?.local_mode || !!userProfile?.is_admin;
  const sections: [SettingsSection, string][] = [
    ['account', t('Account')],
    ['appearance', t('Appearance')],
    ['voice', t('Voice')],
    ['connections', t('Connections')],
    // The platform's people, bots and front desk; not on the desktop, which
    // has one person and no website.
    ...(userProfile?.is_admin && !userProfile.local_mode
      ? ([['admin', t('Platform')]] as [SettingsSection, string][])
      : []),
  ];
  const shown = sections.some(([id]) => id === section) ? section : sections[0][0];

  return (
    <div className="w-full h-full flex flex-col justify-between overflow-hidden">
      <PageHeader
        title={t('Settings')}
        description={t('Your account, how the app looks and sounds, and the tools it connects to.')}
      >
        {/* One line; on a phone it scrolls sideways rather than wrapping. */}
        <div className="flex gap-1 -mx-4 px-4 sm:mx-0 sm:px-0 overflow-x-auto no-scrollbar" role="tablist">
          {sections.map(([id, label]) => (
            <button
              key={id}
              role="tab"
              aria-selected={shown === id}
              onClick={() => onChangeSection(id)}
              className={`px-3 sm:px-3.5 py-1.5 rounded-full text-xs whitespace-nowrap flex-shrink-0 transition-colors ${
                shown === id ? 'bg-white/10 text-white' : 'text-neutral-400 hover:text-white hover:bg-white/[0.05]'
              }`}
            >
              {label}
            </button>
          ))}
        </div>
      </PageHeader>

      <div className={`flex-1 min-h-0 ${shown === 'admin' ? '' : 'overflow-y-auto p-4 sm:p-6'}`}>
        {shown === 'account' && (
          <div className="space-y-5">
            {(userProfile?.local_mode || !!(window as any).__TAURI__) && <UpdatesCard />}
            {isGuest || props.isTrial ? (
              <GuestAccount
                trial={!!props.isTrial}
                until={userProfile?.guest_until}
                onAuth={props.onAuth ?? (() => props.onRequireAuth())}
              />
            ) : (
              <>
                <AccountPanel userProfile={userProfile} onRefreshProfile={props.onRefreshProfile} />
                {userProfile?.authenticated && !userProfile?.local_mode && (
                  <NotificationsCard email={userProfile.email} onNotice={props.onNotice} />
                )}
              </>
            )}
          </div>
        )}
        {shown === 'appearance' && (
          <div className="max-w-2xl space-y-5">
            <LanguageCard canSaveToAccount={!!userProfile?.authenticated} onNotice={props.onNotice} />
            <AppearancePanel
              saved={props.theme}
              canSaveToAccount={!!userProfile?.authenticated}
              onSaved={props.onThemeSaved}
              registerRevert={registerRevert}
            />
          </div>
        )}
        {shown === 'voice' && (
          <div className="max-w-2xl">
            <VoicePanel settings={props.voiceSettings} onChange={props.onVoiceSettingsChange} />
          </div>
        )}
        {shown === 'connections' && (
          <ConnectionsView
            offices={props.offices}
            threads={props.threads}
            initialOfficeId={props.initialOfficeId}
            isGuest={isGuest || !!props.isTrial}
            onRequireAuth={props.onRequireAuth}
            onNotice={props.onNotice}
            onOpenDevices={props.onOpenDevices}
            canManageApps={canManageApps}
          />
        )}
        {shown === 'admin' && <AdminView embedded />}
      </div>

      {props.bottomDock && (
        <div className="panel-footer !h-auto min-h-[66px] px-3 py-2.5 justify-center">{props.bottomDock}</div>
      )}
    </div>
  );
};
