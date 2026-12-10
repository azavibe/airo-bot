import React, { useRef, useState } from 'react';
import { Plus } from 'lucide-react';
import { OfficeApp } from '../types';
import { RowMenu, RowMenuItem, useContextMenu } from './RowMenu';
import { Shell, inputClass, useAction } from './Dialogs';
import { APP_COLORS, APP_ICONS, AppIcon, AppLook, isEmoji, lookOf } from '../utils/appLook';
import { useT } from '../i18n';
import { useNarrow } from '../utils/useMedia';

// An office's apps as cards: each app's icon on its colour, its name and
// how many records it holds. A card opens its app; its "⋯" (or a
// right-click) changes the icon, and exports or imports a CSV file. The
// office's contacts are one of the cards.

/** Largest CSV file one import takes (the server reads 1 MB requests). */
const MAX_CSV_BYTES = 900_000;

export type AppTarget = OfficeApp | 'contacts';

const slugOf = (target: AppTarget) => (target === 'contacts' ? 'contacts' : target.slug);

/** One request; throws the server's short message on failure. */
const post = async (url: string, body: Record<string, unknown>) => {
  let res: Response;
  try {
    res = await fetch(url, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
      body: JSON.stringify(body),
    });
  } catch {
    throw new Error('Could not reach Airobot. Check your connection and try again.');
  }
  const data = await res.json().catch(() => null);
  if (!res.ok) throw new Error(data?.error || 'That did not work. Please try again.');
  return data;
};

/** Picks an app's icon (or an emoji) and colour. */
export const AppLookDialog: React.FC<{
  name: string;
  look: Required<AppLook>;
  onSave: (look: AppLook) => Promise<void>;
  onClose: () => void;
}> = ({ name, look, onSave, onClose }) => {
  const t = useT();
  const [icon, setIcon] = useState(look.icon);
  const [color, setColor] = useState(look.color);
  const [emoji, setEmoji] = useState(isEmoji(look.icon) ? look.icon : '');
  const { busy, error, go } = useAction(() => onSave({ icon: emoji.trim() || icon, color }), onClose);
  const swatch = (on: boolean) =>
    `w-7 h-7 rounded-full transition-transform focus-visible:outline-none ${
      on ? 'ring-2 ring-white ring-offset-2 ring-offset-surface scale-110' : 'hover:scale-110'
    }`;
  return (
    <Shell title={t('Icon for {app}', { app: name })} onClose={onClose} onSubmit={go} busy={busy} error={error} submitLabel={t('Save')}>
      <div className="flex items-center gap-3">
        <AppIcon look={{ icon: emoji.trim() || icon, color }} size={48} />
        <span className="text-[13px] text-white font-medium truncate">{name}</span>
      </div>
      <div className="space-y-2">
        <div className="text-[11px] text-neutral-400">{t('Colour')}</div>
        <div className="flex flex-wrap gap-2" role="radiogroup" aria-label={t('Colour')}>
          {Object.entries(APP_COLORS).map(([key, hex]) => (
            <button
              key={key}
              type="button"
              role="radio"
              aria-checked={color === key}
              aria-label={key}
              title={key}
              onClick={() => setColor(key)}
              className={swatch(color === key)}
              style={{ background: hex }}
            />
          ))}
        </div>
      </div>
      <div className="space-y-2">
        <div className="text-[11px] text-neutral-400">{t('Icon')}</div>
        <div className="grid grid-cols-8 gap-1.5" role="radiogroup" aria-label={t('Icon')}>
          {Object.entries(APP_ICONS).map(([key, Icon]) => {
            const on = !emoji.trim() && icon === key;
            return (
              <button
                key={key}
                type="button"
                role="radio"
                aria-checked={on}
                aria-label={key}
                title={key}
                onClick={() => {
                  setIcon(key);
                  setEmoji('');
                }}
                className={`h-9 rounded-lg flex items-center justify-center transition-colors ${
                  on ? 'bg-white/15 text-white ring-1 ring-white/40' : 'text-neutral-400 hover:text-white hover:bg-white/10'
                }`}
              >
                <Icon className="w-4 h-4" />
              </button>
            );
          })}
        </div>
      </div>
      <label className="block space-y-1.5">
        <span className="text-[11px] text-neutral-400">{t('Or an emoji')}</span>
        <input
          value={emoji}
          onChange={(e) => setEmoji([...e.target.value].slice(0, 4).join(''))}
          placeholder="🏠"
          className={`${inputClass} w-24 text-center text-lg`}
        />
      </label>
    </Shell>
  );
};

