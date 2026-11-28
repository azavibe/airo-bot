import React, { useState } from 'react';
import { X } from 'lucide-react';
import { useT } from '../i18n';

// After someone signs up from a chat with Airo (the front desk): one
// optional question, once, never in the way. The answer goes to the admin's
// Front desk page as a survey answer.

const KEY = 'airobot.signup-question';

export function signupQuestionAsked(): boolean {
  try {
    return localStorage.getItem(KEY) === '1';
  } catch {
    return true;
  }
}

function remember() {
  try {
    localStorage.setItem(KEY, '1');
  } catch {
    // Not remembered; it is only shown right after sign-up anyway.
  }
}

export const SignupQuestion: React.FC<{ onDone: () => void }> = ({ onDone }) => {
  const t = useT();
  const [text, setText] = useState('');
  const [sent, setSent] = useState(false);
  const close = () => {
    remember();
    onDone();
  };
  const send = async () => {
    const answer = text.trim().slice(0, 500);
    if (!answer) return;
    setSent(true);
    remember();
    try {
      await fetch('/api/front-desk/events', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
        body: JSON.stringify({ kind: 'survey_answer', data: { moment: 'signup', text: answer } }),
      });
    } catch {
      // Optional; nothing to tell the person.
    }
    window.setTimeout(onDone, 2000);
  };
  return (
    <div
      role="dialog"
      aria-label={t('One question')}
      className="fixed left-1/2 -translate-x-1/2 bottom-24 z-[55] w-[min(92vw,420px)] glass-panel p-4 space-y-3 border-white/20 shadow-2xl animate-fade-in"
    >
      <div className="flex items-start justify-between gap-3">
        <div className="text-[13px] font-semibold text-white">
          {sent ? t('Thanks, that helps.') : t('Welcome! One question, if you have a second: what almost stopped you from signing up?')}
        </div>
        <button type="button" onClick={close} aria-label={t('Close')} className="text-neutral-500 hover:text-white p-0.5">
          <X className="w-3.5 h-3.5" />
        </button>
      </div>
      {!sent && (
        <form
          className="flex gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            send();
          }}
        >
          <input
            autoFocus
            value={text}
            onChange={(e) => setText(e.target.value)}
            maxLength={500}
            placeholder={t('Optional')}
            className="flex-1 min-w-0 px-3 py-1.5 rounded-xl bg-white/5 border border-white/10 text-[12px] text-white outline-none focus:border-white/30"
          />
          <button
            type="submit"
            disabled={!text.trim()}
            className="px-3 py-1.5 rounded-full bg-accent text-accent-fg text-[12px] font-semibold disabled:opacity-40"
          >
            {t('Send')}
          </button>
        </form>
      )}
    </div>
  );
};
