import React, { useEffect, useRef, useState } from 'react';
import { ThumbsUp, ThumbsDown, ArrowRight, X, Volume2, VolumeX } from 'lucide-react';
import { msg, useLanguage, useT } from '../i18n';
import { loadVoiceSettings, speak, speaker, stopSpeaking, voice, VOCA_MODEL } from '../utils/voice';
import { Markdown } from '../utils/markdown';
import { MobileMenuButton } from './PageHeader';
import { AiroFace, AiroMood } from './AiroFace';
import { OpenAuth } from './GuestWelcome';
import type { DeskChip, DeskSetup, FrontDesk } from '../state/frontDesk';

// The chat for someone who isn't signed in (or is trying Airobot as a
// guest), when the front desk is open. Airo leads: each answer comes with
// quick replies that answer in one tap, and anything typed is answered
// too. Before the first answer the middle of the page is Airo's face with
// its greeting; after it, the face sits in the header and the chat reads
// like a room (your messages right, Airo's under its name).
//
// TODO(air): the flow's words (src/front_desk_flow.json) are English only;
// translating them means a copy per language on the server.

export const FrontDeskChat: React.FC<{
  desk: FrontDesk;
  onAuth: OpenAuth;
  bottomDock: React.ReactNode;
  /** Someone is typing in the message bar. */
  typing: boolean;
  /** A guest account already exists (its office is kept). */
  isTrial: boolean;
  /** Sets up the guest's office from what they chose; resolves false if it failed. */
  onSetup: (setup: DeskSetup) => Promise<boolean>;
  onOpenApps: () => void;
}> = ({ desk, onAuth, bottomDock, typing, isTrial, onSetup, onOpenApps }) => {
  const t = useT();
  const end = useRef<HTMLDivElement>(null);
  const [settingUp, setSettingUp] = useState(false);
  const started = desk.messages.some((m) => m.from === 'visitor');
  const airoReplies = desk.messages.filter((m) => m.from === 'airo' && m.id !== 'greeting').length;
  const survey = useSurvey(airoReplies, desk.messages.length);
  const reader = useReadAloud(desk);
  const mood = useMood(desk, typing, settingUp);
  useEffect(() => {
    end.current?.scrollIntoView({ behavior: 'smooth', block: 'end' });
  }, [desk.messages.length, desk.waiting, desk.chips.length, survey.open, survey.thanks]);

  const busy = desk.waiting || settingUp;
  const tap = async (chip: DeskChip) => {
    if (busy) return;
    if (chip.action === 'signup') {
      desk.event('cta_clicked', { where: 'chip' });
      onAuth('start');
      return;
    }
    if (chip.action === 'apps') {
      onOpenApps();
      return;
    }
    const answer = await desk.choose(chip.id);
    if (!answer.setup) return;
    // Airo says it's setting up; the page does it, then tells Airo how it went.
    setSettingUp(true);
    const ok = await onSetup(answer.setup).catch(() => false);
    setSettingUp(false);
    await desk.choose(ok ? 'system.done' : 'system.setup_failed');
  };

  const last = desk.messages[desk.messages.length - 1];
  const chips = !busy && last?.from === 'airo' && desk.chips.length > 0 && (
    <QuickReplies chips={desk.chips} onTap={tap} centered={!started} />
  );

  return (
    <div className="w-full h-full flex flex-col overflow-hidden">
      <div className="panel-header justify-between gap-2 sm:gap-3 px-4 sm:px-5 border-b border-white/[0.08]">
        <div className="flex items-center gap-2 min-w-0">
          <MobileMenuButton />
          {started && <AiroFace mood={mood} size={34} />}
          <h2 className="text-[15px] font-semibold text-white tracking-tight truncate">{desk.name}</h2>
          <span className="text-[10px] uppercase tracking-wider text-neutral-500 border border-white/10 rounded-full px-2 py-0.5">
            {t('AI')}
          </span>
        </div>
        <div className="flex items-center gap-1.5 flex-shrink-0">
          <button
            type="button"
            onClick={reader.toggle}
            aria-pressed={reader.on}
            aria-label={reader.on ? t('Stop reading {name} aloud', { name: desk.name }) : t('Read {name} aloud', { name: desk.name })}
            title={reader.on ? t('Stop reading {name} aloud', { name: desk.name }) : t('Read {name} aloud', { name: desk.name })}
            className={`h-7 w-7 flex items-center justify-center rounded-full border transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/40 ${
              reader.on ? 'border-white/30 text-white' : 'border-white/10 text-neutral-400 hover:text-white hover:border-white/20'
            }`}
          >
            {reader.on ? <Volume2 className="w-3.5 h-3.5" /> : <VolumeX className="w-3.5 h-3.5" />}
          </button>
          {/* A guest account has the banner's button instead. */}
          {!isTrial && (
            <button
              type="button"
              onClick={() => onAuth('signin')}
              className="h-7 px-2.5 rounded-full border border-white/10 text-[11.5px] text-neutral-300 hover:text-white hover:border-white/20 transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/40"
            >
              {t('Sign in')}
            </button>
          )}
          {!isTrial && (
            <button
              type="button"
              onClick={() => {
                desk.event('cta_clicked', { where: 'header' });
                onAuth('start');
              }}
              className="h-7 px-2.5 rounded-full bg-accent text-accent-fg text-[11.5px] font-semibold hover:bg-accent/90 transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/40"
            >
              {t('Get started')}
            </button>
          )}
        </div>
      </div>

      <div className="flex-1 min-h-0 overflow-y-auto">
        <div className="max-w-3xl mx-auto px-5 py-5 min-h-full flex flex-col">
          {!started ? (
            // Before the first answer: Airo's face, its greeting and the first choices.
            <div className="my-auto flex flex-col items-center text-center gap-5 py-4">
              <AiroFace mood={mood} size={136} />
              <div className="space-y-2 max-w-md">
                <div className="text-[12px] font-semibold text-neutral-100">{desk.name}</div>
                {desk.messages.map((m) => (
                  <Markdown key={m.id} text={m.text} className="text-[15px] leading-relaxed text-neutral-200 select-text" />
                ))}
              </div>
              {desk.waiting ? <Thinking name={desk.name} /> : chips}
            </div>
          ) : (
            desk.messages.map((m, i) => {
              const prev = desk.messages[i - 1];
              const gap = prev && prev.from === m.from ? 'mt-1.5' : 'mt-6';
              if (m.from === 'visitor') {
                return (
                  <div key={m.id} className={`flex flex-col items-end ${i === 0 ? '' : gap}`}>
                    <div className="max-w-[80%] px-3.5 py-2 text-[14px] leading-relaxed select-text glass-bubble-user text-white whitespace-pre-wrap break-words">
                      {m.text}
                    </div>
                  </div>
                );
              }
              return (
                <div key={m.id} className={`group ${i === 0 ? '' : gap}`}>
                  {(!prev || prev.from === 'visitor') && (
                    <div className="flex items-center gap-2 text-[12px] mb-1">
                      <span className="font-semibold text-neutral-100">{m.from === 'person' ? t('Airobot team') : desk.name}</span>
                    </div>
                  )}
                  <Markdown text={m.text} className="text-[14px] leading-relaxed text-neutral-200 select-text" />
                  {m.from === 'airo' && m.ai && (
                    <div className="flex items-center gap-1 mt-1 [@media(hover:hover)]:opacity-0 group-hover:opacity-100 focus-within:opacity-100 transition-opacity">
                      <button
                        type="button"
                        onClick={() => desk.rate(m.id, 1)}
                        aria-label={t('Helpful')}
                        aria-pressed={m.rating === 1}
                        className={`p-1 rounded-md hover:bg-white/10 ${m.rating === 1 ? 'text-white' : 'text-neutral-500'}`}
                      >
                        <ThumbsUp className="w-3.5 h-3.5" />
                      </button>
                      <button
                        type="button"
                        onClick={() => desk.rate(m.id, -1)}
                        aria-label={t('Not helpful')}
                        aria-pressed={m.rating === -1}
                        className={`p-1 rounded-md hover:bg-white/10 ${m.rating === -1 ? 'text-white' : 'text-neutral-500'}`}
                      >
                        <ThumbsDown className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  )}
                  {m.cta && (
                    <div className="mt-3 glass-card p-4 flex flex-col sm:flex-row sm:items-center justify-between gap-3 border-white/15">
                      <div>
                        <div className="text-[13px] font-semibold text-white">{t('Want this for your business?')}</div>
                        <div className="text-[12px] text-neutral-400 mt-0.5">
                          {t('Your office is set up from this chat, so you won’t be asked twice.')}
                        </div>
                      </div>
                      <button
                        type="button"
                        onClick={() => {
                          desk.event('cta_clicked', { where: 'card' });
                          onAuth('start');
                        }}
                        className="flex items-center justify-center gap-1.5 px-4 py-2 rounded-full bg-accent text-accent-fg text-xs font-semibold hover:bg-accent/90 transition-all shadow-glow-white active:scale-95 flex-shrink-0"
                      >
                        {t('Get started')} <ArrowRight className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  )}
                  {i === desk.messages.length - 1 && chips}
                </div>
              );
            })
          )}

          {survey.open && (
            <SurveyCard
              onAnswer={(answer, text) => {
                desk.event('survey_answer', { moment: 'chat', answer, ...(text ? { text } : {}) });
                survey.answered();
              }}
              onClose={survey.dismiss}
              thanks={survey.thanks}
            />
          )}

          {started && busy && (
            <div className="mt-6">
              <div className="text-[12px] font-semibold text-neutral-100 mb-1">{desk.name}</div>
              <Thinking name={desk.name} />
            </div>
          )}
          <div ref={end} />
        </div>
      </div>

      <div className="panel-footer !h-auto min-h-[66px] px-3 pt-2 pb-2.5 flex-col justify-center gap-1.5">
        {bottomDock}
        {reader.preparing !== null && (
          <p className="text-[10.5px] text-neutral-400 text-center" aria-live="polite">
            {t('Getting the voice ready ({mb} MB)… {pct}%', { mb: VOCA_MODEL.approxMb, pct: Math.round(reader.preparing * 100) })}
          </p>
        )}
        <p className="text-[10.5px] text-neutral-500 text-center">
          {t('{name} is an AI. Chats are kept for {days} days to improve Airobot.', { name: desk.name, days: desk.keepDays })}
        </p>
      </div>
    </div>
  );
};

