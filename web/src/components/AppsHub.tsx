import React, { useState } from 'react';
import { OfficeApp, OfficeRecord } from '../types';
import { ServerDrivenAppRenderer } from './ServerDrivenAppRenderer';
import { RowMenuItem } from './RowMenu';
import { useNarrow } from '../utils/useMedia';
import { HeaderButton, PageHeader } from './PageHeader';
import { AppCards, AppTarget } from './AppCards';
import { AppIcon, AppLook, lookOf } from '../utils/appLook';
import {
  Layers,
  Video,
  Receipt,
  Kanban,
  Plus,
  ShieldCheck,
  ArrowLeft,
} from 'lucide-react';

interface AppsHubProps {
  apps: OfficeApp[];
  activeAppSlug: string | null;
  onSelectApp: (slug: string) => void;
  onOpenOnboard: () => void;
  /** Adds one ready-made app to this office (no setup, no renaming). */
  onInstallApp: (kind: 'crm' | 'social' | 'finance') => Promise<void>;
  records: Record<string, OfficeRecord[]>;
  onUpdateRecordStatus: (recordId: string, newStatus: string) => Promise<void>;
  onCreateRecord: (recordType: string, data: Record<string, any>, status?: string) => Promise<void>;
  designMode?: boolean;
  onToggleDesignMode?: () => void;
  onInspectWidget?: (slug: string, viewId: string) => void;
  onResetMod?: (slug: string) => Promise<void>;
  /** An app's quick action: a job for the office's team, sent to its chat. */
  onQuickAction?: (message: string) => void;
  /** Converts a record into another app's (a quote into an invoice). */
  onConvertRecord?: (record: OfficeRecord, toApp: string) => void;
  /** Hides an app from the office and its bots until it is restored. */
  onArchiveApp?: (app: OfficeApp) => void;
  onUnarchiveApp?: (app: OfficeApp) => void;
  /** Deletes an app and its records (after the person confirms). */
  onDeleteApp?: (app: OfficeApp) => void;
  onDeleteRecord?: (record: OfficeRecord) => void;
  /** The office these apps belong to. */
  officeName?: string;
  bottomDock?: React.ReactNode;
  /** Show the apps as cards (the page's start) rather than one app. */
  showCards?: boolean;
  onShowCards?: () => void;
  onOpenContacts?: () => void;
  officeId?: string | null;
  looks?: Record<string, AppLook> | null;
  canEdit?: boolean;
  canImport?: boolean;
  onLooksChanged?: (looks: Record<string, AppLook>) => void;
  onImported?: (target: AppTarget) => void;
  onNotice?: (kind: 'ok' | 'error', text: string) => void;
  /** Approvals waiting on each app, by slug. */
  pending?: Record<string, number>;
}

