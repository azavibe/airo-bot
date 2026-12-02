import { recordTitle } from '../utils/format';
import React, { useState } from 'react';
import { ArrowLeft, ChevronRight, CheckCircle2, Zap, Maximize2, Plus, Cloud } from 'lucide-react';
import { Agent, OfficeApp, OfficeRecord, Approval, WorkspaceWallet } from '../types';
import type { Tab } from '../App';
import { formatCredits } from '../utils/format';
import { KanbanBoard } from './KanbanBoard';
import { AppCards, AppTarget } from './AppCards';
import { SchedulePanel } from './SchedulePanel';
import { AppIcon, AppLook, lookOf } from '../utils/appLook';
import { msg, useT } from '../i18n';

interface AppsPanelProps {
  /** On this computer: the person's own AI, no credits. */
  localMode?: boolean;
  /** No account yet (a visitor or a guest): no credits to show, so the
   *  footer is the way to an account instead. */
  guest?: boolean;
  onCreateAccount?: () => void;
  /** On the desktop, before it signs in to Airobot Cloud: the way there. */
  onOpenCloud?: () => void;
  /** The office whose apps these are. */
  officeName?: string;
  apps: OfficeApp[];
  records: Record<string, OfficeRecord[]>;
  approvals: Approval[];
  onDecideApproval: (id: string, decision: 'approved' | 'rejected') => Promise<boolean>;
  /** Expands an app here (loads its records). */
  onSelectApp: (slug: string) => void;
  /** Opens an app full size on the Apps screen. */
  onOpenApp: (slug: string) => void;
  activeAppSlug: string | null;
  onMoveRecord: (recordId: string, stage: string) => Promise<void>;
  onCreateRecord: (recordType: string, data: Record<string, any>, status?: string) => Promise<void>;
  onAddApp: () => void;
  wallet?: WorkspaceWallet | null;
  onNavigateTab: (tab: Tab) => void;
  /** The office the apps belong to, its app looks, and what the person may do. */
  officeId?: string | null;
  looks?: Record<string, AppLook> | null;
  canEdit?: boolean;
  canImport?: boolean;
  onLooksChanged?: (looks: Record<string, AppLook>) => void;
  onImported?: (target: AppTarget) => void;
  onNotice?: (kind: 'ok' | 'error', text: string) => void;
  onArchiveApp?: (app: OfficeApp) => void;
  onDeleteApp?: (app: OfficeApp) => void;
  /** The office's bots, for its Schedule tab. */
  scheduleBots?: Agent[];
}