/** Airo's quick replies: one tap answers. The ones that set something up
 *  or start an account stand out; the rest are plain. */
const QuickReplies: React.FC<{ chips: DeskChip[]; onTap: (chip: DeskChip) => void; centered: boolean }> = ({
  chips,
  onTap,
  centered,
}) => {
  const t = useT();
  return (
    <div
      role="group"
      aria-label={t('Quick replies')}
      className={`mt-3 flex flex-wrap gap-2 ${centered ? 'justify-center max-w-lg' : ''}`}
    >
      {chips.map((chip, i) => {
        const primary = chip.action === 'setup' || chip.action === 'signup';
        return (
          <button
            key={chip.id}
            type="button"
            onClick={() => onTap(chip)}
            style={{ animationDelay: `${i * 40}ms` }}
            className={`chip-in px-3.5 py-2 rounded-full text-[13px] leading-none transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/50 active:scale-[0.97] ${
              primary
                ? 'bg-accent text-accent-fg font-semibold hover:bg-accent/90'
                : 'bg-white/[0.04] border border-white/15 text-neutral-100 hover:bg-white/[0.08] hover:border-white/30'
            }`}
          >
            {chip.label}
          </button>
        );
      })}
    </div>
  );
};

const Thinking: React.FC<{ name: string }> = ({ name }) => {
  const t = useT();
  return (
    <div role="status" className="flex gap-1 py-2" aria-label={t('{name} is writing…', { name })}>
      <span className="w-1.5 h-1.5 rounded-full bg-neutral-400 animate-pulse" />
      <span className="w-1.5 h-1.5 rounded-full bg-neutral-400 animate-pulse [animation-delay:150ms]" />
      <span className="w-1.5 h-1.5 rounded-full bg-neutral-400 animate-pulse [animation-delay:300ms]" />
    </div>
  );
};

