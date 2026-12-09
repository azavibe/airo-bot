import React, { useState, useEffect, useCallback, Suspense } from 'react';
import { Sidebar } from './components/Sidebar';
import { ChatAppsSplit } from './components/ChatAppsSplit';
import { MAX_ATTACHMENTS, addDocument, whyNotReadable } from './utils/files';
import { ChatStream } from './components/ChatStream';
import { AppsPanel } from './components/AppsPanel';
import { AuthModal } from './components/AuthModal';
import { SETTINGS_PATHS, SYNC_CODE_KEY, settingsSectionFromPath } from './components/settingsPaths';
import type { SettingsSection } from './components/settingsPaths';
import { BottomDock } from './components/BottomDock';
import { TopBar, isDesktopApp } from './components/TopBar';
import { RecordsProvider } from './state/records';
import type { RecordEventMessage } from './state/records';
import { lazyScreen, preloadScreens } from './utils/lazyScreen';
import { NameDialog, ConfirmDialog, NewRoomDialog } from './components/Dialogs';
import { applyAccountLanguage, translate, useT } from './i18n';
import type { OfficeEdit } from './components/EditOfficeDialog';
import { roomsOf, roomLabel } from './components/Sidebar';
import type { OfficeSetup } from './components/OnboardModal';
import { botModelLabel, roomName } from './utils/format';
import { NOTES_PAGE, oldestSeq } from './utils/chat';
import { Bell, X, Check } from 'lucide-react';
import { startUpdateChecks } from './state/updates';
import { keepGuestDraft, takeGuestDraft } from './utils/guestDraft';
import { takeHandoff, useFrontDesk } from './state/frontDesk';
import type { DeskSetup } from './state/frontDesk';
import { FrontDeskChat } from './components/FrontDeskChat';
import { SignupQuestion, signupQuestionAsked } from './components/SignupQuestion';
import { GuestBanner } from './components/GuestWelcome';
import { Theme, applyTheme, cacheTheme, loadCachedTheme, normalizeTheme, reapplyTheme, watchSystemMode } from './utils/theme';
import { VoiceSettings, loadVoiceSettings, speak, warmUpVoice } from './utils/voice';
import { enablePush, pushSupported, registerServiceWorker } from './utils/push';
import {
  Thread,
  Note,
  OfficeApp,
  OfficeRecord,
  Approval,
  Agent,
  WorkspaceWallet,
  UserProfile,
  AgentTaskPlan,
  Office,
  NoteAction,
  EditOfficeTab,
} from './types';

// Screens and dialogs that aren't on the first page load on first use.
const AppsHub = lazyScreen(() => import('./components/AppsHub'), (m) => m.AppsHub);
const ApprovalsView = lazyScreen(() => import('./components/ApprovalsView'), (m) => m.ApprovalsView);
const BotsView = lazyScreen(() => import('./components/BotsView'), (m) => m.BotsView);
const OnboardModal = lazyScreen(() => import('./components/OnboardModal'), (m) => m.OnboardModal);
const SettingsView = lazyScreen(() => import('./components/SettingsView'), (m) => m.SettingsView);
const ConnectModal = lazyScreen(() => import('./components/ConnectModal'), (m) => m.ConnectModal);
const BotSettingsModal = lazyScreen(() => import('./components/BotSettingsModal'), (m) => m.BotSettingsModal);
const ContactsView = lazyScreen(() => import('./components/ContactsView'), (m) => m.ContactsView);
const GuestApprovals = lazyScreen(() => import('./components/GuestPages'), (m) => m.GuestApprovals);
const GuestBots = lazyScreen(() => import('./components/GuestPages'), (m) => m.GuestBots);
const GuestContacts = lazyScreen(() => import('./components/GuestPages'), (m) => m.GuestContacts);
const SearchPalette = lazyScreen(() => import('./components/SearchPalette'), (m) => m.SearchPalette);
const EditOfficeDialog = lazyScreen(() => import('./components/EditOfficeDialog'), (m) => m.EditOfficeDialog);

export type Tab = 'chat' | 'apps' | 'approvals' | 'bots' | 'contacts' | 'settings';

const TAB_PATHS: Record<Tab, string> = {
  chat: '/',
  apps: '/apps',
  approvals: '/approvals',
  bots: '/bots',
  contacts: '/contacts',
  settings: '/settings',
};

// One mapping from URL to view, used on first load and on Back/Forward, so
// every address the server hands to the SPA lands on a real screen.
const tabFromPath = (path: string): Tab => {
  if (path.startsWith('/apps') || path.startsWith('/dash')) return 'apps';
  if (path.startsWith('/approvals')) return 'approvals';
  if (path.startsWith('/bots') || path.startsWith('/tasks') || path.startsWith('/agents')) return 'bots';
  if (path.startsWith('/contacts')) return 'contacts';
  // Connections and Admin live inside Settings; their old addresses still work.
  if (
    path.startsWith('/settings') ||
    path === '/connections' ||
    path.startsWith('/connections/') ||
    path === '/admin' ||
    path.startsWith('/admin/')
  )
    return 'settings';
  return 'chat';
};

const roomFromUrl = (): string | null => new URLSearchParams(window.location.search).get('room');

const appSlugFromPath = (path: string): string | null => {
  const match = path.match(/^\/apps\/([^/]+)/);
  return match ? decodeURIComponent(match[1]) : null;
};

const PUSH_DISMISSED_KEY = 'air.pushBannerDismissed';

/** One write to the server; throws the server's short message on failure. */
async function postJson(url: string, body: Record<string, unknown> = {}, method = 'POST'): Promise<any> {
  let res: Response;
  try {
    res = await fetch(url, {
      method,
      headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
      body: JSON.stringify(body),
    });
  } catch {
    throw new Error('Could not reach Airobot. Check your connection and try again.');
  }
  const data = await res.json().catch(() => null);
  if (!res.ok) throw new Error(data?.error || 'That did not work. Please try again.');
  return data;
}

const newKey = () =>
  typeof crypto !== 'undefined' && 'randomUUID' in crypto
    ? crypto.randomUUID()
    : `${Date.now()}-${Math.random().toString(36).slice(2)}`;

type Dialog =
  | { kind: 'renameOffice'; office: Office }
  | { kind: 'deleteOffice'; office: Office }
  | { kind: 'newRoom'; office: Office }
  | { kind: 'renameRoom'; thread: Thread }
  | { kind: 'deleteRoom'; thread: Thread }
  | { kind: 'editOffice'; office: Office; tab?: EditOfficeTab }
  | { kind: 'renameBot'; agent: Agent }
  | { kind: 'deleteBot'; agent: Agent }
  | { kind: 'deleteNote'; note: Note }
  | { kind: 'deleteApp'; app: OfficeApp }
  | { kind: 'deleteRecord'; record: OfficeRecord }
  | null;