export const AppsHub: React.FC<AppsHubProps> = ({
  apps: allApps,
  activeAppSlug,
  onSelectApp,
  onOpenOnboard,
  onInstallApp,
  records,
  onUpdateRecordStatus,
  onCreateRecord,
  designMode = false,
  onToggleDesignMode,
  onInspectWidget,
  onResetMod,
  onArchiveApp,
  onUnarchiveApp,
  onDeleteApp,
  onDeleteRecord,
  officeName,
  bottomDock,
  onQuickAction,
  onConvertRecord,
  showCards = false,
  onShowCards,
  onOpenContacts,
  officeId,
  looks,
  canEdit = false,
  canImport = false,
  onLooksChanged,
  onImported,
  onNotice,
  pending,
}) => {
  const [provisioning, setProvisioning] = useState<string | null>(null);
  const narrow = useNarrow();
  const archivedApps = allApps.filter((a) => !!a.archived_at);
  const apps = allApps.filter((a) => !a.archived_at);

  const activeApp = apps.find((a) => a.slug === activeAppSlug) || apps[0] || null;
  // Archived apps wait here until they are restored.
  const archivedList = archivedApps.length > 0 && (
    <div className="space-y-1">
      <div className="px-3 pt-2 pb-1 text-[11px] uppercase tracking-wide text-neutral-500">Archived</div>
      {archivedApps.map((app) => (
        <div key={app.id} className="flex items-center gap-2 px-3 py-1.5 text-[13px] text-neutral-400">
          <span className="flex-1 truncate">{app.title}</span>
          {onUnarchiveApp && (
            <button
              type="button"
              onClick={() => onUnarchiveApp(app)}
              className="text-[12px] text-neutral-300 hover:text-white"
            >
              Restore
            </button>
          )}
          {onDeleteApp && (
            <button
              type="button"
              onClick={() => onDeleteApp(app)}
              className="text-[12px] text-red-300 hover:text-red-200"
            >
              Delete
            </button>
          )}
        </div>
      ))}
    </div>
  );

  const handleLaunch = async (type: string, kind: 'crm' | 'social' | 'finance') => {
    setProvisioning(type);
    try {
      await onInstallApp(kind);
    } finally {
      setProvisioning(null);
    }
  };

  // If no apps are installed, show the high-end Zero-SaaS Apps Catalog
  if (apps.length === 0) {
    return (
      <div className="w-full h-full flex flex-col justify-between overflow-hidden select-none">
        <PageHeader
          title="Apps"
          description="Pick a ready-made app to replace a paid tool, or set up your whole office at once."
          actions={<HeaderButton primary icon={<Layers className="w-3.5 h-3.5" />} label="Set up office" onClick={onOpenOnboard} />}
        />

        {/* Scrollable Catalog Body */}
        <div className="flex-1 min-h-0 overflow-y-auto p-4 sm:p-6 space-y-6">
          {archivedList && <div className="glass-card py-1 border-white/10">{archivedList}</div>}
          <div className="text-xs text-neutral-400 bg-white/[0.03] border border-white/5 rounded-2xl p-4 flex items-center justify-between">
            <div className="flex items-center gap-2.5">
              <ShieldCheck className="w-4 h-4 text-emerald-400 flex-shrink-0" />
              <span>Your data stays in your own workspace database. Bots work on it in the background.</span>
            </div>
          </div>

          {/* 3 Pre-Packaged App Blueprints */}
          <div className="grid grid-cols-1 md:grid-cols-3 gap-5">
            {/* Blueprint 1: CRM & Pipeline */}
            <div className="glass-card p-5 space-y-4 border-white/10 hover:border-white/25 transition-all flex flex-col justify-between group">
              <div className="space-y-3">
                <div className="w-10 h-10 rounded-xl bg-blue-500/10 border border-blue-500/20 flex items-center justify-center text-blue-400">
                  <Kanban className="w-5 h-5" />
                </div>
                <div>
                  <h3 className="text-[15px] font-semibold text-white">Lead Pipeline & CRM</h3>
                  <div className="text-[11px] text-neutral-400 mt-0.5">Replaces HubSpot & GoHighLevel ($500/mo)</div>
                </div>
                <p className="text-xs text-neutral-300 leading-relaxed">
                  Interactive Kanban board and lead table with automated phone lead scoring, deal values, and stage transitions.
                </p>
                <div className="flex flex-wrap gap-1.5 pt-1">
                  <span className="text-[10px] font-mono text-neutral-400 bg-white/5 px-2 py-0.5 rounded-md">Kanban</span>
                  <span className="text-[10px] font-mono text-neutral-400 bg-white/5 px-2 py-0.5 rounded-md">Datatable</span>
                  <span className="text-[10px] font-mono text-neutral-400 bg-white/5 px-2 py-0.5 rounded-md">Lead Scout Bot</span>
                </div>
              </div>

              <button
                onClick={() =>
                  handleLaunch('Lead Generation & CRM', 'crm')
                }
                disabled={provisioning !== null}
                className="w-full py-2.5 px-4 rounded-xl text-xs font-semibold bg-accent text-accent-fg hover:bg-accent/90 transition-all flex items-center justify-center gap-1.5 shadow-glow-white disabled:opacity-50"
              >
                {provisioning === 'Lead Generation & CRM' ? (
                  <span className="animate-pulse">Setting up…</span>
                ) : (
                  <>
                    <Plus className="w-3.5 h-3.5" /> Launch CRM App
                  </>
                )}
              </button>
            </div>

            {/* Blueprint 2: Video Production Queue */}
            <div className="glass-card p-5 space-y-4 border-white/10 hover:border-white/25 transition-all flex flex-col justify-between group">
              <div className="space-y-3">
                <div className="w-10 h-10 rounded-xl bg-purple-500/10 border border-purple-500/20 flex items-center justify-center text-purple-400">
                  <Video className="w-5 h-5" />
                </div>
                <div>
                  <h3 className="text-[15px] font-semibold text-white">Video Production Queue</h3>
                  <div className="text-[11px] text-neutral-400 mt-0.5">Replaces Frame.io & Buffer ($320/mo)</div>
                </div>
                <p className="text-xs text-neutral-300 leading-relaxed">
                  Raw clip ingestion, automated Wan 3.0 AI hook generation, multi-platform preview, and scheduled posting.
                </p>
                <div className="flex flex-wrap gap-1.5 pt-1">
                  <span className="text-[10px] font-mono text-neutral-400 bg-white/5 px-2 py-0.5 rounded-md">Video Gallery</span>
                  <span className="text-[10px] font-mono text-neutral-400 bg-white/5 px-2 py-0.5 rounded-md">Wan 3.0 Hooks</span>
                  <span className="text-[10px] font-mono text-neutral-400 bg-white/5 px-2 py-0.5 rounded-md">Scheduler</span>
                </div>
              </div>

              <button
                onClick={() =>
                  handleLaunch('Video & Media Production', 'social')
                }
                disabled={provisioning !== null}
                className="w-full py-2.5 px-4 rounded-xl text-xs font-semibold bg-accent text-accent-fg hover:bg-accent/90 transition-all flex items-center justify-center gap-1.5 shadow-glow-white disabled:opacity-50"
              >
                {provisioning === 'Video & Media Production' ? (
                  <span className="animate-pulse">Setting up…</span>
                ) : (
                  <>
                    <Plus className="w-3.5 h-3.5" /> Launch Video App
                  </>
                )}
              </button>
            </div>

            {/* Blueprint 3: Invoicing & Billing Engine */}
            <div className="glass-card p-5 space-y-4 border-white/10 hover:border-white/25 transition-all flex flex-col justify-between group">
              <div className="space-y-3">
                <div className="w-10 h-10 rounded-xl bg-emerald-500/10 border border-emerald-500/20 flex items-center justify-center text-emerald-400">
                  <Receipt className="w-5 h-5" />
                </div>
                <div>
                  <h3 className="text-[15px] font-semibold text-white">Finance & Invoicing Engine</h3>
                  <div className="text-[11px] text-neutral-400 mt-0.5">Replaces QuickBooks & Stripe Billing ($200/mo)</div>
                </div>
                <p className="text-xs text-neutral-300 leading-relaxed">
                  Automated proposals, customer quote-to-invoice conversion, and daily compute credit burn metering.
                </p>
                <div className="flex flex-wrap gap-1.5 pt-1">
                  <span className="text-[10px] font-mono text-neutral-400 bg-white/5 px-2 py-0.5 rounded-md">Invoices</span>
                  <span className="text-[10px] font-mono text-neutral-400 bg-white/5 px-2 py-0.5 rounded-md">Credit Ledger</span>
                  <span className="text-[10px] font-mono text-neutral-400 bg-white/5 px-2 py-0.5 rounded-md">Auto-Quotes</span>
                </div>
              </div>

              <button
                onClick={() =>
                  handleLaunch('Finance & Invoicing', 'finance')
                }
                disabled={provisioning !== null}
                className="w-full py-2.5 px-4 rounded-xl text-xs font-semibold bg-accent text-accent-fg hover:bg-accent/90 transition-all flex items-center justify-center gap-1.5 shadow-glow-white disabled:opacity-50"
              >
                {provisioning === 'Finance & Invoicing' ? (
                  <span className="animate-pulse">Setting up…</span>
                ) : (
                  <>
                    <Plus className="w-3.5 h-3.5" /> Launch Invoicing App
                  </>
                )}
              </button>
            </div>
          </div>
        </div>

        {/* Pinned Bottom Dock Footer */}
        {bottomDock && (
          <div className="panel-footer !h-auto min-h-[66px] px-3 py-2.5 justify-center">
            {bottomDock}
          </div>
        )}
      </div>
    );
  }

  // The apps as cards: the page's start, and where "back" goes.
  if (showCards || !activeApp) {
    return (
      <div className="w-full h-full flex flex-col justify-between overflow-hidden select-none">
        <PageHeader
          title="Apps"
          meta={officeName}
          description="Where your office keeps its work. Bots fill them; open one to see it."
          actions={<HeaderButton primary icon={<Plus className="w-3.5 h-3.5" />} label="Add app" onClick={onOpenOnboard} />}
        />
        <div className="flex-1 min-h-0 overflow-y-auto p-4 sm:p-6 space-y-5">
          <AppCards
            apps={apps}
            looks={looks}
            counts={Object.fromEntries(apps.map((a) => [a.slug, records[a.slug]?.length ?? a.record_count]))}
            pending={pending}
            showContacts={!!onOpenContacts}
            officeId={officeId}
            canEdit={canEdit}
            canImport={canImport}
            onLooksChanged={onLooksChanged}
            onImported={onImported}
            onNotice={onNotice}
            onArchive={onArchiveApp}
            onDelete={onDeleteApp}
            onAdd={onOpenOnboard}
            onOpen={(target) => (target === 'contacts' ? onOpenContacts?.() : onSelectApp(target.slug))}
          />
          {archivedList && <div className="glass-card py-1 border-white/10 max-w-md">{archivedList}</div>}
        </div>
        {bottomDock && <div className="panel-footer !h-auto min-h-[66px] px-3 py-2.5 justify-center">{bottomDock}</div>}
      </div>
    );
  }

  // One app: back to the cards, its name, then Design and Add.
  const picker = (
    <div className="flex items-center gap-2 min-w-0">
      <button
        type="button"
        onClick={onShowCards}
        title="All apps"
        aria-label="All apps"
        className="w-8 h-8 -ml-1 flex-shrink-0 rounded-lg flex items-center justify-center text-neutral-400 hover:text-white hover:bg-white/10 transition-colors"
      >
        <ArrowLeft className="w-4 h-4" />
      </button>
      <AppIcon look={lookOf(activeApp, looks)} size={narrow ? 28 : 32} />
      <span className="min-w-0">
        <span className="block text-base sm:text-xl font-bold text-white tracking-tight truncate leading-tight">{activeApp.title}</span>
        {officeName && <span className="block text-[11px] sm:text-xs text-neutral-400 mt-0.5 truncate">{officeName}</span>}
      </span>
    </div>
  );

  const actions = (
    <>
      {onToggleDesignMode && (
        <button
          onClick={onToggleDesignMode}
          aria-pressed={designMode}
          className={`px-3 py-1.5 rounded-full text-xs font-medium border transition-colors ${
            designMode
              ? 'bg-amber-400 text-[#000] border-amber-400 font-semibold'
              : 'bg-white/5 text-neutral-300 border-white/10 hover:bg-white/10 hover:text-white'
          }`}
          title={designMode ? 'Leave design mode' : 'Design mode: click any part of the app to ask a bot to change it'}
        >
          {designMode ? 'Done designing' : 'Design'}
        </button>
      )}
      <button
        onClick={onOpenOnboard}
        className="flex items-center gap-1.5 px-3 py-1.5 rounded-full text-xs font-medium bg-white/5 text-neutral-300 border border-white/10 hover:bg-white/10 hover:text-white transition-colors"
        title="Add apps to this office"
      >
        <Plus className="w-3.5 h-3.5" /> Add app
      </button>
    </>
  );
  // The header's "⋯": on phones Design and Add app too (no room for them).
  const menuLead: RowMenuItem[] = narrow
    ? [
        ...(onToggleDesignMode
          ? [{ label: designMode ? 'Done designing' : 'Design', onSelect: onToggleDesignMode }]
          : []),
        { label: 'Add app', onSelect: onOpenOnboard },
      ]
    : [];
  const menuItems: RowMenuItem[] = activeApp
    ? [
        ...(onArchiveApp ? [{ label: 'Archive app', onSelect: () => onArchiveApp(activeApp) }] : []),
        ...(onDeleteApp ? [{ label: 'Delete app', danger: true, onSelect: () => onDeleteApp(activeApp) }] : []),
      ]
    : [];

  return (
    <div className="w-full h-full flex flex-col justify-between overflow-hidden select-none">
      <div className="flex-1 min-h-0 overflow-hidden flex flex-col">
        {activeApp && (
          <ServerDrivenAppRenderer
            key={activeApp.slug}
            schema={activeApp.ui_schema}
            lastValidSchema={activeApp.last_valid_schema}
            records={records[activeApp.slug] || []}
            onUpdateRecordStatus={onUpdateRecordStatus}
            onCreateRecord={onCreateRecord}
            onDeleteRecord={onDeleteRecord}
            appTitle={activeApp.title}
            appSlug={activeApp.slug}
            designMode={designMode}
            onInspectWidget={onInspectWidget}
            onResetMod={onResetMod}
            bottomDock={bottomDock}
            headerLeft={picker}
            headerActions={actions}
            menuLead={menuLead}
            menuItems={menuItems}
            onQuickAction={onQuickAction}
            onConvertRecord={onConvertRecord}
          />
        )}
      </div>
    </div>
  );
};