/** What Airo's face shows: talking while it reads aloud, thinking while it
 *  answers or sets up, a smile for a few seconds when something is done,
 *  looking at the message bar while someone types. */
function useMood(desk: FrontDesk, typing: boolean, settingUp: boolean): AiroMood {
  const [speaking, setSpeaking] = useState(false);
  const [happy, setHappy] = useState(false);
  useEffect(
    () =>
      voice.subscribe(() => {
        const s = speaker.state;
        setSpeaking(!!s && s.phase === 'speaking' && s.who === desk.name);
      }),
    [desk.name]
  );
  const last = desk.messages[desk.messages.length - 1];
  const done = !!last?.fresh && (desk.step === 'done' || desk.step === 'person_done');
  useEffect(() => {
    if (!done) return;
    setHappy(true);
    const timer = window.setTimeout(() => setHappy(false), 4000);
    return () => window.clearTimeout(timer);
  }, [done, last?.id]);
  if (speaking) return 'speaking';
  if (desk.waiting || settingUp) return 'thinking';
  if (happy) return 'happy';
  if (typing) return 'listening';
  return 'idle';
}

// The one survey question: once per visitor (this browser), never a
// pop-up. After Airo has replied at least twice and the visitor has been
// quiet for a minute with the page in view, a card asks what would make
// Airobot useful.
const SURVEY_KEY = 'airobot.desk-survey';
const QUIET_MS = 60_000;

const SURVEY_CHOICES: [string, string][] = [
  ['customers', msg('Answering customers')],
  ['leads', msg('Leads and sales')],
  ['invoices', msg('Invoices and payments')],
  ['other', msg('Something else')],
];

function shownBefore(): boolean {
  try {
    return localStorage.getItem(SURVEY_KEY) === '1';
  } catch {
    return false;
  }
}

function remember() {
  try {
    localStorage.setItem(SURVEY_KEY, '1');
  } catch {
    // Without storage it may be asked again in a new visit; harmless.
  }
}

