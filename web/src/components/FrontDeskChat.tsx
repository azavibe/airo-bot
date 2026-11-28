import React, { useEffect, useRef, useState } from 'react';
import { ThumbsUp, ThumbsDown, ArrowRight, X, Volume2, VolumeX } from 'lucide-react';
import { msg, useLanguage, useT } from '../i18n';
import { loadVoiceSettings, speak, stopSpeaking, voice, VOCA_MODEL } from '../utils/voice';
import { Markdown } from '../utils/markdown';
import { BotAvatar } from './BotAvatar';
import { MobileMenuButton } from './PageHeader';
import { GUEST_EXAMPLES, OpenAuth } from './GuestWelcome';
import type { FrontDesk } from '../state/frontDesk';

// The chat for someone who isn't signed in, when the front desk is open:
// Airo answers here, in the same layout as a room (your messages right,
// the bot's words under its name). Airo can suggest getting started, which
// shows a card; each reply can get a thumbs up or down.

export const FrontDeskChat: React.FC<{
  desk: FrontDesk;
  onUseExample: (text: string) => void;
  onAuth: OpenAuth;
  bottomDock: React.ReactNode;
}> = ({ desk, onUseExample, onAuth, bottomDock }) => {
  const t = useT();
  const end = useRef<HTMLDivElement>(null);
  const started = desk.messages.length > 0;
  const airoReplies = desk.messages.filter((m) => m.from === 'airo').length;
  const survey = useSurvey(airoReplies, desk.messages.length);
  const reader = useReadAloud(desk);
  useEffect(() => {
    end.current?.scrollIntoView({ behavior: 'smooth', block: 'end' });
  }, [desk.messages.length, desk.waiting, survey.open, survey.thanks]);

  return (
    <div className="w-full h-full flex flex-col overflow-hidden">
      <div className="panel-header justify-between gap-2 sm:gap-3 px-4 sm:px-5 border-b border-white/[0.08]">
        <div className="flex items-center gap-2 min-w-0">
          <MobileMenuButton />
          <BotAvatar name={desk.name} size={22} />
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
            className={`h-7 w-7 flex items-center justify-center rounded-full border transition-colors ${
              reader.on ? 'border-white/30 text-white' : 'border-white/10 text-neutral-400 hover:text-white hover:border-white/20'
            }`}
          >
            {reader.on ? <Volume2 className="w-3.5 h-3.5" /> : <VolumeX className="w-3.5 h-3.5" />}
          </button>
          <button
            type="button"
            onClick={() => onAuth('signin')}
            className="h-7 px-2.5 rounded-full border border-white/10 text-[11.5px] text-neutral-300 hover:text-white hover:border-white/20 transition-colors"
          >
            {t('Sign in')}
          </button>
          <button
            type="button"
            onClick={() => {
              desk.event('cta_clicked', { where: 'header' });
              onAuth('start');
            }}
            className="h-7 px-2.5 rounded-full bg-accent text-accent-fg text-[11.5px] font-semibold hover:bg-accent/90 transition-colors"
          >
            {t('Get started')}
          </button>
        </div>
      </div>

      <div className="flex-1 min-h-0 overflow-y-auto">
        <div className="max-w-3xl mx-auto px-5 py-5 min-h-full flex flex-col">
          {/* Airo's greeting, always first. */}
          <div className={started ? '' : 'my-auto'}>
            <div className="flex items-center gap-2 text-[12px] mb-1">
              <span className="font-semibold text-neutral-100">{desk.name}</span>
            </div>
            <p className="text-[14px] leading-relaxed text-neutral-200">{t('Hi, I’m {name}, an AI. Tell me what your business does and I’ll show you how Airobot could take work off your plate.', { name: desk.name })}</p>
            {!started && (
              <div className="mt-4 space-y-2">
                <div className="text-[11px] text-neutral-500">{t('Try one, or write your own below:')}</div>
                <div className="flex flex-col gap-2">
                  {GUEST_EXAMPLES.map((example) => (
                    <button
                      key={example}
                      type="button"
                      onClick={() => onUseExample(t(example))}
                      className="w-full text-left px-3.5 py-2.5 rounded-xl bg-white/[0.04] border border-white/10 text-[13px] text-neutral-200 hover:text-white hover:bg-white/[0.07] hover:border-white/20 transition-colors"
                    >
                      {t(example)}
                    </button>
                  ))}
                </div>
              </div>
            )}
          </div>

          {desk.messages.map((m, i) => {
            const prev = desk.messages[i - 1];
            const gap = prev && prev.from === m.from ? 'mt-1.5' : 'mt-6';
            if (m.from === 'visitor') {
              return (
                <div key={m.id} className={`flex flex-col items-end ${gap}`}>
                  <div className="max-w-[80%] px-3.5 py-2 text-[14px] leading-relaxed select-text glass-bubble-user text-white whitespace-pre-wrap break-words">
                    {m.text}
                  </div>
                </div>
              );
            }
            return (
              <div key={m.id} className={`group ${gap}`}>
                {(!prev || prev.from === 'visitor') && (
                  <div className="flex items-center gap-2 text-[12px] mb-1">
                    <span className="font-semibold text-neutral-100">{m.from === 'person' ? t('Airobot team') : desk.name}</span>
                  </div>
                )}
                <Markdown text={m.text} className="text-[14px] leading-relaxed text-neutral-200 select-text" />
                {m.from === 'airo' && (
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
              </div>
            );
          })}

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

          {desk.waiting && (
            <div className="mt-6" aria-live="polite">
              <div className="text-[12px] font-semibold text-neutral-100 mb-1">{desk.name}</div>
              <div className="flex gap-1 py-2" aria-label={t('{name} is writing…', { name: desk.name })}>
                <span className="w-1.5 h-1.5 rounded-full bg-neutral-400 animate-pulse" />
                <span className="w-1.5 h-1.5 rounded-full bg-neutral-400 animate-pulse [animation-delay:150ms]" />
                <span className="w-1.5 h-1.5 rounded-full bg-neutral-400 animate-pulse [animation-delay:300ms]" />
              </div>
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
