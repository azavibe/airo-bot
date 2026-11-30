import React, { useEffect, useRef, useState } from 'react';
import { Check, Copy, Square, Volume2 } from 'lucide-react';
import { RowMenu, RowMenuItem } from './RowMenu';
import { loadVoiceSettings, speak, stopSpeaking } from '../utils/voice';
import { msg, useT } from '../i18n';

// Small icons under a bot's reply: copy, read aloud, and a "⋯" menu with
// feedback and delete. Feedback is not a thumb up or down: the person says
// what was wrong (and what would be better), and the office's bots read it
// as a lesson (POST /notes/:id/feedback → workspace_lessons).

const KINDS: [string, string][] = [
  ['wrong', msg('Wrong or inaccurate')],
  ['off_topic', msg('Not what I asked')],
  ['too_long', msg('Too long')],
  ['tone', msg('Wrong tone')],
  ['other', msg('Something else')],
];

const iconButton =
  'w-6 h-6 rounded-md flex items-center justify-center text-neutral-500 hover:text-white hover:bg-white/10 transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/40';

export const ReplyActions: React.FC<{
  noteId: string;
  text: string;
  botName: string;
  onDelete?: () => void;
  /** Always visible (touch screens, or while something here is open). */
  className?: string;
}> = ({ noteId, text, botName, onDelete, className = '' }) => {
  const t = useT();
  const [copied, setCopied] = useState(false);
  const [speaking, setSpeaking] = useState(false);
  const [panel, setPanel] = useState<'closed' | 'open' | 'sent'>('closed');
  const [kind, setKind] = useState<string | null>(null);
  const [said, setSaid] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const timer = useRef<number | null>(null);
  useEffect(
    () => () => {
      if (timer.current) window.clearTimeout(timer.current);
    },
    []
  );

  const copy = () => {
    navigator.clipboard?.writeText(text).catch(() => undefined);
    setCopied(true);
    if (timer.current) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setCopied(false), 1400);
  };

  const readAloud = async () => {
    if (speaking) {
      stopSpeaking();
      setSpeaking(false);
      return;
    }
    setSpeaking(true);
    try {
      const settings = loadVoiceSettings();
      // Asked for by hand, so it reads even when spoken replies are off.
      await speak(text, { ...settings, tts: settings.tts === 'off' ? 'system' : settings.tts }, { who: botName }, true);
    } catch {
      // The speaking bar and Settings → Voice say what went wrong.
    } finally {
      setSpeaking(false);
    }
  };

  const send = async () => {
    if (!kind || busy) return;
    setBusy(true);
    setError(null);
    try {
      const res = await fetch(`/notes/${noteId}/feedback`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
        body: JSON.stringify({ kind, text: said.trim() || undefined }),
      });
      if (!res.ok) {
        const data = await res.json().catch(() => null);
        throw new Error(data?.error || t('That did not work. Please try again.'));
      }
      setPanel('sent');
      setKind(null);
      setSaid('');
    } catch (e) {
      setError(e instanceof Error ? e.message : t('That did not work. Please try again.'));
    } finally {
      setBusy(false);
    }
  };

  const items: RowMenuItem[] = [
    { label: t('Give feedback…'), onSelect: () => setPanel('open') },
    ...(onDelete ? [{ label: t('Delete message'), danger: true, onSelect: onDelete }] : []),
  ];

  return (
    <div>
      <div
        className={`flex items-center gap-0.5 mt-1 -ml-1.5 ${
          speaking || panel !== 'closed' ? '' : className
        }`}
      >
        <button type="button" onClick={copy} className={iconButton} aria-label={t('Copy message')} title={t('Copy message')}>
          {copied ? <Check className="w-3.5 h-3.5 text-emerald-400" /> : <Copy className="w-3.5 h-3.5" />}
        </button>
        <button
          type="button"
          onClick={() => void readAloud()}
          className={iconButton}
          aria-label={speaking ? t('Stop reading') : t('Read aloud')}
          title={speaking ? t('Stop reading') : t('Read aloud')}
          aria-pressed={speaking}
        >
          {speaking ? <Square className="w-3 h-3 fill-current" /> : <Volume2 className="w-3.5 h-3.5" />}
        </button>
        <RowMenu label={t('More')} items={items} />
        {panel === 'sent' && (
          <span className="ml-2 text-[11px] text-neutral-400" role="status">
            {t('Thanks. Your team will remember this.')}
          </span>
        )}
      </div>

      {panel === 'open' && (
        <div className="mt-2 max-w-md rounded-xl border border-white/10 bg-white/[0.03] p-3 space-y-2.5" role="group" aria-label={t('Feedback')}>
          <div className="text-[12px] font-medium text-neutral-200">{t('What was wrong with this reply?')}</div>
          <div className="flex flex-wrap gap-1.5">
            {KINDS.map(([id, label]) => (
              <button
                key={id}
                type="button"
                onClick={() => setKind(id)}
                aria-pressed={kind === id}
                className={`px-2.5 py-1 rounded-full border text-[11.5px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/40 ${
                  kind === id
                    ? 'border-transparent bg-accent text-accent-fg font-semibold'
                    : 'border-white/10 text-neutral-300 hover:text-white hover:border-white/25'
                }`}
              >
                {t(label)}
              </button>
            ))}
          </div>
          <input
            value={said}
            onChange={(e) => setSaid(e.target.value)}
            maxLength={500}
            placeholder={t('What would be better? (optional)')}
            aria-label={t('What would be better? (optional)')}
            className="w-full px-3 py-1.5 rounded-xl bg-white/5 border border-white/10 text-[12px] text-white placeholder-neutral-500 outline-none focus:border-white/30"
          />
          {error && <p className="text-[11px] text-amber-300">{error}</p>}
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => void send()}
              disabled={!kind || busy}
              className="px-3 py-1.5 rounded-full bg-accent text-accent-fg text-[11.5px] font-semibold hover:bg-accent/90 transition-colors disabled:opacity-40"
            >
              {busy ? t('Sending…') : t('Send feedback')}
            </button>
            <button
              type="button"
              onClick={() => {
                setPanel('closed');
                setError(null);
              }}
              className="px-2.5 py-1.5 rounded-full text-[11.5px] text-neutral-400 hover:text-white transition-colors"
            >
              {t('Cancel')}
            </button>
          </div>
        </div>
      )}
    </div>
  );
};