export const AppCards: React.FC<{
  apps: OfficeApp[];
  /** The office's chosen looks, by app slug. */
  looks?: Record<string, AppLook> | null;
  /** Records each app holds, where known. */
  counts?: Record<string, number | undefined>;
  /** Approvals waiting on each app, by slug (a badge on its icon). */
  pending?: Record<string, number>;
  /** Shows the office's contacts as a card. */
  showContacts?: boolean;
  onOpen: (target: AppTarget) => void;
  /** The office the apps belong to; without it, no CSV or icon changes. */
  officeId?: string | null;
  /** The person may change how apps look and import (the owner). */
  canEdit?: boolean;
  /** Members may import records (and owners). */
  canImport?: boolean;
  onLooksChanged?: (looks: Record<string, AppLook>) => void;
  /** After an import: the app (or contacts) to reload. */
  onImported?: (target: AppTarget) => void;
  onNotice?: (kind: 'ok' | 'error', text: string) => void;
  onArchive?: (app: OfficeApp) => void;
  onDelete?: (app: OfficeApp) => void;
  onAdd?: () => void;
  /** Smaller cards in two columns (the side panel). */
  compact?: boolean;
}> = ({
  apps,
  looks,
  counts = {},
  pending = {},
  showContacts = false,
  onOpen,
  officeId,
  canEdit = false,
  canImport = false,
  onLooksChanged,
  onImported,
  onNotice,
  onArchive,
  onDelete,
  onAdd,
  compact = false,
}) => {
  const t = useT();
  // Phones get the side panel's two columns of smaller tiles.
  const narrow = useNarrow();
  const tight = compact || narrow;
  const contextMenu = useContextMenu();
  const [editing, setEditing] = useState<AppTarget | null>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const importing = useRef<AppTarget | null>(null);

  const targets: AppTarget[] = [...(showContacts ? (['contacts'] as AppTarget[]) : []), ...apps];
  const nameOf = (target: AppTarget) => (target === 'contacts' ? t('Contacts') : target.title);
  const lookFor = (target: AppTarget) => lookOf(target === 'contacts' ? 'contacts' : target, looks);

  const exportUrl = (target: AppTarget) =>
    target === 'contacts'
      ? `/api/offices/${officeId}/contacts/export`
      : `/api/office/apps/${encodeURIComponent(target.slug)}/export?office=${officeId}`;

  const startImport = (target: AppTarget) => {
    importing.current = target;
    fileRef.current?.click();
  };

  const onFile = async (file: File | undefined) => {
    const target = importing.current;
    if (fileRef.current) fileRef.current.value = '';
    if (!file || !target || !officeId) return;
    if (file.size > MAX_CSV_BYTES) {
      onNotice?.('error', t('That file is too big. Split it into files under 900 KB.'));
      return;
    }
    try {
      const csv = await file.text();
      const key = `csv-${Date.now()}-${Math.random().toString(36).slice(2)}`;
      const url =
        target === 'contacts'
          ? `/api/offices/${officeId}/contacts/import-csv`
          : `/api/office/apps/${encodeURIComponent(target.slug)}/import?office=${officeId}`;
      const data = await post(url, { csv, idempotency_key: key });
      const added = Number(data?.added ?? 0);
      const already = Number(data?.skipped ?? 0) + Number(data?.matched ?? 0);
      onNotice?.(
        'ok',
        already > 0
          ? t('{added} added to {app}; {already} were already there.', { added, already, app: nameOf(target) })
          : t('{added} added to {app}.', { added, app: nameOf(target) })
      );
      onImported?.(target);
    } catch (e) {
      onNotice?.('error', e instanceof Error ? e.message : t('That did not work. Please try again.'));
    }
  };

  const menuItems = (target: AppTarget): RowMenuItem[] => {
    const items: RowMenuItem[] = [{ label: t('Open'), onSelect: () => onOpen(target) }];
    if (officeId && canEdit) items.push({ label: t('Change icon…'), onSelect: () => setEditing(target) });
    if (officeId) {
      items.push({
        label: t('Export CSV'),
        onSelect: () => {
          const a = document.createElement('a');
          a.href = exportUrl(target);
          a.download = `${slugOf(target)}.csv`;
          a.click();
        },
      });
      if (target === 'contacts' ? canEdit : canImport) {
        items.push({ label: t('Import CSV…'), onSelect: () => startImport(target) });
      }
    }
    if (target !== 'contacts') {
      if (onArchive) items.push({ label: t('Archive app'), onSelect: () => onArchive(target) });
      if (onDelete) items.push({ label: t('Delete app'), danger: true, onSelect: () => onDelete(target) });
    }
    return items;
  };

  const saveLook = async (look: AppLook) => {
    if (!editing || !officeId) return;
    const data = await post(`/api/offices/${officeId}/app-look`, {
      app: slugOf(editing),
      icon: look.icon,
      color: look.color,
    });
    onLooksChanged?.(data?.app_looks ?? {});
  };

  return (
    <>
      {contextMenu.menu}
      <input
        ref={fileRef}
        type="file"
        accept=".csv,text/csv"
        className="hidden"
        aria-hidden="true"
        tabIndex={-1}
        onChange={(e) => void onFile(e.target.files?.[0])}
      />
      <ul
        className={`grid ${
          tight ? 'grid-cols-2 gap-2.5' : 'grid-cols-[repeat(auto-fill,minmax(180px,1fr))] gap-3'
        }`}
      >
        {targets.map((target) => {
          const slug = slugOf(target);
          const count = counts[slug];
          return (
            <li key={slug} className="relative group">
              <button
                type="button"
                onClick={() => onOpen(target)}
                onContextMenu={(e) => contextMenu.open(e, menuItems(target))}
                className={`app-tile w-full h-full text-left flex flex-col ${tight ? 'gap-2.5 p-3' : 'gap-3.5 p-4'}`}
              >
                <span className="relative inline-flex">
                  <AppIcon look={lookFor(target)} size={tight ? 36 : 44} />
                  {(pending[slug] ?? 0) > 0 && (
                    <span
                      className="absolute -top-1.5 -right-1.5 min-w-[18px] h-[18px] px-1 rounded-full bg-white text-page text-[10.5px] font-semibold flex items-center justify-center ring-2 ring-[rgb(var(--c-surface-2))]"
                      title={t('{n} waiting for your OK', { n: pending[slug] })}
                    >
                      {pending[slug]! > 99 ? '99+' : pending[slug]}
                    </span>
                  )}
                </span>
                <span className="min-w-0 w-full">
                  <span className={`block font-semibold text-white truncate ${tight ? 'text-[13px]' : 'text-[14px]'}`}>
                    {nameOf(target)}
                  </span>
                  <span className="block text-[11px] text-neutral-500 mt-0.5">
                    {count === undefined ? ' ' : count === 1 ? t('1 record') : t('{n} records', { n: count })}
                  </span>
                </span>
              </button>
              <RowMenu
                label={t('{app} options', { app: nameOf(target) })}
                items={menuItems(target)}
                className="absolute top-2 right-2 [@media(hover:hover)]:opacity-0 group-hover:opacity-100 focus-within:opacity-100"
              />
            </li>
          );
        })}
        {onAdd && (
          <li>
            <button
              type="button"
              onClick={onAdd}
              className={`w-full h-full flex flex-col items-start justify-center gap-2 rounded-2xl border border-dashed border-white/15 text-neutral-400 hover:text-white hover:border-white/30 transition-colors ${
                tight ? 'p-3 min-h-[96px]' : 'p-4 min-h-[122px]'
              }`}
            >
              <span className="w-9 h-9 rounded-xl border border-white/15 flex items-center justify-center">
                <Plus className="w-4 h-4" />
              </span>
              <span className="text-[12.5px] font-medium">{t('Add an app')}</span>
            </button>
          </li>
        )}
      </ul>
      {editing && (
        <AppLookDialog
          name={nameOf(editing)}
          look={lookFor(editing)}
          onSave={saveLook}
          onClose={() => setEditing(null)}
        />
      )}
    </>
  );
};
