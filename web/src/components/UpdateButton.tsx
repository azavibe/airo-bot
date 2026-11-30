import React from 'react';
import { Download, Loader2, RotateCcw } from 'lucide-react';
import { installUpdate, useUpdates } from '../state/updates';
import { useT } from '../i18n';

// The one button for a desktop update, in the title bar and in Settings:
// "Updates available" (no version number), then "Downloading… 42%" with the
// button itself filling up as a progress bar, then "Installing…", and the
// app restarts on the new version. Hidden when there's nothing to do.

export const UpdateButton: React.FC<{ place?: 'bar' | 'card' }> = ({ place = 'bar' }) => {
  const t = useT();
  const { available, phase, progress, inApp } = useUpdates();
  if (!available && phase === 'idle') return null;
  const busy = phase === 'downloading' || phase === 'installing';
  const pct = progress === null ? null : Math.round(progress * 100);
  const label =
    phase === 'downloading'
      ? pct === null
        ? t('Downloading…')
        : t('Downloading… {pct}%', { pct })
      : phase === 'installing'
      ? t('Installing…')
      : phase === 'failed'
      ? t('Update failed. Try again')
      : t('Updates available');
  const hint = busy
    ? t('Airobot restarts by itself when the update is installed.')
    : inApp
    ? t('Downloads and installs the update, then restarts Airobot. Your offices and data stay as they are.')
    : t('Downloads the installer for this computer. Open it to update; your offices and data stay as they are.');
  return (
    <button
      type="button"
      onClick={() => void installUpdate()}
      disabled={busy}
      aria-busy={busy}
      title={hint}
      className={`relative overflow-hidden rounded-full flex items-center font-semibold text-white transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/50 disabled:cursor-default ${
        phase === 'failed'
          ? 'bg-amber-500 hover:bg-amber-400'
          : busy
          ? 'bg-emerald-950 border border-emerald-500/40'
          : 'bg-emerald-500 hover:bg-emerald-400'
      } ${place === 'bar' ? 'my-1.5 mr-1 px-3 text-[12px]' : 'px-3.5 py-1.5 text-xs'}`}
    >
      {busy && (
        <span
          aria-hidden="true"
          className={`absolute inset-y-0 left-0 bg-emerald-500 transition-[width] duration-300 ease-out ${
            pct === null || phase === 'installing' ? 'animate-pulse' : ''
          }`}
          style={{ width: `${phase === 'installing' ? 100 : pct ?? 100}%` }}
        />
      )}
      <span className="relative flex items-center gap-1.5 tabular-nums" aria-live="polite">
        {busy ? (
          <Loader2 className="w-3.5 h-3.5 animate-spin" aria-hidden="true" />
        ) : phase === 'failed' ? (
          <RotateCcw className="w-3.5 h-3.5" aria-hidden="true" />
        ) : (
          <Download className="w-3.5 h-3.5" aria-hidden="true" />
        )}
        {label}
      </span>
    </button>
  );
};