export const App: React.FC = () => {
  // `tr`, not `t`: threads are `t` throughout this file.
  const tr = useT();
  // Navigation State
  const [activeTab, setActiveTab] = useState<Tab>(() => tabFromPath(window.location.pathname));
  const [isMobileSidebarOpen, setIsMobileSidebarOpen] = useState(false);
  const openMobileNav = useCallback(() => setIsMobileSidebarOpen(true), []);
  const [inDesktopApp] = useState(isDesktopApp);
  // The desktop window is an app, not a web page: right-click never shows
  // the webview's Back / Reload / Save as menu. Text fields and selected
  // text keep theirs (copy and paste), and rows show the app's own menus.
  useEffect(() => {
    if (!inDesktopApp) return;
    const onContext = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null;
      if (target?.closest('input, textarea, [contenteditable="true"]')) return;
      if ((window.getSelection()?.toString() ?? '').trim()) return;
      e.preventDefault();
    };
    document.addEventListener('contextmenu', onContext);
    return () => document.removeEventListener('contextmenu', onContext);
  }, [inDesktopApp]);
  const [editingBot, setEditingBot] = useState<Agent | null>(null);
  const [newBotOffice, setNewBotOffice] = useState<Office | null>(null);
  const [isOnboardOpen, setIsOnboardOpen] = useState(false);
  // While the office setup is open, the message bar answers it.
  const setupSendRef = React.useRef<((text: string) => Promise<void>) | null>(null);
  const [onboardTarget, setOnboardTarget] = useState<{ mode: 'new' | 'setup'; office?: Office }>({ mode: 'new' });
  // What Airo (the front desk) learned before sign-up, for office setup.
  const [onboardPrefill, setOnboardPrefill] = useState<{ businessType?: string; goals?: string } | undefined>();
  const [dialog, setDialog] = useState<Dialog>(null);
  // Editing an office is a page in the main area, like setting one up.
  const editingOffice = dialog?.kind === 'editOffice' ? dialog : null;
  const pageOpen = isOnboardOpen || !!editingOffice;
  const [isSearchOpen, setIsSearchOpen] = useState(false);
  // Desktop app: the AI tool chosen for this computer (null: none chosen,
  // undefined: not known yet / not the desktop app).
  const [localEngine, setLocalEngine] = useState<string | null | undefined>(undefined);
  const [isAuthModalOpen, setIsAuthModalOpen] = useState(false);
  // 'start' for someone new (the default), 'signin' for an existing account.
  const [authIntent, setAuthIntent] = useState<'start' | 'signin'>('start');
  // What a guest wrote before signing in; it waits in the message box after.
  const [guestDraft, setGuestDraft] = useState('');
  const openAuth = (intent: 'start' | 'signin') => {
    setAuthIntent(intent);
    setIsAuthModalOpen(true);
  };
  const [settingsSection, setSettingsSection] = useState<SettingsSection>(() =>
    settingsSectionFromPath(window.location.pathname)
  );
  const [isConnectModalOpen, setIsConnectModalOpen] = useState(false);
  const [showPushBanner, setShowPushBanner] = useState(false);
  const [pushStatusMsg, setPushStatusMsg] = useState<string | null>(null);
  // One place for short success/failure feedback, so no action fails silently.
  const [notice, setNotice] = useState<{ kind: 'ok' | 'error'; text: string } | null>(null);

  // Design Mode & Chat Composer Injection (Orca Pattern)
  const [designMode, setDesignMode] = useState(false);
  const [composerText, setComposerText] = useState('');
  const [activeAgentPlan, setActiveAgentPlan] = useState<AgentTaskPlan | null>(null);

  // User Profile
  const [userProfile, setUserProfile] = useState<UserProfile | null>(null);
  const [theme, setTheme] = useState<Theme>(() => loadCachedTheme());
  // "System" appearance: repaint when the OS switches light/dark.
  useEffect(() => watchSystemMode(reapplyTheme), []);

  // Check for updates (desktop app, signed in): at start and every 6 hours.
  const signedIn = !!userProfile?.authenticated;
  useEffect(() => {
    if (!inDesktopApp || !signedIn) return;
    return startUpdateChecks();
  }, [inDesktopApp, signedIn]);

  // The left sidebar can shrink to a rail of icons (desktop widths).
  const [sidebarRail, setSidebarRail] = useState<boolean>(() => {
    try {
      return localStorage.getItem('air.sidebarRail') === '1';
    } catch {
      return false;
    }
  });
  const toggleSidebarRail = () =>
    setSidebarRail((v) => {
      try {
        localStorage.setItem('air.sidebarRail', v ? '0' : '1');
      } catch {}
      return !v;
    });
  const [voiceSettings, setVoiceSettings] = useState<VoiceSettings>(() => loadVoiceSettings());
  // The note stream outlives renders; read the latest voice settings from a ref.
  const voiceRef = React.useRef(voiceSettings);
  voiceRef.current = voiceSettings;
  // The AI voice is loaded a few seconds after start (and when it changes),
  // out of the way of the app's own start.
  useEffect(() => {
    const timer = window.setTimeout(() => void warmUpVoice(voiceSettings).catch(() => undefined), 4000);
    return () => window.clearTimeout(timer);
  }, [voiceSettings.tts, voiceSettings.speakReplies, voiceSettings.keepAliveSec]);
  const speakWhereRef = React.useRef('');

  // Data State
  const [threads, setThreads] = useState<Thread[]>([]);
  const [offices, setOffices] = useState<Office[]>([]);
  // A notification opens its chat: /chat?room=<id> (src/notify.rs).
  const [activeThreadId, setActiveThreadId] = useState<string | null>(roomFromUrl);
  const [notes, setNotes] = useState<Note[]>([]);
  // Which room `notes` belongs to, and whether older messages are left to load.
  const [notesPage, setNotesPage] = useState<{ threadId: string | null; hasMore: boolean; earlier: number | null }>({
    threadId: null,
    hasMore: false,
    earlier: null,
  });
  const [apps, setApps] = useState<OfficeApp[]>([]);
  const [activeAppSlug, setActiveAppSlug] = useState<string | null>(() =>
    appSlugFromPath(window.location.pathname)
  );
  // The Apps page starts on the apps as cards; /apps/:slug opens one.
  const [appsHome, setAppsHome] = useState(() => !appSlugFromPath(window.location.pathname));
  const [records, setRecords] = useState<Record<string, OfficeRecord[]>>({});
  const [approvals, setApprovals] = useState<Approval[]>([]);
  const [agents, setAgents] = useState<Agent[]>([]);
  const [wallet, setWallet] = useState<WorkspaceWallet | null>(null);

  // Modal routes and browser Back/Forward. Tabs push history entries, so the
  // view must follow the URL when the user navigates back.
  useEffect(() => {
    const path = window.location.pathname;
    if (path.startsWith('/signin')) {
      setIsAuthModalOpen(true);
    }

    const onPopState = () => {
      const nextPath = window.location.pathname;
      const room = roomFromUrl();
      if (room) {
        setActiveThreadId(room);
        window.history.replaceState(null, '', nextPath);
      }
      setActiveTab(tabFromPath(nextPath));
      setSettingsSection(settingsSectionFromPath(nextPath));
      const slug = appSlugFromPath(nextPath);
      if (slug) setActiveAppSlug(slug);
      setAppsHome(!slug);
    };
    window.addEventListener('popstate', onPopState);
    if (roomFromUrl()) window.history.replaceState(null, '', path);
    // A tapped notification in a window that is already open: the service
    // worker asks the app to go there, without a reload.
    const onWorkerMessage = (event: MessageEvent) => {
      const href = event.data?.type === 'air:open' ? event.data.href : null;
      if (typeof href !== 'string' || !href.startsWith('/') || href.startsWith('//')) return;
      window.history.pushState(null, '', href);
      onPopState();
    };
    void registerServiceWorker();
    if ('serviceWorker' in navigator) navigator.serviceWorker.addEventListener('message', onWorkerMessage);
    return () => {
      window.removeEventListener('popstate', onPopState);
      if ('serviceWorker' in navigator) navigator.serviceWorker.removeEventListener('message', onWorkerMessage);
    };
  }, []);

  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(null), notice.kind === 'error' ? 6000 : 3500);
    return () => clearTimeout(timer);
  }, [notice]);

  const showError = (text: string) => setNotice({ kind: 'error', text });
  const showOk = (text: string) => setNotice({ kind: 'ok', text });

  // Not signed in at all (a visitor): pages show examples, Airo answers.
  const isGuest = userProfile?.authenticated === false;
  // A guest account: made the first time a visitor creates something;
  // everything works except AI credits and outside connections, and signing
  // up keeps it all (guest.rs).
  const isTrial = !!userProfile?.guest;

  // Airo (the front desk) answers visitors; see state/frontDesk.ts.
  const desk = useFrontDesk(isGuest || isTrial);
  // A guest account sees Airo in the middle until it opens a room; the
  // menu's Airo entry brings it back.
  const [airoOpen, setAiroOpen] = useState(true);
  const showDesk = desk.enabled && (isGuest || (isTrial && airoOpen));
  // A form to open once the guest office exists (the page's first action).
  const [startForm, setStartForm] = useState<'contact' | null>(null);
  // Set first: the page switches to the real one while the account is made.
  const startHere = (form: 'contact') => {
    setStartForm(form);
    void ensureAccount().then(({ ok }) => {
      if (!ok) setStartForm(null);
    });
  };
  const selectRoom = (id: string) => {
    setActiveThreadId(id);
    setAiroOpen(false);
    setDialog((d) => (d?.kind === 'editOffice' ? null : d));
  };

  // Right after sign-up, what the visitor told Airo sets up their first
  // office, so nothing is asked twice. Otherwise a message written before
  // signing in comes back in the message box (the sign-in link may open in
  // a new tab, so it is kept in this browser).
  // TODO(air): it is put back, not sent, so following an email link never
  // spends credits by itself; sending it would save one tap.
  const handedOff = React.useRef(false);
  // Someone who came through Airo gets one optional question after setup.
  const [askAfterSignup, setAskAfterSignup] = useState(false);
  useEffect(() => {
    if (!userProfile?.authenticated || offices.length === 0 || handedOff.current) return;
    handedOff.current = true;
    const draft = takeGuestDraft();
    takeHandoff().then((profile) => {
      if (profile?.business) {
        const primary = offices.find((o) => o.primary) ?? offices[0];
        setOnboardPrefill({
          businessType: profile.business,
          goals: (profile.needs ?? []).join(', ') || draft || undefined,
        });
        setOnboardTarget({ mode: 'setup', office: primary });
        setIsOnboardOpen(true);
        if (!signupQuestionAsked()) setAskAfterSignup(true);
      } else if (draft) {
        setComposerText(draft);
        setActiveTab('chat');
        setNotice({ kind: 'ok', text: tr('Your message is in the box below. Send it when you’re ready.') });
      }
    });
  }, [userProfile?.authenticated, offices]);

  // /signin is a modal over the app; a signed-in visitor has nothing to do there.
  useEffect(() => {
    if (userProfile?.authenticated && window.location.pathname.startsWith('/signin')) {
      setIsAuthModalOpen(false);
      window.history.replaceState(null, '', '/');
    }
  }, [userProfile?.authenticated]);

  // Push needs a signed-in account; offer it once per device, not on every load.
  useEffect(() => {
    if (!userProfile?.authenticated) return;
    let dismissed = false;
    try {
      dismissed = localStorage.getItem(PUSH_DISMISSED_KEY) === '1';
    } catch {}
    const isMobile = window.innerWidth <= 768 || window.location.search.includes('paired=phone');
    if (
      !dismissed &&
      isMobile &&
      pushSupported() &&
      Notification.permission === 'default'
    ) {
      setShowPushBanner(true);
    }
  }, [userProfile?.authenticated]);

  const dismissPushBanner = () => {
    setShowPushBanner(false);
    try {
      localStorage.setItem(PUSH_DISMISSED_KEY, '1');
    } catch {}
  };

  const handleEnablePush = async () => {
    const result = await enablePush();
    if (result === 'on') {
      setPushStatusMsg(tr('Notifications are on for this device.'));
      setTimeout(dismissPushBanner, 2500);
      return;
    }
    dismissPushBanner();
    if (result === 'unavailable') showError(tr('Phone notifications aren’t set up on this server yet.'));
    else if (result === 'error') showError(tr('Notifications could not be turned on here. Try again.'));
  };

  const handleTabChange = (tab: Tab) => {
    // Going anywhere closes the office setup or settings shown in the main area.
    setIsOnboardOpen(false);
    setDialog((d) => (d?.kind === 'editOffice' ? null : d));
    setStartForm(null);
    setActiveTab(tab);
    if (tab === 'apps') setAppsHome(true);
    const path =
      tab === 'settings'
          ? SETTINGS_PATHS[settingsSection]
          : TAB_PATHS[tab];
    if (window.location.pathname !== path) {
      window.history.pushState(null, '', path);
    }
  };

  /** Opens Settings at one section (its own address, so Back works). */
  const openSettings = (section?: SettingsSection) => {
    const next = section ?? 'account';
    setSettingsSection(next);
    setActiveTab('settings');
    if (window.location.pathname !== SETTINGS_PATHS[next]) {
      window.history.pushState(null, '', SETTINGS_PATHS[next]);
    }
  };

  // Guests can look around, but anything that writes needs an account:
  // send them to sign-in instead of letting the action fail silently.
  /** A guest account for a visitor, made the first time they create
   *  something, so nothing they make is lost; resolves with their first
   *  office. Already signed in (or a guest): nothing to do. */
  const ensureAccount = async (quiet = false): Promise<{ ok: boolean; office: Office | null }> => {
    if (!isGuest) return { ok: true, office: null };
    try {
      const res = await fetch('/api/guest', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
        body: JSON.stringify({ idempotency_key: newKey() }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) {
        showError(data.error || tr('Couldn’t start a guest office. Create an account instead.'));
        openAuth('start');
        return { ok: false, office: null };
      }
      await fetchInitialData();
      const list = await fetch('/api/offices', { headers: { Accept: 'application/json' } })
        .then((r) => (r.ok ? r.json() : null))
        .catch(() => null);
      const office: Office | null = (list?.offices ?? []).find((o: Office) => o.primary) ?? null;
      if (!quiet) showOk(tr('Your guest office is ready. Create your account any time to keep it.'));
      return { ok: true, office };
    } catch {
      showError(tr('Could not reach the server. Check your connection and try again.'));
      return { ok: false, office: null };
    }
  };

  const openOfficeSetup = (target: { mode: 'new' | 'setup'; office?: Office }) => {
    if (isGuest) {
      void ensureAccount().then(({ ok, office }) => {
        if (!ok) return;
        setOnboardTarget(office ? { mode: 'setup', office } : { mode: 'new' });
        setIsOnboardOpen(true);
      });
    } else {
      setOnboardTarget(target);
      setIsOnboardOpen(true);
    }
  };
  /** "Set it up" in Airo's chat: the guest office (made now if needed),
   *  set up with what the visitor chose there. Airo says how it went. */
  const setupFromChat = async (setup: DeskSetup): Promise<boolean> => {
    const { ok, office: made } = await ensureAccount(true);
    if (!ok) return false;
    const office = made ?? offices.find((o) => o.primary) ?? offices[0];
    if (!office) return false;
    try {
      await postJson('/api/office/onboard', {
        business_type: setup.business_type,
        replaced_saas: [],
        teams: setup.teams,
        goals: setup.goals,
        company_name: setup.company_name,
        workspace_id: office.id,
        utc_offset_minutes: -new Date().getTimezoneOffset(),
        idempotency_key: newKey(),
      });
      await fetchInitialData();
      await loadApps();
      return true;
    } catch (err) {
      console.warn('setting up from the chat failed', err);
      return false;
    }
  };

  // "Set up office" buttons set up the office of the room you are in.
  const openOnboard = () => {
    const office = officeOfThread(activeThreadId) ?? offices.find((o) => o.primary);
    openOfficeSetup(office ? { mode: 'setup', office } : { mode: 'new' });
  };

  // Apps belong to an office: the office of the room you are in (or your
  // first office). Every apps request names it.
  const appsOfficeRef = React.useRef<string | null>(null);
  const officeQs = () => (appsOfficeRef.current ? `?office=${appsOfficeRef.current}` : '');

  const fetchAppRecords = useCallback(async (slug: string) => {
    try {
      const res = await fetch(`/api/office/apps/${slug}/records${officeQs()}`);
      if (res.ok) {
        const data: OfficeRecord[] = await res.json();
        setRecords((prev) => ({ ...prev, [slug]: data }));
      }
    } catch {}
  }, []);

  const loadApps = useCallback(async () => {
    try {
      const res = await fetch(`/api/office/apps${officeQs()}`);
      if (!res.ok) return;
      const appList: OfficeApp[] = await res.json();
      setApps(appList);
      setRecords({});
      setActiveAppSlug((prev) => {
        const slug = prev && appList.some((a) => a.slug === prev) ? prev : appList[0]?.slug ?? null;
        if (slug) fetchAppRecords(slug);
        return slug;
      });
    } catch {}
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [fetchAppRecords]);

  // Initial load: independent requests run in parallel, once. Thread
  // switches only load that thread's notes (effect below), not everything.
  const fetchInitialData = useCallback(async () => {
    const getJson = async (url: string, json = false) => {
      try {
        const res = await fetch(url, json ? { headers: { Accept: 'application/json' } } : undefined);
        return res.ok ? await res.json() : null;
      } catch {
        return null;
      }
    };

    const [uData, wData, tData, aData, apData, agData, tskData, ofData] = await Promise.all([
      getJson('/api/me'),
      getJson('/api/office/wallet'),
      getJson('/threads', true),
      getJson(`/api/office/apps${officeQs()}`),
      getJson('/approvals', true),
      getJson('/agents', true),
      getJson('/tasks', true),
      getJson('/api/offices', true),
    ]);
    if (ofData) setOffices(ofData.offices || []);

    if (uData) {
      setUserProfile(uData as UserProfile);
      // A signed-in account's theme wins over this device's cache; an
      // account that never saved one (a new one, a guest) keeps the look
      // already chosen on this device.
      if ((uData as UserProfile).authenticated && uData.ui_theme) {
        const accountTheme = normalizeTheme(uData.ui_theme);
        setTheme(accountTheme);
        applyTheme(accountTheme);
        cacheTheme(accountTheme);
      }
      if ((uData as UserProfile).authenticated) {
        // The same for the language the app is shown in.
        applyAccountLanguage((uData as UserProfile).ui_language);
      }
    }
    if (wData) setWallet(wData);

    if (tData) {
      const list: Thread[] = tData.threads || [];
      setThreads(list);
      if (list.length > 0) {
        setActiveThreadId((prev) => (prev && list.some((t) => t.id === prev) ? prev : list[0].id));
      } else {
        setActiveThreadId(null);
      }
    }

    if (aData) {
      const appList = aData as OfficeApp[];
      setApps(appList);
      if (appList.length > 0) {
        let slug = appList[0].slug;
        setActiveAppSlug((prev) => {
          if (prev && appList.some((a) => a.slug === prev)) {
            slug = prev;
            return prev;
          }
          return appList[0].slug;
        });
        fetchAppRecords(slug);
      }
    }

    if (apData) setApprovals(apData.approvals || []);
    if (agData) setAgents(agData.agents || []);

    applyTasks(tskData);
  }, [fetchAppRecords]);

  // The task that is running or waiting, shown above the composer.
  const applyTasks = (tskData: any) => {
    if (tskData) {
      const activeTask = (tskData.tasks || []).find(
        (t: any) => t.status === 'running' || t.status === 'queued' || t.status === 'waiting_approval'
      );
      if (activeTask) {
        setActiveAgentPlan({
          id: activeTask.id,
          title: activeTask.title || 'Office task',
          status: activeTask.status === 'waiting_approval' ? 'waiting_approval' : activeTask.status === 'running' ? 'running' : 'queued',
          fsm_state: activeTask.fsm_state || activeTask.status,
          // The task list carries no step breakdown; show only what is real.
          steps: [],
        });
      } else {
        setActiveAgentPlan(null);
      }
    }
  };

  // Approvals and tasks change when a card's change is decided or proposed.
  const refreshWork = async () => {
    try {
      const [ap, tk] = await Promise.all([
        fetch('/approvals', { headers: { Accept: 'application/json' } }).then((r) => (r.ok ? r.json() : null)),
        fetch('/tasks', { headers: { Accept: 'application/json' } }).then((r) => (r.ok ? r.json() : null)),
      ]);
      if (ap) setApprovals(ap.approvals || []);
      applyTasks(tk);
    } catch {}
  };

  // Initial Data Fetch
  useEffect(() => {
    fetchInitialData();
  }, [fetchInitialData]);

  // The screens that aren't on the first page download once it's idle.
  useEffect(() => preloadScreens(), []);

  // An invite link (/?invite=…, issue #29): kept on this device until the
  // person is signed in (the sign-in email may open a new tab), then
  // accepted, and the office opens.
  // A computer asking to sync (/settings?sync_code=…, issue #28): kept on
  // this device until the person is signed in, then Settings → Account asks
  // them to allow it.
  useEffect(() => {
    const code = new URLSearchParams(window.location.search).get('sync_code');
    if (!code) return;
    try {
      localStorage.setItem(SYNC_CODE_KEY, code);
    } catch {}
    const url = new URL(window.location.href);
    url.searchParams.delete('sync_code');
    window.history.replaceState(null, '', url.pathname + url.search + url.hash);
  }, []);
  useEffect(() => {
    if (!userProfile || userProfile.local_mode) return;
    let code: string | null = null;
    try {
      code = localStorage.getItem(SYNC_CODE_KEY);
    } catch {}
    if (!code) return;
    if (!userProfile.authenticated) {
      setIsAuthModalOpen(true);
      return;
    }
    openSettings('account');
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [userProfile]);

  const INVITE_KEY = 'airobot.invite';
  useEffect(() => {
    const fromUrl = new URLSearchParams(window.location.search).get('invite');
    if (fromUrl) {
      try {
        localStorage.setItem(INVITE_KEY, fromUrl);
      } catch {}
      const url = new URL(window.location.href);
      url.searchParams.delete('invite');
      window.history.replaceState(null, '', url.pathname + url.search + url.hash);
    }
  }, []);
  useEffect(() => {
    if (!userProfile) return;
    let token: string | null = null;
    try {
      token = localStorage.getItem(INVITE_KEY);
    } catch {}
    if (!token) return;
    if (!userProfile.authenticated) {
      setIsAuthModalOpen(true);
      return;
    }
    try {
      localStorage.removeItem(INVITE_KEY);
    } catch {}
    (async () => {
      try {
        const res = await fetch('/api/invites/accept', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
          body: JSON.stringify({ token, idempotency_key: newKey() }),
        });
        const data = await res.json().catch(() => null);
        if (!res.ok) throw new Error(data?.error || tr('That did not work. Please try again.'));
        showOk(tr('You joined {office}.', { office: data?.office?.name ?? '' }));
        await fetchInitialData();
      } catch (e) {
        showError(e instanceof Error ? e.message : tr('That did not work. Please try again.'));
      }
    })();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [userProfile?.authenticated]);

  // Ctrl/Cmd+K opens search from anywhere.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setIsSearchOpen((v) => !v);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  // Desktop app: which AI tool this computer uses, so bots that follow the
  // computer's default can say which AI answers for them.
  useEffect(() => {
    if (!userProfile?.local_mode) return;
    const invoke = (window as any).__TAURI__?.core?.invoke;
    if (!invoke) return;
    invoke('local_bot_status')
      .then((st: any) => setLocalEngine(st?.engine ?? null))
      .catch(() => setLocalEngine(undefined));
  }, [userProfile?.local_mode, isConnectModalOpen]);

  // Thread notes: load once per thread, then apply each streamed note
  // directly instead of re-downloading the whole thread on every event.
  useEffect(() => {
    if (!activeThreadId) return;
    let cancelled = false;

    // The newest page; "Load earlier" fetches the ones before it.
    const loadThreadNotes = () => {
      fetch(`/threads/${activeThreadId}?limit=${NOTES_PAGE}`, { headers: { Accept: 'application/json' } })
        .then((res) => (res.ok ? res.json() : null))
        .then((data) => {
          if (!cancelled && data?.notes) {
            setNotes(data.notes);
            setNotesPage({
              threadId: activeThreadId,
              hasMore: !!data.has_more,
              earlier: typeof data.earlier === 'number' ? data.earlier : null,
            });
          }
        })
        .catch(() => {});
    };

    loadThreadNotes();

    const eventSource = new EventSource(`/threads/${activeThreadId}/events`);
    eventSource.addEventListener('note', (event) => {
      try {
        const incoming = JSON.parse((event as MessageEvent).data) as Note;
        if (incoming.thread_id !== activeThreadId) return;
        // Read a bot's reply aloud when the person asked for that.
        const v = voiceRef.current;
        if (v.speakReplies && v.tts !== 'off' && incoming.author_kind !== 'human') {
          // One voice at a time; the bar above the message box says who.
          speak(incoming.body, v, { who: incoming.author_name || 'A bot', where: speakWhereRef.current }).catch((err) =>
            showError(err instanceof Error ? err.message : 'Could not read the reply aloud.')
          );
        }
        setNotes((prev) => {
          // Replace an optimistic local copy of our own message, skip duplicates.
          if (prev.some((n) => n.id === incoming.id)) return prev;
          const withoutEcho = prev.filter(
            (n) => !(n.id.startsWith('local-') && n.body === incoming.body && n.author_kind === incoming.author_kind)
          );
          return [...withoutEcho, incoming];
        });
      } catch {
        loadThreadNotes();
      }
    });

    return () => {
      cancelled = true;
      eventSource.close();
    };
  }, [activeThreadId]);

  // "Load earlier": the page of messages just before the oldest one shown.
  const loadEarlierNotes = useCallback(async () => {
    const threadId = notesPage.threadId;
    const before = oldestSeq(notes);
    if (!threadId || before === null || !notesPage.hasMore) return;
    try {
      const res = await fetch(`/threads/${threadId}?before_seq=${before}&limit=${NOTES_PAGE}`, {
        headers: { Accept: 'application/json' },
      });
      if (!res.ok) throw new Error('load');
      const data = await res.json();
      const older: Note[] = Array.isArray(data?.notes) ? data.notes : [];
      setNotes((prev) => {
        if (prev[0]?.thread_id && prev[0].thread_id !== threadId) return prev;
        const have = new Set(prev.map((n) => n.id));
        return [...older.filter((n) => !have.has(n.id)), ...prev];
      });
      setNotesPage((p) =>
        p.threadId !== threadId
          ? p
          : {
              threadId,
              hasMore: !!data?.has_more,
              earlier: data?.has_more ? (p.earlier === null ? null : Math.max(p.earlier - older.length, 0) || null) : 0,
            }
      );
    } catch {
      showError(translate('Could not load earlier messages. Please try again.'));
    }
  }, [notes, notesPage]);

  // The wallet changes as bots answer on the platform's AI; re-read it so
  // the chat can say when a credit limit is reached.
  const refreshWallet = useCallback(async () => {
    try {
      const res = await fetch('/api/office/wallet');
      if (res.ok) setWallet(await res.json());
    } catch {}
    // Each office's spend this month (the header chip) moves with it.
    try {
      const res = await fetch('/api/offices', { headers: { Accept: 'application/json' } });
      if (!res.ok) return;
      const fresh: Office[] = (await res.json()).offices ?? [];
      setOffices((prev) =>
        prev.map((o) => {
          const f = fresh.find((x) => x.id === o.id);
          return f
            ? {
                ...o,
                month_spent_credits: f.month_spent_credits,
                monthly_cap_credits: f.monthly_cap_credits,
                cap_reached: f.cap_reached,
              }
            : o;
        })
      );
    } catch {}
  }, []);

  // An app's quick action: the job goes to the office's group chat, where
  // the Architect hands it to the right bot, and the chat opens on it.
  const askTeam = async (message: string) => {
    const office = offices.find((o) => o.id === appsOfficeRef.current) ?? offices.find((o) => o.primary);
    const chat = threads.find((t) => t.workspace_id === office?.id && t.kind === 'office');
    if (!chat) {
      showError('Open the office chat first; quick actions are sent there.');
      return;
    }
    setActiveThreadId(chat.id);
    handleTabChange('chat');
    try {
      const res = await fetch(`/threads/${chat.id}/notes`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
        body: JSON.stringify({ body: message, kind: 'status' }),
      });
      if (!res.ok) throw new Error();
      refreshWallet();
      window.setTimeout(refreshWallet, 4000);
    } catch {
      showError('Could not send that to your team. Try again.');
    }
  };

  // A quote becomes an invoice or a project (its app's convert rule).
  const convertRecord = async (record: { id: string }, toApp: string) => {
    try {
      const res = await fetch(`/api/office/records/${record.id}/convert${officeQs()}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
        body: JSON.stringify({ to_app: toApp, idempotency_key: `convert:${record.id}:${toApp}` }),
      });
      const data = await res.json().catch(() => null);
      if (!res.ok) throw new Error(data?.error || 'That did not work.');
      const title = apps.find((a) => a.slug === toApp)?.title ?? toApp;
      showOk(data?.already ? `Already in ${title}.` : `Added to ${title}.`);
      if (activeAppSlug) fetchAppRecords(activeAppSlug);
      fetchAppRecords(toApp);
    } catch (e) {
      showError(e instanceof Error ? e.message : 'That did not work.');
    }
  };

  // Files dropped on the chat (or pasted), waiting for the next message.
  const [pendingFiles, setPendingFiles] = useState<File[]>([]);
  const addFiles = (files: File[]) => {
    const keep: File[] = [];
    for (const file of files) {
      const why = whyNotReadable(file);
      if (why) showError(why);
      else keep.push(file);
    }
    if (keep.length === 0) return;
    setPendingFiles((prev) => {
      const next = [...prev, ...keep];
      if (next.length > MAX_ATTACHMENTS) showError(tr('Up to {n} files go with one message.', { n: MAX_ATTACHMENTS }));
      return next.slice(0, MAX_ATTACHMENTS);
    });
  };

  const handleSendMessage = async (text: string) => {
    if (isGuest || (isTrial && showDesk)) {
      // Airo answers when the front desk is open; otherwise (or over a
      // limit) the message is kept and sign-up opens.
      if (desk.enabled && (await desk.send(text))) return;
      keepGuestDraft(text);
      setGuestDraft(text);
      openAuth('start');
      throw new Error('sign-in required');
    }
    if (activeOfficeRole() === 'viewer') {
      showError(tr('You can view this office. Ask its owner to make you a member to write here.'));
      throw new Error('view only');
    }
    if (!activeThreadId) {
      showError('Set up your office first; it creates the rooms your bots listen in.');
      setIsOnboardOpen(true);
      throw new Error('no room');
    }
    if (activeTab !== 'chat') handleTabChange('chat');
    // Files dropped on the chat go to the office's documents first (its bots
    // can then read them), and the message says what was attached.
    let outgoing = text;
    if (pendingFiles.length > 0) {
      const office = officeOfThread(activeThreadId) ?? offices.find((o) => o.primary);
      if (!office) {
        showError(tr('Set up your office first.'));
        throw new Error('no office');
      }
      const titles: string[] = [];
      try {
        for (const file of pendingFiles) titles.push(await addDocument(office.id, file));
      } catch (e) {
        showError(e instanceof Error ? e.message : tr('That did not work. Please try again.'));
        throw new Error('upload failed');
      }
      const files = titles.join(', ');
      outgoing = text
        ? `${text}\n\n${tr('Attached: {files}', { files })}`
        : tr('I attached {files}. Please read what I added and tell me what is in it.', { files });
      setPendingFiles([]);
    }
    let res: Response;
    try {
      res = await fetch(`/threads/${activeThreadId}/notes`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
        body: JSON.stringify({ body: outgoing, kind: 'status' }),
      });
    } catch {
      showError('Message not sent. Check your connection and try again.');
      throw new Error('network');
    }
    if (!res.ok) {
      const err = await res.json().catch(() => null);
      showError(err?.error ? `Message not sent: ${err.error}` : 'Message not sent. Please try again.');
      throw new Error('rejected');
    }
    // Use the server's id when returned, so the streamed copy of this
    // same note (which may arrive first) is recognised as a duplicate.
    const created = await res.json().catch(() => null);
    const serverId: string | undefined = created?.id ?? created?.note?.id;
    const newNote: Note = {
      id: serverId ?? `local-${Math.random().toString(36).slice(2)}`,
      seq: typeof (created?.seq ?? created?.note?.seq) === 'number' ? created?.seq ?? created?.note?.seq : undefined,
      thread_id: activeThreadId,
      body: text,
      author_user_id: userProfile?.id || 'user',
      author_name: userProfile?.handle ? `@${userProfile.handle}` : 'You',
      author_kind: 'human',
      created_at: new Date().toISOString(),
    };
    setNotes((prev) => (prev.some((n) => n.id === newNote.id) ? prev : [...prev, newNote]));
    // The reply is charged a moment after the message lands.
    refreshWallet();
    window.setTimeout(refreshWallet, 4000);
  };

  const handleDecideApproval = async (
    id: string,
    decision: 'approved' | 'rejected',
    reason?: string
  ) => {
    try {
      const res = await fetch(`/approvals/${id}/decide`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
        body: JSON.stringify({ decision, reason }),
      });
      if (!res.ok) {
        const err = await res.json().catch(() => null);
        showError(err?.error ? `Decision not saved: ${err.error}` : 'Decision not saved. Please try again.');
        return false;
      }
      setApprovals((prev) =>
        prev.map((a) => (a.id === id ? { ...a, status: decision } : a))
      );
      showOk(decision === 'approved' ? 'Approved. The agent will continue.' : 'Rejected. The agent was told why.');
      return true;
    } catch {
      showError('Decision not saved. Check your connection and try again.');
      return false;
    }
  };

  const handleUpdateRecordStatus = async (recordId: string, newStatus: string) => {
    if (!activeAppSlug) return;
    const slug = activeAppSlug;
    const record = (records[slug] || []).find((r) => r.id === recordId);
    // The card moves at once; the server confirms (or the list reloads).
    setRecords((prev) => ({
      ...prev,
      [slug]: (prev[slug] || []).map((r) =>
        r.id === recordId ? { ...r, status: newStatus, data: { ...r.data, stage: newStatus } } : r
      ),
    }));
    try {
      // The stage is kept in the record's data too (tables show it).
      const data = record && 'stage' in (record.data || {}) ? { ...record.data, stage: newStatus } : undefined;
      const res = await fetch(`/api/office/records/${recordId}${officeQs()}`, {
        method: 'PATCH',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ status: newStatus, data }),
      });
      if (!res.ok) showError('Could not move the record. Please try again.');
    } catch {
      showError('Could not move the record. Check your connection.');
    }
    fetchAppRecords(slug);
  };

  const handleCreateRecord = async (recordType: string, data: Record<string, any>, status?: string) => {
    if (!activeAppSlug) return;
    let res: Response;
    try {
      res = await fetch(`/api/office/apps/${activeAppSlug}/records${officeQs()}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ record_type: recordType, data, status }),
      });
    } catch {
      throw new Error('Could not save the record. Check your connection.');
    }
    if (!res.ok) {
      const err = await res.json().catch(() => null);
      throw new Error(err?.error || 'Could not save the record. Please try again.');
    }
    fetchAppRecords(activeAppSlug);
  };

  const officeOfThread = (id: string | null): Office | undefined => {
    const t = threads.find((x) => x.id === id);
    return t ? offices.find((o) => roomsOf(o, [t], offices).length > 0) : undefined;
  };
  /** The person's role in the office of the open chat. */
  const activeOfficeRole = () => officeOfThread(activeThreadId)?.role ?? 'owner';

  /** A new office (optionally set up for a business), or setting one up. */
  const handleOfficeSetup = async (data: OfficeSetup) => {
    let office = onboardTarget.office;
    // Minutes east of UTC, so the Architect's morning plan comes at 8 here.
    const utcOffset = -new Date().getTimezoneOffset();
    if (onboardTarget.mode === 'new') {
      const made = await postJson('/api/offices', {
        name: data.name,
        website: data.website,
        focus: data.focus,
        utc_offset_minutes: utcOffset,
        // A blank office gets the Architect's welcome; one set up for
        // areas gets the full kickoff from the setup call below.
        intro: data.teams.length === 0,
        idempotency_key: newKey(),
      });
      office = made.office as Office;
    }
    if (data.teams.length > 0 && office) {
      await postJson('/api/office/onboard', {
        business_type: data.businessType,
        replaced_saas: [],
        teams: data.teams,
        goals: data.goals,
        company_name: data.name,
        workspace_id: office.id,
        website: data.website,
        focus: data.focus,
        utc_offset_minutes: utcOffset,
        idempotency_key: newKey(),
      });
    } else if (office && onboardTarget.mode === 'setup' && data.name !== office.name) {
      await postJson(`/api/offices/${office.id}`, { name: data.name }, 'PATCH');
    }
    // Customers brought from another CRM become the office's contacts.
    if (data.contactsFile && office) {
      try {
        if (data.contactsFile.size > 900_000) throw new Error('That file is too big. Split it into files under 900 KB.');
        const r = await postJson(`/api/offices/${office.id}/contacts/import-csv`, {
          csv: await data.contactsFile.text(),
          idempotency_key: newKey(),
        });
        showOk(tr('{n} contacts added from {file}.', { n: r.added ?? 0, file: data.contactsFile.name }));
      } catch (err) {
        showError(err instanceof Error ? err.message : 'Could not import the contacts.');
      }
    }
    await fetchInitialData();
    // Open the new office's first room, if it has one.
    if (office) {
      const res = await fetch('/threads', { headers: { Accept: 'application/json' } }).catch(() => null);
      const list: Thread[] = res && res.ok ? (await res.json()).threads || [] : [];
      // A new or set-up office opens on its group chat, with the Architect.
      const chat =
        list.find((t) => t.workspace_id === office!.id && t.kind === 'office') ??
        list.find((t) => t.workspace_id === office!.id);
      if (chat) setActiveThreadId(chat.id);
    }
    // Tools picked during setup are connected next, on their own screen
    // (each one is a sign-in at the provider).
    if (data.connect.length > 0) {
      openSettings('connections');
      showOk(`${data.name} is ready. Connect your tools next.`);
      return;
    }
    handleTabChange('chat');
    showOk(
      onboardTarget.mode === 'new'
        ? data.teams.length > 0
          ? `${data.name} is ready.`
          : `${data.name} created. Add a bot with + next to its name.`
        : `${data.name} is set up.`
    );
  };

  /** Adds one ready-made app to the office in view. Unlike office setup it
   *  renames nothing and starts no bots. */
  const handleInstallApp = async (kind: 'crm' | 'social' | 'finance') => {
    if (isGuest && !(await ensureAccount()).ok) return;
    try {
      const data = await postJson(`/api/office/apps/install${officeQs()}`, { kind, idempotency_key: newKey() });
      await loadApps();
      if (data?.slug) handleSelectApp(data.slug, true);
      showOk(data?.apps_created?.length ? `${data.apps_created[0]} added.` : 'That app is already here.');
    } catch (err) {
      showError(err instanceof Error ? err.message : 'Could not add the app.');
    }
  };

  const handleSelectApp = (slug: string, openTab = false) => {
    setActiveAppSlug(slug);
    setAppsHome(false);
    fetchAppRecords(slug);
    if (openTab) setActiveTab('apps');
    const path = `/apps/${encodeURIComponent(slug)}`;
    if ((openTab || activeTab === 'apps') && window.location.pathname !== path) {
      window.history.pushState(null, '', path);
    }
  };

  const handleInspectWidget = (slug: string, viewId: string) => {
    setComposerText(`[Editing Mod: ${slug} | View: ${viewId}] Help me update this layout to `);
    handleTabChange('chat');
  };

  const handleResetMod = async (slug: string) => {
    try {
      const res = await fetch(`/api/office/apps/${slug}/reset${officeQs()}`, { method: 'POST' });
      if (res.ok) {
        const updatedApp: OfficeApp = await res.json();
        setApps((prev) => prev.map((a) => (a.slug === slug ? updatedApp : a)));
        fetchAppRecords(slug);
        showOk('App restored to its original layout.');
      } else {
        showError('Could not reset this app. Please try again.');
      }
    } catch (e) {
      console.error('Failed to reset mod:', e);
      showError('Could not reset this app. Check your connection.');
    }
  };

  const renameOffice = async (office: Office, name: string) => {
    await postJson(`/api/offices/${office.id}`, { name }, 'PATCH');
    setOffices((prev) => prev.map((o) => (o.id === office.id ? { ...o, name } : o)));
  };
  const deleteOffice = async (office: Office) => {
    await postJson(`/api/offices/${office.id}/delete`);
    await fetchInitialData();
    showOk(`${office.name} deleted.`);
  };
  const createRoom = async (office: Office, title: string, agentIds: string[]) => {
    const room = await postJson('/threads', {
      title,
      workspace_id: office.id,
      agent_ids: agentIds,
      idempotency_key: newKey(),
    });
    await fetchInitialData();
    setActiveThreadId(room.id);
    handleTabChange('chat');
  };
  const renameRoom = async (thread: Thread, name: string) => {
    const title = `#${name.replace(/^#/, '').trim()}`;
    await postJson(`/threads/${thread.id}/rename`, { title });
    setThreads((prev) => prev.map((t) => (t.id === thread.id ? { ...t, title } : t)));
  };
  const deleteRoom = async (thread: Thread) => {
    await postJson(`/threads/${thread.id}/delete`);
    if (activeThreadId === thread.id) setActiveThreadId(null);
    await fetchInitialData();
    showOk(`${roomLabel(thread, agents)} deleted.`);
  };
  // Archive hides a room (or a bot's room) under "Archived" until restored.
  const setRoomArchived = async (thread: Thread, archived: boolean) => {
    try {
      const updated: Thread = await postJson(`/threads/${thread.id}/${archived ? 'archive' : 'unarchive'}`);
      setThreads((prev) => prev.map((t) => (t.id === thread.id ? { ...t, archived_at: updated.archived_at ?? null } : t)));
      showOk(`${roomLabel(thread, agents)} ${archived ? 'archived' : 'restored'}.`);
    } catch (e) {
      showError(e instanceof Error ? e.message : 'That did not work.');
    }
  };
  const editOffice = async (office: Office, values: OfficeEdit) => {
    const saved = await postJson(
      `/api/offices/${office.id}`,
      {
        name: values.name,
        business_type: values.business_type,
        website: values.website,
        focus: values.focus,
        // The goal is saved from its own tab (where a new one asks the
        // Architect for milestones); Profile doesn't send it.
        about: values.about,
        language: values.language,
        daily_plan: values.daily_plan,
        // Sent only when changed: changing the cap restarts work it stopped.
        ...(values.monthly_cap !== (office.monthly_cap_credits ? String(office.monthly_cap_credits) : '')
          ? { monthly_cap_credits: values.monthly_cap ? Number(values.monthly_cap) : 0 }
          : {}),
        idempotency_key: newKey(),
      },
      'PATCH'
    );
    setOffices((prev) =>
      prev.map((o) =>
        o.id === office.id
          ? {
              ...o,
              name: saved.name,
              business_type: saved.business_type,
              website: saved.website,
              focus: saved.focus,
              goal: saved.goal,
              about: saved.about,
              language: saved.language ?? null,
              daily_plan: saved.daily_plan,
              monthly_cap_credits: saved.monthly_cap_credits ?? null,
              cap_reached:
                saved.monthly_cap_credits !== (o.monthly_cap_credits ?? null) ? false : o.cap_reached,
            }
          : o
      )
    );
    showOk(`${saved.name} saved.`);
  };
  const renameBot = async (agent: Agent, name: string) => {
    await postJson(`/settings/agents/${agent.id}/rename`, { name, idempotency_key: newKey() });
    setAgents((prev) => prev.map((a) => (a.id === agent.id ? { ...a, name } : a)));
  };
  const deleteBot = async (agent: Agent) => {
    const res = await postJson(`/agents/${agent.id}/delete`, { idempotency_key: newKey() });
    const gone: string[] = res?.rooms_deleted ?? [];
    if (activeThreadId && gone.includes(activeThreadId)) setActiveThreadId(null);
    await fetchInitialData();
    showOk(`${agent.name} deleted.`);
  };
  const deleteNote = async (note: Note) => {
    await postJson(`/notes/${note.id}/delete`);
    setNotes((prev) => prev.filter((n) => n.id !== note.id));
  };
  const setAppArchived = async (app: OfficeApp, archived: boolean) => {
    try {
      const updated: OfficeApp = await postJson(
        `/api/office/apps/${app.slug}/${archived ? 'archive' : 'unarchive'}${officeQs()}`,
        { idempotency_key: newKey() }
      );
      setApps((prev) => prev.map((a) => (a.id === app.id ? updated : a)));
      if (archived && activeAppSlug === app.slug) {
        const next = apps.find((a) => a.id !== app.id && !a.archived_at);
        setActiveAppSlug(next?.slug ?? null);
        if (next) fetchAppRecords(next.slug);
      }
      showOk(archived ? `${app.title} archived. Its bots stop filling it.` : `${app.title} restored.`);
    } catch (e) {
      showError(e instanceof Error ? e.message : 'That did not work.');
    }
  };
  const deleteApp = async (app: OfficeApp) => {
    await postJson(`/api/office/apps/${app.slug}/delete${officeQs()}`, { idempotency_key: newKey() });
    await loadApps();
    showOk(`${app.title} deleted.`);
  };
  const deleteRecord = async (record: OfficeRecord) => {
    await postJson(`/api/office/records/${record.id}/delete${officeQs()}`, { idempotency_key: newKey() });
    setRecords((prev) => {
      const next: Record<string, OfficeRecord[]> = {};
      for (const [slug, list] of Object.entries(prev)) next[slug] = list.filter((r) => r.id !== record.id);
      return next;
    });
  };
  // The office a bot's settings are about: the one you're in when the bot
  // works there, else the office of its first room.
  const officeOfBot = (agent: Agent | null): Office | null => {
    if (!agent) return null;
    const rooms = threads.filter((t) => t.agent_ids?.includes(agent.id));
    const here = officeOfThread(activeThreadId);
    if (here && rooms.some((t) => officeOfThread(t.id)?.id === here.id)) return here;
    return rooms.length > 0 ? officeOfThread(rooms[0].id) ?? null : null;
  };
  // A bot's settings, and a new bot, open in the Bots page (not a dialog).
  const openNewBot = (office?: Office) => {
    if (isGuest) {
      void ensureAccount().then(({ ok, office: first }) => {
        if (!ok || !first) return;
        setEditingBot(null);
        setNewBotOffice(first);
        handleTabChange('bots');
      });
      return;
    }
    const target = office ?? officeOfThread(activeThreadId) ?? offices.find((o) => o.primary) ?? null;
    if (!target) return;
    setEditingBot(null);
    setNewBotOffice(target);
    handleTabChange('bots');
  };
  const openBot = (agent: Agent | null) => {
    setNewBotOffice(null);
    setEditingBot(agent);
    if (agent) handleTabChange('bots');
  };
  const openBotChat = (agent: Agent) => {
    const room = threads.find(
      (t) => t.kind !== 'office' && !t.archived_at && t.agent_ids?.length === 1 && t.agent_ids[0] === agent.id
    );
    if (room) {
      setActiveThreadId(room.id);
      handleTabChange('chat');
    }
  };

  // Run / Stop: a stopped office's bots start no new work.
  const toggleRun = async (office: Office) => {
    const paused = !office.paused;
    try {
      await postJson(`/api/offices/${office.id}`, { paused }, 'PATCH');
      setOffices((prev) => prev.map((o) => (o.id === office.id ? { ...o, paused } : o)));
      showOk(paused ? `${office.name} stopped.` : `${office.name} is running.`);
    } catch (e) {
      showError(e instanceof Error ? e.message : 'That did not work.');
    }
  };

  // A bot's one-tap button: send its message as yours, open office setup,
  // or open a screen.
  const handleNoteAction = (action: NoteAction) => {
    if (action.kind === 'send' && action.message) {
      handleSendMessage(action.message).catch(() => undefined);
    } else if (action.kind === 'setup') {
      const office = officeOfThread(activeThreadId) ?? offices.find((o) => o.primary);
      openOfficeSetup(office ? { mode: 'setup', office } : { mode: 'new' });
    } else if ((action.kind === 'start_job' || action.kind === 'stop_job') && action.target) {
      // Start a recurring job a bot proposed, or stop one it set.
      const status = action.kind === 'start_job' ? 'active' : 'stopped';
      postJson(`/api/schedules/${action.target}`, { status, idempotency_key: `${action.target}:${status}:${Date.now()}` }, 'PATCH')
        .then(() => showOk(status === 'active' ? 'Started. It runs on schedule.' : 'Stopped.'))
        .catch((e) => showError(e instanceof Error ? e.message : 'That did not work.'));
    } else if (action.kind === 'keep_milestone' && action.target) {
      // Keep a milestone the Architect proposed.
      postJson(`/api/milestones/${action.target}`, { status: 'active', idempotency_key: `keep:${action.target}` }, 'PATCH')
        .then(() => showOk('Milestone kept.'))
        .catch((e) => showError(e instanceof Error ? e.message : 'That did not work.'));
    } else if (action.kind === 'doc_outdated' && action.target) {
      // "“Price list” is outdated" under a reply that cited it.
      postJson(`/api/documents/${action.target}/outdated`, { outdated: true, idempotency_key: `outdated:${action.target}` })
        .then(() => showOk('Marked outdated. Bots no longer answer from it; mark it current again in Documents.'))
        .catch((e) => showError(e instanceof Error ? e.message : 'That did not work.'));
    } else if (action.kind === 'allow_private' && action.target && activeThreadId) {
      // A bot in a chat the team reads asks to use the owner's own inbox
      // and calendar for this answer; only the owner can allow it.
      if (activeOfficeRole() !== 'owner') {
        showError(tr('Only the office’s owner can allow this.'));
        return;
      }
      postJson(`/threads/${activeThreadId}/allow-private`, { agent_id: action.target, idempotency_key: newKey() })
        .then(() => showOk(tr('Allowed for this answer. The bot answers again with them.')))
        .catch((e) => showError(e instanceof Error ? e.message : tr('That did not work. Please try again.')));
    } else if (action.kind === 'forget' && action.target) {
      // A bot's "Remembered: ..." Undo.
      postJson(`/api/memories/${action.target}/delete`)
        .then(() => showOk('Forgotten.'))
        .catch((e) => showError(e instanceof Error ? e.message : 'That did not work.'));
    } else if (action.kind === 'open' && action.target) {
      const tabs: Tab[] = ['chat', 'apps', 'approvals', 'bots', 'contacts'];
      const office = officeOfThread(activeThreadId) ?? offices.find((o) => o.primary);
      const botId = action.target.startsWith('bot:') ? action.target.slice(4) : null;
      if (action.target === 'office' && office) setDialog({ kind: 'editOffice', office });
      else if (action.target === 'goal' && office) setDialog({ kind: 'editOffice', office, tab: 'goal' });
      else if (action.target.startsWith('room:')) {
        // A room, e.g. "Open Phone calls" under a call's summary.
        const id = action.target.slice(5);
        if (threads.some((t) => t.id === id)) {
          selectRoom(id);
          handleTabChange('chat');
        }
      } else if ((action.target === 'documents' || action.target === 'memory') && office)
        setDialog({ kind: 'editOffice', office, tab: action.target });
      else if (botId) {
        const bot = agents.find((a) => a.id === botId);
        if (bot) openBot(bot);
      } else if (action.target === 'connections' || action.target === 'account') openSettings(action.target);
      else if ((tabs as string[]).includes(action.target)) handleTabChange(action.target as Tab);
    }
  };

  const activeThread = threads.find((t) => t.id === activeThreadId) || threads[0] || null;
  const activeOffice = activeThread ? officeOfThread(activeThread.id) : undefined;
  // Where a reply read aloud comes from, for the "who is speaking" bar.
  speakWhereRef.current = activeOffice?.name ?? '';
  const appsOffice = activeOffice ?? offices.find((o) => o.primary);
  const appsOfficeId = appsOffice?.id ?? null;
  // How its apps look, and what this person may do with them.
  const appLooks = appsOffice?.app_looks ?? null;
  const appsRole = appsOffice?.role ?? 'owner';
  const appCardProps = {
    officeId: isGuest ? null : appsOfficeId,
    looks: appLooks,
    canEdit: !isGuest && appsRole === 'owner',
    canImport: !isGuest && appsRole !== 'viewer',
    onLooksChanged: (looks: Record<string, { icon?: string; color?: string }>) =>
      setOffices((list) => list.map((o) => (o.id === appsOfficeId ? { ...o, app_looks: looks } : o))),
    onImported: (target: OfficeApp | 'contacts') => {
      if (target !== 'contacts') {
        fetchAppRecords(target.slug);
        void loadApps();
      }
    },
    onNotice: (kind: 'ok' | 'error', text: string) => (kind === 'ok' ? showOk(text) : showError(text)),
  };
  useEffect(() => {
    if (appsOfficeRef.current === appsOfficeId) return;
    appsOfficeRef.current = appsOfficeId;
    if (appsOfficeId) loadApps();
  }, [appsOfficeId, loadApps]);
  /** The Architect reviews the office's team in its group chat and
   *  proposes improvements, each waiting in Approvals. */
  const improveOffice = async (office: Office) => {
    try {
      const data = await postJson(`/api/offices/${office.id}/improve`, { idempotency_key: newKey() });
      if (data?.thread_id) selectRoom(data.thread_id);
      handleTabChange('chat');
      showOk(tr('The Architect is reviewing the team. Its proposals will wait for your OK in Approvals.'));
    } catch (err) {
      showError(err instanceof Error ? err.message : tr('That did not work. Please try again.'));
    }
  };

  const openOffice = (office: Office) => {
    const chat = threads.find((t) => t.workspace_id === office.id && t.kind === 'office');
    if (chat) {
      selectRoom(chat.id);
      handleTabChange('chat');
    }
  };
  const roomBots = (activeThread?.agent_ids ?? [])
    .map((id) => agents.find((a) => a.id === id))
    .filter((a): a is Agent => !!a)
    .map((agent) => ({ agent, model: botModelLabel(agent, localEngine) }));
  const pendingApprovalsCount = approvals.filter((a) => a.status === 'pending').length;
  // Full-width pages fill what the sidebar leaves.
  const wideSpan = sidebarRail ? 'md:col-span-11' : 'md:col-span-9';

  // One bot's settings (or a new bot), shown in the Bots page.
  const botDetail =
    editingBot || newBotOffice ? (
      <Suspense fallback={null}>
        <BotSettingsModal
          key={editingBot ? editingBot.id : `new-${newBotOffice?.id}`}
          inline
          bot={editingBot}
          createIn={editingBot ? null : newBotOffice}
          office={officeOfBot(editingBot) ?? newBotOffice}
          localMode={!!userProfile?.local_mode}
          localEngine={localEngine}
          onClose={() => openBot(null)}
          onSaved={(updated) => {
            setAgents((prev) => prev.map((a) => (a.id === updated.id ? { ...a, ...updated } : a)));
            setEditingBot((cur) => (cur && cur.id === updated.id ? { ...cur, ...updated } : cur));
            showOk(`${updated.name} saved.`);
            // The server works out which model now answers for it.
            fetchInitialData();
          }}
          onCreated={async (bot) => {
            // Stay on the new bot; its room is in the sidebar.
            setNewBotOffice(null);
            await fetchInitialData();
            setEditingBot(bot);
            showOk(`${bot.name} is ready in its own room.`);
          }}
        />
      </Suspense>
    ) : null;

  // What Airo waits for, in the message bar. When it asks for something to
  // type rather than tap (an email, what the business does), the bar is
  // focused so the answer can start right away.
  const deskAsks = showDesk && activeTab === 'chat' && !desk.waiting && desk.chips.length === 0 && desk.step !== 'setting_up';
  const deskPlaceholder =
    desk.step === 'person' || desk.step === 'bad_email'
      ? tr('Your email address…')
      : desk.step === 'business_other'
      ? tr('What your business does…')
      : desk.step === 'ask'
      ? tr('Ask {name} anything…', { name: desk.name })
      : tr('Tap a reply, or write your own…');

  const dockElement = (
    <BottomDock
      focusSignal={deskAsks ? desk.messages.length : 0}
      attachments={pendingFiles.map((f) => f.name)}
      onRemoveAttachment={(i) => setPendingFiles((prev) => prev.filter((_, n) => n !== i))}
      onPasteFiles={isGuest ? undefined : addFiles}
      onChangeTab={handleTabChange}
      onToggleSidebarMobile={() => setIsMobileSidebarOpen(!isMobileSidebarOpen)}
      pendingApprovalsCount={pendingApprovalsCount}
      onSendMessage={
        isOnboardOpen
          ? async (text: string) => {
              await setupSendRef.current?.(text);
            }
          : handleSendMessage
      }
      placeholder={
        isOnboardOpen
          ? tr('Answer the Architect…')
          : showDesk && activeTab === 'chat'
          ? deskPlaceholder
          : isGuest
          ? tr('What do you need help with?')
          : activeTab === 'chat' && activeOffice?.role === 'viewer'
          ? tr('You can view this office')
          : undefined
      }
      composerText={composerText}
      onComposerChange={(text) => setComposerText(text)}
      activeAgentPlan={activeAgentPlan}
      voiceSettings={voiceSettings}
      onVoiceError={showError}
      onOpenVoiceSettings={() => {
        openSettings('voice');
      }}
      officeName={isGuest ? undefined : activeOffice?.name}
      onOpenOfficeSection={
        isGuest || !activeOffice ? undefined : (tab) => setDialog({ kind: 'editOffice', office: activeOffice, tab })
      }
    />
  );

  const sidebarProps = {
    offices,
    threads,
    activeThreadId,
    isTrial,
    onOpenAiro:
      isGuest || isTrial
        ? () => {
            setAiroOpen(true);
            handleTabChange('chat');
          }
        : undefined,
    airoActive: activeTab === 'chat' && (isGuest || (isTrial && airoOpen)),
    pendingApprovalsCount,
    userProfile,
    activeTab,
    agentCount: agents.length,
    onNewBot: openNewBot,
    onNewRoom: (office: Office) => setDialog({ kind: 'newRoom', office }),
    onSetUpOffice: (office: Office) => openOfficeSetup({ mode: 'setup', office }),
    onRenameOffice: (office: Office) => setDialog({ kind: 'renameOffice', office }),
    onToggleDailyPlan: async (office: Office) => {
      const on = office.daily_plan === false;
      try {
        await postJson(`/api/offices/${office.id}`, { daily_plan: on }, 'PATCH');
        setOffices((prev) => prev.map((o) => (o.id === office.id ? { ...o, daily_plan: on } : o)));
        showOk(on ? `${office.name}: the Architect plans each morning.` : `${office.name}: daily plan off.`);
      } catch (e) {
        showError(e instanceof Error ? e.message : 'That did not work.');
      }
    },
    onDeleteOffice: (office: Office) => setDialog({ kind: 'deleteOffice', office }),
    onRenameRoom: (thread: Thread) => setDialog({ kind: 'renameRoom', thread }),
    onDeleteRoom: (thread: Thread) => setDialog({ kind: 'deleteRoom', thread }),
    onEditOffice: (office: Office, tab?: EditOfficeTab) => setDialog({ kind: 'editOffice', office, tab }),
    onImproveOffice: (office: Office) => void improveOffice(office),
    onArchiveRoom: (thread: Thread) => setRoomArchived(thread, true),
    onUnarchiveRoom: (thread: Thread) => setRoomArchived(thread, false),
    agents,
    onOpenBot: (agent: Agent) => openBot(agent),
    onRenameBot: (agent: Agent) => setDialog({ kind: 'renameBot', agent }),
    onDeleteBot: (agent: Agent) => setDialog({ kind: 'deleteBot', agent }),
  };

  const closeDrawerThen = (fn: () => void) => () => {
    setIsMobileSidebarOpen(false);
    fn();
  };

  // A record changed (by a bot, another tab, or an approval): the app that
  // shows it reloads; cards refresh themselves from the shared store.
  const onRecordEvent = (event: RecordEventMessage) => {
    if (event.kind === 'pending' || event.kind === 'updated') void refreshWork();
    if (event.kind === 'app') {
      loadApps();
    } else if (records[event.app_slug] || event.app_slug === activeAppSlug) {
      fetchAppRecords(event.app_slug);
    }
  };

  return (
    <RecordsProvider officeId={isGuest ? null : appsOfficeId} onRecordEvent={onRecordEvent}>
    <div
      className={`app-shell w-screen bg-transparent text-white flex flex-col overflow-hidden select-none p-3 md:p-4 box-border ${
        '!pt-0'
      }`}
    >
      {/* The bar across the top, the same in a browser, on a phone and in
          the desktop app (where it is also the window's title bar). */}
      <div className="-mx-3 md:-mx-4 mb-1">
        <TopBar
          onOpenMenu={openMobileNav}
          approvalsCount={isGuest ? 0 : pendingApprovalsCount}
          approvalsActive={activeTab === 'approvals'}
          onOpenApprovals={isGuest ? undefined : () => handleTabChange('approvals')}
          sidebarCollapsed={sidebarRail}
          onToggleSidebar={toggleSidebarRail}
          onNewOffice={() => openOfficeSetup({ mode: 'new' })}
          onOpenSearch={() => setIsSearchOpen(true)}
        />
      </div>
      {/* A guest account: what signing up keeps, one tap away. */}
      {isTrial && <GuestBanner until={userProfile?.guest_until} onCreate={() => openAuth('start')} />}

      {/* 1-Tap Mobile Push Notification Banner */}
      {showPushBanner && (
        <div className="mb-2 px-3.5 py-2 rounded-xl bg-white/[0.06] border border-white/10 backdrop-blur-md flex items-center justify-between gap-2 text-xs text-neutral-300 animate-fade-in flex-shrink-0">
          <div className="flex items-center gap-2 min-w-0">
            <Bell className="w-3.5 h-3.5 text-white flex-shrink-0" />
            <span className="truncate">{pushStatusMsg || tr('Get a notification when a bot needs you')}</span>
          </div>
          <div className="flex items-center gap-2 flex-shrink-0">
            {!pushStatusMsg && (
              <button
                onClick={handleEnablePush}
                className="px-2.5 py-0.5 rounded-full bg-white text-page font-semibold text-xs hover:bg-white/90 transition-all active:scale-95"
              >
                {tr('Turn on')}
              </button>
            )}
            <button
              onClick={dismissPushBanner}
              aria-label={tr('Dismiss')}
              className="text-neutral-400 hover:text-white p-0.5"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      )}

      {/* Main 3-Column Glass Layout */}
      <div
        className={`grid grid-cols-1 gap-3.5 h-full min-h-0 flex-1 overflow-hidden ${
          sidebarRail ? 'md:grid-cols-[68px_repeat(11,minmax(0,1fr))]' : 'md:grid-cols-12'
        }`}
      >
        {/* Left Column: Sidebar Panel (col-span-3, or a 68px rail of icons) */}
        <div className={`h-full min-h-0 hidden md:block overflow-hidden ${sidebarRail ? 'md:col-span-1' : 'md:col-span-3'}`}>
          <div className="glass-panel h-full min-h-0 overflow-hidden flex flex-col">
            <Sidebar
              {...sidebarProps}
              rail={sidebarRail}
              onSelectThread={selectRoom}
              onOpenOffice={openOffice}
              onNewOffice={() => openOfficeSetup({ mode: 'new' })}
              onOpenSearch={() => setIsSearchOpen(true)}
              onChangeTab={handleTabChange}
              onOpenSettings={() => {
                openSettings();
              }}
              onOpenAuth={openAuth}
            />
          </div>
        </div>

        {/* New office (or setting one up) happens here, like a chat with
            the Architect, instead of in a dialog. */}
        {isOnboardOpen && (
          <div className={`col-span-12 h-full min-h-0 overflow-hidden ${wideSpan}`}>
            <div className="glass-panel h-full min-h-0 overflow-hidden flex flex-col">
              <Suspense fallback={null}>
                <OnboardModal
                  prefill={onboardPrefill}
                  inline
                  isOpen
                  mode={onboardTarget.mode}
                  officeName={onboardTarget.office?.name}
                  onClose={() => setIsOnboardOpen(false)}
                  onComplete={handleOfficeSetup}
                  sendRef={setupSendRef}
                  bottomDock={dockElement}
                />
              </Suspense>
            </div>
          </div>
        )}

        {editingOffice && !isOnboardOpen && (
          <div className={`col-span-12 h-full min-h-0 overflow-hidden ${wideSpan}`}>
            <div className="glass-panel h-full min-h-0 overflow-hidden flex flex-col">
              <Suspense fallback={null}>
          <EditOfficeDialog
            officeId={editingOffice.office.id}
            agents={agents.filter((a) =>
              roomsOf(editingOffice.office, threads, offices).some((t) => t.agent_ids?.includes(a.id))
            )}
            startTab={editingOffice.tab}
            initial={{
              name: editingOffice.office.name,
              business_type: editingOffice.office.business_type ?? '',
              website: editingOffice.office.website ?? '',
              focus: editingOffice.office.focus ?? '',
              goal: editingOffice.office.goal ?? '',
              about: editingOffice.office.about ?? '',
              language: editingOffice.office.language ?? '',
              daily_plan: editingOffice.office.daily_plan !== false,
              monthly_cap: editingOffice.office.monthly_cap_credits ? String(editingOffice.office.monthly_cap_credits) : '',
            }}
            spend={
              userProfile?.local_mode
                ? null
                : { spent: editingOffice.office.month_spent_credits ?? 0, reached: !!editingOffice.office.cap_reached }
            }
            role={editingOffice.office.role}
            hideTeam={!!userProfile?.local_mode}
            onLeft={() => {
              showOk(tr('You left {office}.', { office: editingOffice.office.name }));
              setDialog(null);
              void fetchInitialData();
            }}
            onSubmit={(values) => editOffice(editingOffice.office, values)}
            onClose={() => setDialog(null)}
          />
              </Suspense>
            </div>
          </div>
        )}

        {/* Center / Main Column: the chat and the apps, which can trade places */}
        {!pageOpen && activeTab === 'chat' && (
          <ChatAppsSplit
            className={`col-span-12 ${wideSpan}`}
            chat={
              <>
                {showDesk ? (
                  <FrontDeskChat
                    desk={desk}
                    onAuth={openAuth}
                    bottomDock={dockElement}
                    typing={composerText.trim().length > 0}
                    isTrial={isTrial}
                    onSetup={setupFromChat}
                    onOpenApps={() => handleTabChange('apps')}
                  />
                ) : (
                <ChatStream
                  thread={activeThread}
                  officeName={activeThread?.kind === 'office' ? activeOffice?.name : undefined}
                  notes={notes}
                  notesLoadedFor={notesPage.threadId}
                  hasEarlier={notesPage.threadId === activeThreadId && notesPage.hasMore}
                  earlierCount={notesPage.earlier}
                  onLoadEarlier={loadEarlierNotes}
                  myUserId={userProfile?.id}
                  roomBots={roomBots}
                  onOpenBot={isGuest ? undefined : openBot}
                  onAction={isGuest ? undefined : handleNoteAction}
                  apps={apps}
                  onOpenRecord={(slug) => handleSelectApp(slug, true)}
                  onSend={isGuest ? undefined : handleSendMessage}
                  onDeleteNote={isGuest ? undefined : (note) => setDialog({ kind: 'deleteNote', note })}
                  onDropFiles={isGuest ? undefined : addFiles}
                  paused={!!activeOffice?.paused}
                  onToggleRun={isGuest || !activeOffice ? undefined : () => toggleRun(activeOffice)}
                  spend={
                    isGuest || userProfile?.local_mode || !activeOffice
                      ? null
                      : {
                          spent: activeOffice.month_spent_credits ?? 0,
                          cap: activeOffice.monthly_cap_credits ?? null,
                          reached:
                            !!activeOffice.cap_reached ||
                            (!!activeOffice.monthly_cap_credits &&
                              (activeOffice.month_spent_credits ?? 0) >= activeOffice.monthly_cap_credits),
                        }
                  }
                  onOpenSpend={() => activeOffice && setDialog({ kind: 'editOffice', office: activeOffice })}
                  onOpenTeam={() => handleTabChange('bots')}
                  isGuest={isGuest}
                  onOpenOnboard={openOnboard}
                  onOpenAuth={openAuth}
                  onUseExample={isGuest ? setComposerText : undefined}
                  bottomDock={dockElement}
                  creditLimit={isGuest || userProfile?.local_mode ? null : wallet?.limit_reached}
                  upgradeUrl={wallet?.upgrade_url}
                  onUseOwnKey={() => {
                    openSettings('account');
                  }}
                />
                )}
                            </>
            }
            apps={
              <>
                <AppsPanel
                  apps={apps.filter((a) => !a.archived_at)}
                  officeName={(activeOffice ?? offices.find((o) => o.primary))?.name}
                  records={records}
                  approvals={approvals}
                  onDecideApproval={handleDecideApproval}
                  onSelectApp={(slug) => handleSelectApp(slug)}
                  onOpenApp={(slug) => handleSelectApp(slug, true)}
                  activeAppSlug={activeAppSlug}
                  onMoveRecord={handleUpdateRecordStatus}
                  onCreateRecord={handleCreateRecord}
                  onAddApp={() => handleTabChange('apps')}
                  wallet={wallet}
                  localMode={!!userProfile?.local_mode}
                  guest={isGuest || isTrial}
                  onCreateAccount={() => openAuth('start')}
                  onOpenCloud={userProfile?.local_mode && !userProfile.cloud ? () => openSettings('account') : undefined}
                  onNavigateTab={handleTabChange}
                  {...appCardProps}
                  onArchiveApp={isGuest ? undefined : (app) => setAppArchived(app, true)}
                  onDeleteApp={isGuest ? undefined : (app) => setDialog({ kind: 'deleteApp', app })}
                  scheduleBots={
                    appsOffice
                      ? agents.filter((a) =>
                          roomsOf(appsOffice, threads, offices).some((t) => t.agent_ids?.includes(a.id))
                        )
                      : []
                  }
                />
              </>
            }
          />
        )}

        {/* Full-Width Tab Views (col-span-9 on desktop alongside sidebar) */}
        {!pageOpen && activeTab === 'apps' && (
          <div className={`col-span-12 h-full min-h-0 overflow-hidden ${wideSpan}`}>
            <div className="glass-panel h-full min-h-0 overflow-hidden flex flex-col">
              <Suspense fallback={null}>
                <AppsHub
                  apps={apps}
                  activeAppSlug={activeAppSlug}
                  onSelectApp={(slug) => handleSelectApp(slug)}
                  onOpenOnboard={openOnboard}
                  onInstallApp={handleInstallApp}
                  records={records}
                  onUpdateRecordStatus={handleUpdateRecordStatus}
                  onCreateRecord={handleCreateRecord}
                  designMode={designMode}
                  onToggleDesignMode={() => setDesignMode(!designMode)}
                  onInspectWidget={handleInspectWidget}
                  onResetMod={handleResetMod}
                  onArchiveApp={isGuest ? undefined : (app) => setAppArchived(app, true)}
                  onUnarchiveApp={isGuest ? undefined : (app) => setAppArchived(app, false)}
                  onDeleteApp={isGuest ? undefined : (app) => setDialog({ kind: 'deleteApp', app })}
                  onDeleteRecord={isGuest ? undefined : (record) => setDialog({ kind: 'deleteRecord', record })}
                  officeName={(activeOffice ?? offices.find((o) => o.primary))?.name}
                  bottomDock={dockElement}
                  onQuickAction={isGuest ? undefined : askTeam}
                  onConvertRecord={isGuest ? undefined : convertRecord}
                  pending={approvals
                    .filter((a) => a.status === 'pending' && a.app_slug)
                    .reduce<Record<string, number>>((acc, a) => {
                      acc[a.app_slug!] = (acc[a.app_slug!] ?? 0) + 1;
                      return acc;
                    }, {})}
                  showCards={appsHome}
                  onShowCards={() => {
                    setAppsHome(true);
                    if (window.location.pathname !== '/apps') window.history.pushState(null, '', '/apps');
                  }}
                  onOpenContacts={isGuest ? undefined : () => handleTabChange('contacts')}
                  {...appCardProps}
                />
              </Suspense>
            </div>
          </div>
        )}

        {!pageOpen && activeTab === 'approvals' && (
          <div className={`col-span-12 h-full min-h-0 overflow-hidden ${wideSpan}`}>
            <div className="glass-panel h-full min-h-0 overflow-hidden flex flex-col">
              <Suspense fallback={null}>
                {isGuest ? (
                  <GuestApprovals onAuth={openAuth} bottomDock={dockElement} onTry={() => openOfficeSetup({ mode: 'new' })} />
                ) : (
                <ApprovalsView
                  approvals={approvals}
                  onDecide={handleDecideApproval}
                  onOpenBots={() => handleTabChange('bots')}
                  bottomDock={dockElement}
                />
                )}
              </Suspense>
            </div>
          </div>
        )}

        {!pageOpen && activeTab === 'bots' && (
          <div className={`col-span-12 h-full min-h-0 overflow-hidden ${wideSpan}`}>
            <div className="glass-panel h-full min-h-0 overflow-hidden flex flex-col">
              <Suspense fallback={null}>
                {isGuest ? (
                  <GuestBots onAuth={openAuth} bottomDock={dockElement} onTry={() => openOfficeSetup({ mode: 'new' })} />
                ) : (
                <BotsView
                  agents={agents}
                  wallet={userProfile?.local_mode ? null : wallet}
                  isGuest={isGuest}
                  onOpenOnboard={openOnboard}
                  selectedId={editingBot?.id ?? null}
                  creatingIn={editingBot ? null : newBotOffice}
                  onSelect={openBot}
                  onNewBot={() => openNewBot()}
                  detail={botDetail}
                  officeNameOf={(a) => officeOfBot(a)?.name}
                  onOpenChat={openBotChat}
                  onRenameBot={(agent) => setDialog({ kind: 'renameBot', agent })}
                  onDeleteBot={(agent) => setDialog({ kind: 'deleteBot', agent })}
                  localEngine={localEngine}
                  webUsage={
                    wallet && (wallet.web_runs_limit ?? 0) > 0
                      ? { today: wallet.web_runs_today ?? 0, limit: wallet.web_runs_limit ?? 0 }
                      : null
                  }
                  bottomDock={dockElement}
                  onImprove={
                    isGuest || !appsOffice || appsOffice.role !== 'owner'
                      ? undefined
                      : () => void improveOffice(appsOffice)
                  }
                />
                )}
              </Suspense>
            </div>
          </div>
        )}

        {!pageOpen && activeTab === 'contacts' && (
          <div className={`col-span-12 h-full min-h-0 overflow-hidden ${wideSpan}`}>
            <div className="glass-panel h-full min-h-0 overflow-hidden flex flex-col">
              <Suspense fallback={null}>
                {isGuest ? (
                  <GuestContacts onAuth={openAuth} bottomDock={dockElement} onTry={() => startHere('contact')} />
                ) : (
                <ContactsView
                  onBack={() => handleTabChange('apps')}
                  startAdding={startForm === 'contact'}
                  office={activeOffice ?? offices.find((o) => o.primary) ?? null}
                  bottomDock={dockElement}
                />
                )}
              </Suspense>
            </div>
          </div>
        )}

        {!pageOpen && activeTab === 'settings' && (
          <div className={`col-span-12 h-full min-h-0 overflow-hidden ${wideSpan}`}>
            <div className="glass-panel h-full min-h-0 overflow-hidden flex flex-col">
              <Suspense fallback={null}>
                <SettingsView
                  section={settingsSection}
                  onChangeSection={openSettings}
                  userProfile={userProfile}
                  onRefreshProfile={async () => {
                    await fetchInitialData();
                  }}
                  theme={theme}
                  onThemeSaved={(t) => {
                    setTheme(t);
                    applyTheme(t);
                  }}
                  voiceSettings={voiceSettings}
                  onVoiceSettingsChange={setVoiceSettings}
                  offices={offices}
                  threads={threads}
                  initialOfficeId={(officeOfThread(activeThreadId) ?? offices.find((o) => o.primary))?.id}
                  isGuest={isGuest}
                  isTrial={isTrial}
                  onAuth={openAuth}
                  onRequireAuth={() => openAuth('start')}
                  onNotice={(kind, text) => (kind === 'ok' ? showOk(text) : showError(text))}
                  onOpenDevices={() => setIsConnectModalOpen(true)}
                  bottomDock={dockElement}
                />
              </Suspense>
            </div>
          </div>
        )}
      </div>

      {askAfterSignup && !isOnboardOpen && <SignupQuestion onDone={() => setAskAfterSignup(false)} />}

      {/* Action feedback toast */}
      {notice && (
        <div
          role="status"
          className={`fixed left-1/2 -translate-x-1/2 bottom-24 z-[60] max-w-[90vw] px-4 py-2.5 rounded-xl backdrop-blur-md border text-xs flex items-center gap-2 shadow-2xl animate-fade-in ${
            notice.kind === 'error'
              ? 'bg-red-950/80 border-red-500/30 text-red-200'
              : 'bg-emerald-950/80 border-emerald-500/30 text-emerald-200'
          }`}
        >
          {notice.kind === 'ok' ? (
            <Check className="w-3.5 h-3.5 flex-shrink-0" />
          ) : (
            <X className="w-3.5 h-3.5 flex-shrink-0" />
          )}
          <span>{notice.text}</span>
          <button onClick={() => setNotice(null)} aria-label="Dismiss" className="ml-1 opacity-70 hover:opacity-100">
            <X className="w-3 h-3" />
          </button>
        </div>
      )}

      {/* Mobile Drawer */}
      {isMobileSidebarOpen && (
        <div
          className="fixed inset-0 z-50 md:hidden bg-black/70 backdrop-blur-md p-3"
          onClick={(e) => {
            if (e.target === e.currentTarget) setIsMobileSidebarOpen(false);
          }}
        >
          {/* The same panel as the desktop sidebar, inset from the edges. */}
          <div className="w-[85%] max-w-xs h-full glass-panel overflow-hidden flex flex-col">
            <Sidebar
              {...sidebarProps}
              onOpenOffice={openOffice}
              onSelectThread={(id) => {
                selectRoom(id);
                setIsMobileSidebarOpen(false);
              }}
              onNewOffice={closeDrawerThen(() => openOfficeSetup({ mode: 'new' }))}
              onOpenSearch={closeDrawerThen(() => setIsSearchOpen(true))}
              onCloseMobile={() => setIsMobileSidebarOpen(false)}
              onChangeTab={(tab: Tab) => {
                handleTabChange(tab);
                setIsMobileSidebarOpen(false);
              }}
              onOpenSettings={closeDrawerThen(() => {
                openSettings();
              })}
              onOpenAuth={(intent) => closeDrawerThen(() => openAuth(intent))()}
            />
          </div>
        </div>
      )}

      {/* Connect Devices Modal (QR Phone Login & Local AI Bot) */}
      {isConnectModalOpen && (
        <Suspense fallback={null}>
          <ConnectModal
            isOpen={isConnectModalOpen}
            onClose={() => setIsConnectModalOpen(false)}
            localMode={!!userProfile?.local_mode}
          />
        </Suspense>
      )}

      {isSearchOpen && (
        <Suspense fallback={null}>
          <SearchPalette
            open={isSearchOpen}
            onClose={() => setIsSearchOpen(false)}
            offices={offices}
            threads={threads}
            agents={agents}
            apps={apps}
            localEngine={localEngine}
            officeOf={(t) => officeOfThread(t.id)}
            onOpenOffice={openOffice}
            onOpenRoom={(id) => {
              setActiveThreadId(id);
              handleTabChange('chat');
            }}
            onOpenBot={(a) => (isGuest ? setIsAuthModalOpen(true) : openBot(a))}
            onOpenApp={(slug) => handleSelectApp(slug, true)}
            onOpenTab={handleTabChange}
            onOpenSettings={openSettings}
            onOpenDevices={() => setIsConnectModalOpen(true)}
          />
        </Suspense>
      )}

      {dialog?.kind === 'renameOffice' && (
        <NameDialog
          title="Rename office"
          label="Office name"
          initial={dialog.office.name}
          submitLabel="Rename"
          onSubmit={(name) => renameOffice(dialog.office, name)}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog?.kind === 'deleteOffice' && (
        <ConfirmDialog
          title={`Delete ${dialog.office.name}?`}
          message={`Its ${dialog.office.room_count} ${
            dialog.office.room_count === 1 ? 'room is' : 'rooms are'
          } removed from your list. Bots stay in your other offices and on the Bots page.`}
          submitLabel="Delete office"
          onConfirm={() => deleteOffice(dialog.office)}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog?.kind === 'newRoom' && (
        <NewRoomDialog
          officeName={dialog.office.name}
          agents={agents}
          onSubmit={(title, ids) => createRoom(dialog.office, title, ids)}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog?.kind === 'renameRoom' && (
        <NameDialog
          title="Rename room"
          label="Room name"
          initial={roomName(dialog.thread.title)}
          submitLabel="Rename"
          onSubmit={(name) => renameRoom(dialog.thread, name)}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog?.kind === 'deleteRoom' && (
        <ConfirmDialog
          title={`Delete ${roomLabel(dialog.thread, agents)}?`}
          message="The room leaves your list and its bots stop answering there. Its messages are kept, not erased."
          submitLabel="Delete room"
          onConfirm={() => deleteRoom(dialog.thread)}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog?.kind === 'renameBot' && (
        <NameDialog
          title="Rename bot"
          label="Bot name"
          initial={dialog.agent.name}
          submitLabel="Rename"
          maxLength={64}
          onSubmit={(name) => renameBot(dialog.agent, name)}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog?.kind === 'deleteBot' && (
        <ConfirmDialog
          title={`Delete ${dialog.agent.name}?`}
          message="The bot stops working and leaves every office, and its own room goes with it. Rooms it shares with other bots stay. Messages are kept, not erased."
          submitLabel="Delete bot"
          onConfirm={() => deleteBot(dialog.agent)}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog?.kind === 'deleteNote' && (
        <ConfirmDialog
          title="Delete this message?"
          message="It disappears from this chat for you and its bots."
          submitLabel="Delete message"
          onConfirm={() => deleteNote(dialog.note)}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog?.kind === 'deleteApp' && (
        <ConfirmDialog
          title={`Delete ${dialog.app.title}?`}
          message="The app and its records leave this office and its bots stop filling it. To only hide it for now, archive it instead."
          submitLabel="Delete app"
          onConfirm={() => deleteApp(dialog.app)}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog?.kind === 'deleteRecord' && (
        <ConfirmDialog
          title="Delete this record?"
          message="It leaves the app for you and the office's bots."
          submitLabel="Delete record"
          onConfirm={() => deleteRecord(dialog.record)}
          onClose={() => setDialog(null)}
        />
      )}

      {/* Auth / Magic Link Modal */}
      <AuthModal
        isOpen={isAuthModalOpen}
        intent={authIntent}
        draft={guestDraft}
        keeps={isTrial}
        onClose={() => {
          setIsAuthModalOpen(false);
          setAuthIntent('start');
          if (window.location.pathname.startsWith('/signin')) {
            window.history.replaceState(null, '', '/');
          }
        }}
        onSuccess={async () => {
          setIsAuthModalOpen(false);
          if (window.location.pathname.startsWith('/signin')) {
            window.history.replaceState(null, '', '/');
          }
          await fetchInitialData();
        }}
      />


    </div>
    </RecordsProvider>
  );
};