function useSurvey(airoReplies: number, messages: number) {
  const [open, setOpen] = useState(false);
  const [thanks, setThanks] = useState(false);
  const done = useRef(shownBefore());
  useEffect(() => {
    if (done.current || open || airoReplies < 2) return;
    const timer = window.setTimeout(() => {
      if (document.visibilityState !== 'visible' || done.current) return;
      done.current = true;
      remember();
      setOpen(true);
    }, QUIET_MS);
    return () => window.clearTimeout(timer);
  }, [airoReplies, messages, open]);
  return {
    open,
    thanks,
    answered: () => {
      setThanks(true);
      window.setTimeout(() => setOpen(false), 2500);
    },
    dismiss: () => setOpen(false),
  };
}

const SurveyCard: React.FC<{
  onAnswer: (answer: string, text?: string) => void;
  onClose: () => void;
  thanks: boolean;
}> = ({ onAnswer, onClose, thanks }) => {
  const t = useT();
  const [other, setOther] = useState<string | null>(null);
  return (
    <div className="mt-6 glass-card p-4 space-y-3 border-white/15" role="group" aria-label={t('One question')}>
      <div className="flex items-start justify-between gap-3">
        <div className="text-[13px] font-semibold text-white">
          {thanks ? t('Thanks, that helps.') : t('Before you go: what would make Airobot useful for you?')}
        </div>
        <button type="button" onClick={onClose} aria-label={t('Close')} className="text-neutral-500 hover:text-white p-0.5">
          <X className="w-3.5 h-3.5" />
        </button>
      </div>
      {!thanks &&
        (other === null ? (
          <div className="flex flex-wrap gap-2">
            {SURVEY_CHOICES.map(([key, label]) => (
              <button
                key={key}
                type="button"
                onClick={() => (key === 'other' ? setOther('') : onAnswer(key))}
                className="px-3 py-1.5 rounded-full border border-white/10 text-[12px] text-neutral-200 hover:text-white hover:border-white/25 transition-colors"
              >
                {t(label)}
              </button>
            ))}
          </div>
        ) : (
          <form
            className="flex gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              if (other.trim()) onAnswer('other', other.trim().slice(0, 500));
            }}
          >
            <input
              autoFocus
              value={other}
              onChange={(e) => setOther(e.target.value)}
              maxLength={500}
              placeholder={t('What would you use it for?')}
              className="flex-1 min-w-0 px-3 py-1.5 rounded-xl bg-white/5 border border-white/10 text-[12px] text-white outline-none focus:border-white/30"
            />
            <button
              type="submit"
              disabled={!other.trim()}
              className="px-3 py-1.5 rounded-full bg-accent text-accent-fg text-[12px] font-semibold disabled:opacity-40"
            >
              {t('Send')}
            </button>
          </form>
        ))}
    </div>
  );
};

// Reading Airo aloud: off until the visitor turns it on (remembered in
// this browser). English pages use tiny-voca (about 8 MB, downloaded once,
// in a worker); other languages, or a failed download, the system's voice.
const VOICE_KEY = 'airobot.desk-voice';

function useReadAloud(desk: FrontDesk) {
  const { lang } = useLanguage();
  const [on, setOn] = useState(() => {
    try {
      return localStorage.getItem(VOICE_KEY) === '1';
    } catch {
      return false;
    }
  });
  const [preparing, setPreparing] = useState<number | null>(null);
  const [fallback, setFallback] = useState(false);
  const engine = lang === 'en' && !fallback ? 'voca' : 'system';
  const spoken = useRef<string | null>(null);

  // The voice's download progress, while it downloads.
  useEffect(
    () =>
      voice.subscribe(() => {
        const loading = voice.isLoading(VOCA_MODEL.id);
        setPreparing(loading ? voice.progressFor(VOCA_MODEL.id)?.fraction ?? 0 : null);
      }),
    []
  );

  // Each new reply from Airo, once; earlier ones loaded with the page aren't read.
  const last = [...desk.messages].reverse().find((m) => m.from === 'airo');
  useEffect(() => {
    if (!on || !last?.fresh || spoken.current === last.id) return;
    spoken.current = last.id;
    speak(last.text, { ...loadVoiceSettings(), tts: engine, speakReplies: true }, { who: desk.name }, true).catch(() => {
      if (engine === 'voca') setFallback(true);
    });
  }, [last?.id, on, engine]);

  const toggle = () => {
    const next = !on;
    setOn(next);
    try {
      localStorage.setItem(VOICE_KEY, next ? '1' : '0');
    } catch {
      // Not remembered after this visit.
    }
    if (!next) {
      stopSpeaking();
      return;
    }
    if (engine === 'voca') voice.preload(VOCA_MODEL.id, 'tts').catch(() => setFallback(true));
  };

  return { on, toggle, preparing };
}