const ApprovalCard: React.FC<{
  approval: Approval;
  onDecide: (id: string, decision: 'approved' | 'rejected') => Promise<boolean>;
}> = ({ approval, onDecide }) => {
  const [busy, setBusy] = useState(false);
  const t = useT();
  const decide = async (decision: 'approved' | 'rejected') => {
    setBusy(true);
    try {
      await onDecide(approval.id, decision);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="glass-card p-4 space-y-3 border-amber-500/20 bg-amber-500/[0.03]">
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-2">
          <div className="w-2 h-2 rounded-full bg-amber-400 animate-pulse" />
          <span className="text-[13px] font-medium text-amber-300">{t('Approval needed')}</span>
        </div>
        {approval.estimated_credits != null && (
          <span className="text-[11px] text-neutral-400 font-mono">
            {t('{n} credits', { n: approval.estimated_credits })}
          </span>
        )}
      </div>

      <div className="text-xs text-neutral-300 leading-relaxed font-medium">{approval.action_summary}</div>

      {approval.reason && (
        <div className="text-[11px] text-neutral-400 italic bg-white/[0.02] p-2 rounded-lg">"{approval.reason}"</div>
      )}

      {approval.can_decide === false ? (
        <p className="pt-1 text-[11px] text-neutral-500">{t('View only: a member or the owner of this office decides.')}</p>
      ) : (
      <div className="flex items-center gap-2 pt-1">
        <button
          onClick={() => decide('rejected')}
          disabled={busy}
          className="flex-1 py-1.5 text-xs rounded-xl bg-white/10 hover:bg-white/15 text-neutral-300 transition-colors disabled:opacity-50"
        >
          {t('Reject')}
        </button>
        <button
          onClick={() => decide('approved')}
          disabled={busy}
          className="flex-1 py-1.5 text-xs rounded-xl bg-accent text-accent-fg font-semibold hover:bg-accent/90 transition-colors shadow-glow-white disabled:opacity-50"
        >
          {t('Approve')}
        </button>
      </div>
      )}
    </div>
  );
};

export const AppsPanel: React.FC<AppsPanelProps> = ({
  apps,
  officeName,
  records,
  approvals,
  onDecideApproval,
  onSelectApp,
  onOpenApp,
  activeAppSlug,
  onMoveRecord,
  onCreateRecord,
  onAddApp,
  wallet,
  localMode = false,
  guest = false,
  onCreateAccount,
  onOpenCloud,
  onNavigateTab,
  officeId,
  looks,
  canEdit = false,
  canImport = false,
  onLooksChanged,
  onImported,
  onNotice,
  onArchiveApp,
  onDeleteApp,
  scheduleBots = [],
}) => {
  const [subTab, setSubTab] = useState<'Apps' | 'Approvals' | 'Schedule'>('Apps');
  const t = useT();
  // The app open here; none shows all the apps as cards.
  const [openSlug, setOpenSlug] = useState<string | null>(null);
  const pendingApprovals = approvals.filter((a) => a.status === 'pending');
  const shown = apps.filter((a) => !a.archived_at);
  const openApp = shown.find((a) => a.slug === openSlug && a.slug === activeAppSlug) ?? null;

  const preview = (app: OfficeApp) => {
    const view = app.ui_schema?.views?.[0];
    const rows = records[app.slug] || [];
    if (view?.type === 'kanban') {
      const columns = (view.columns || []).map((c: any) => (typeof c === 'string' ? c : c.label || c.key || 'Stage'));
      return (
        <KanbanBoard
          paged
          columns={columns.length > 0 ? columns : ['To do', 'Doing', 'Done']}
          records={rows.filter((r) => r.record_type === view.record_type)}
          recordType={view.record_type}
          onMove={onMoveRecord}
          onCreate={onCreateRecord}
        />
      );
    }
    if (rows.length === 0) {
      return <p className="text-[12px] text-neutral-500 px-1 py-3">{t('Nothing here yet. Bots add records as they work.')}</p>;
    }
    return (
      <ul className="max-h-[340px] overflow-y-auto no-scrollbar divide-y divide-white/[0.05]">
        {rows.slice(0, 50).map((r) => (
          <li key={r.id} className="flex items-center justify-between gap-2 py-2 px-1 text-[12.5px]">
            <span className="text-neutral-200 truncate">
              {recordTitle(r.data)}
            </span>
            <span className="text-[11px] text-neutral-500 flex-shrink-0">{r.status}</span>
          </li>
        ))}
      </ul>
    );
  };

  return (
    <div className="w-full h-full flex flex-col select-none overflow-hidden">
      {/* Tabs, level with the other panels' headers */}
      <div className="px-4 flex-shrink-0 border-b border-white/[0.08]">
        <div className="panel-header gap-5 text-[14px]" role="tablist">
          {(
            [msg('Apps'), msg('Approvals'), ...(officeId ? [msg('Schedule')] : [])] as ('Apps' | 'Approvals' | 'Schedule')[]
          ).map((tab) => (
            <button
              key={tab}
              role="tab"
              aria-selected={subTab === tab}
              onClick={() => setSubTab(tab)}
              className={`h-full font-semibold transition-colors relative ${
                subTab === tab ? 'text-white' : 'text-neutral-500 hover:text-neutral-200'
              }`}
            >
              {t(tab)}
              {tab === 'Approvals' && pendingApprovals.length > 0 && (
                <span className="ml-1.5 inline-flex min-w-[18px] h-[18px] px-1 items-center justify-center rounded-full bg-accent text-accent-fg text-[10.5px] font-semibold align-middle">
                  {pendingApprovals.length > 99 ? '99+' : pendingApprovals.length}
                </span>
              )}
              {subTab === tab && <span className="absolute bottom-0 left-0 right-0 h-[2px] bg-accent rounded-full" />}
            </button>
          ))}
        </div>
      </div>

      <div className="flex-1 min-h-0 overflow-y-auto no-scrollbar p-4 pb-6 space-y-3">
        {subTab === 'Approvals' &&
          (pendingApprovals.length === 0 ? (
            <div className="glass-card p-6 flex flex-col items-center justify-center text-center space-y-2">
              <CheckCircle2 className="w-6 h-6 text-emerald-400" />
              <div className="text-xs font-semibold text-white">{t('All clear')}</div>
              <p className="text-[11px] text-neutral-400 max-w-xs">
                {t('Nothing is waiting for you. Bots ask here before risky or costly actions.')}
              </p>
            </div>
          ) : (
            pendingApprovals.map((appr) => <ApprovalCard key={appr.id} approval={appr} onDecide={onDecideApproval} />)
          ))}

        {subTab === 'Schedule' && officeId && (
          <SchedulePanel officeId={officeId} bots={scheduleBots} canEdit={canEdit} onNotice={onNotice} />
        )}

        {subTab === 'Apps' && (
          <>
            {pendingApprovals.length > 0 && (
              <button
                onClick={() => setSubTab('Approvals')}
                className="w-full flex items-center justify-between px-3.5 py-2.5 rounded-xl border border-amber-500/25 bg-amber-500/[0.06] text-[12.5px] text-amber-200 hover:bg-amber-500/10 transition-colors"
              >
                <span>
                  {pendingApprovals.length === 1
                    ? t('1 approval is waiting for you')
                    : t('{n} approvals are waiting for you', { n: pendingApprovals.length })}
                </span>
                <ChevronRight className="w-4 h-4" />
              </button>
            )}

            {openApp ? (
              <div className="space-y-3">
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => setOpenSlug(null)}
                    title={t('All apps')}
                    aria-label={t('All apps')}
                    className="w-8 h-8 rounded-lg flex items-center justify-center text-neutral-400 hover:text-white hover:bg-white/10 transition-colors"
                  >
                    <ArrowLeft className="w-4 h-4" />
                  </button>
                  <AppIcon look={lookOf(openApp, looks)} size={26} />
                  <span className="flex-1 min-w-0 text-[14px] font-semibold text-white truncate">{openApp.title}</span>
                  <button
                    onClick={() => onOpenApp(openApp.slug)}
                    title={t('Open full size')}
                    aria-label={t('Open {app} full size', { app: openApp.title })}
                    className="w-8 h-8 rounded-lg flex items-center justify-center text-neutral-500 hover:text-white hover:bg-white/10 transition-colors"
                  >
                    <Maximize2 className="w-3.5 h-3.5" />
                  </button>
                </div>
                {preview(openApp)}
              </div>
            ) : shown.length === 0 ? (
              <div className="glass-card p-5 text-center space-y-3">
                <p className="text-[12.5px] text-neutral-400">
                  {officeName ? t('{office} has no apps yet.', { office: officeName }) : t('No apps yet.')}{' '}
                  {t('Apps hold your leads, invoices and bookings, and bots work in them.')}
                </p>
                <button
                  onClick={onAddApp}
                  className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-full bg-accent text-accent-fg text-xs font-semibold hover:bg-accent/90"
                >
                  <Plus className="w-3.5 h-3.5 stroke-[2.5]" /> {t('Add an app')}
                </button>
              </div>
            ) : (
              <AppCards
                compact
                apps={shown}
                looks={looks}
                counts={Object.fromEntries(
                  shown.map((a) => [a.slug, records[a.slug]?.length ?? a.record_count])
                )}
                showContacts={!!officeId && canEdit}
                officeId={officeId}
                canEdit={canEdit}
                canImport={canImport}
                onLooksChanged={onLooksChanged}
                onImported={onImported}
                onNotice={onNotice}
                onArchive={onArchiveApp}
                onDelete={onDeleteApp}
                onOpen={(target) => {
                  if (target === 'contacts') {
                    onNavigateTab('contacts');
                    return;
                  }
                  setOpenSlug(target.slug);
                  onSelectApp(target.slug);
                }}
              />
            )}
          </>
        )}
      </div>

      {/* Footer, level with the dock and sidebar profile row: the credit
          balance. On this computer there are no credits; until it signs in
          to Airobot Cloud, the footer is the way there. */}
      {localMode && onOpenCloud && (
        <div className="panel-footer w-full px-5 justify-between gap-3">
          <div className="flex items-center gap-2 min-w-0">
            <Cloud className="w-3.5 h-3.5 text-sky-300 flex-shrink-0" aria-hidden="true" />
            <div className="min-w-0">
              <div className="text-[12px] font-semibold text-white truncate">{t('Your office, everywhere you are')}</div>
              <div className="text-[10px] text-neutral-400 truncate">{t('Phone, web, and bots that keep working.')}</div>
            </div>
          </div>
          <button
            type="button"
            onClick={onOpenCloud}
            className="px-3 py-1.5 rounded-full bg-accent text-accent-fg text-[11px] font-semibold hover:bg-accent/90 transition-colors flex-shrink-0"
          >
            {t('Airobot Cloud')}
          </button>
        </div>
      )}
      {!localMode && guest && (
        <div className="panel-footer w-full px-5 justify-between gap-3">
          <div className="flex items-center gap-2 min-w-0">
            <Zap className="w-3.5 h-3.5 text-amber-400 flex-shrink-0" aria-hidden="true" />
            <div className="min-w-0">
              <div className="text-[12px] font-semibold text-white truncate">{t('Bots work with an account')}</div>
              <div className="text-[10px] text-neutral-400 truncate">{t('Starting credits are included.')}</div>
            </div>
          </div>
          <button
            type="button"
            onClick={onCreateAccount}
            className="px-3 py-1.5 rounded-full bg-accent text-accent-fg text-[11px] font-semibold hover:bg-accent/90 transition-colors flex-shrink-0"
          >
            {t('Create your account')}
          </button>
        </div>
      )}
      {!localMode && !guest && (
      <button
        onClick={() => onNavigateTab('bots')}
        title={t('Open Bots for credit details')}
        className="panel-footer w-full text-left px-5 justify-between hover:bg-white/[0.03] transition-colors"
      >
        <div className="flex items-center gap-2">
          <Zap className="w-3.5 h-3.5 text-amber-400 flex-shrink-0" />
          <div>
            <div className="text-[12px] font-semibold text-white">
              {wallet?.unlimited ? t('Unlimited credits') : t('{n} credits', { n: formatCredits(wallet?.credit_balance) })}
            </div>
            <div className="text-[10px] text-neutral-400">
              {wallet?.unlimited
                ? t('{used} used today', { used: formatCredits(wallet.credits_burned_today) })
                : wallet
                ? t('{used} of {max} used today', {
                    used: formatCredits(wallet.credits_burned_today),
                    max: formatCredits(wallet.max_daily_credit_burn),
                  })
                : t('Sign in to see your balance')}
            </div>
          </div>
        </div>
        {/* TODO(air): the wallet's raw plan_tier (e.g. "smb_pro_399") is an
            internal id, and every wallet gets one, even on self-hosted servers
            where no plan was bought. Hidden for now; the tradeoff is that
            people on a paid plan do not see it here. Show a friendly name
            (e.g. "Pro") once the server can say whether a plan was bought. */}
      </button>
      )}
    </div>
  );
};
