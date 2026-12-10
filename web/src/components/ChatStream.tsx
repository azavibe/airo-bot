import React, { useRef, useEffect, useLayoutEffect, useMemo, useState } from 'react';
import { Zap, X, Play, Square, ListChecks, ChevronLeft, Search, Users } from 'lucide-react';
import { GUEST_EXAMPLES, GuestActions, OpenAuth } from './GuestWelcome';

import { Thread, Note, Agent, NoteAction, OfficeApp, SessionRow, Approval } from '../types';
import { ApprovalCard } from './AppsPanel';
import { STATE_LABELS } from '../utils/sessions';
import { AppRecordCard } from './AppRecordCard';
import { formatCredits, roomName } from '../utils/format';
import { Markdown, questionsIn } from '../utils/markdown';
import { BotAvatar } from './BotAvatar';
import { ReplyActions } from './ReplyActions';
import { RowMenu, RowMenuItem, useContextMenu } from './RowMenu';
import { useT } from '../i18n';
import { MIN_STEP_RUN, dayKey, dayLabel, isBotNote, isStep, newestSeq, readLastSeen, writeLastSeen } from '../utils/chat';

/** Answer boxes under a bot's questions: each question gets its own field,
 *  and the answer goes back to that bot as your message. */
const QuestionBoxes: React.FC<{
  questions: string[];
  /** The questions are not in the message text (they were "Question:" lines). */
  showText: boolean;
  botName: string;
  onAnswer: (question: string, answer: string) => Promise<void>;
}> = ({ questions, showText, botName, onAnswer }) => {
  const [drafts, setDrafts] = useState<Record<number, string>>({});
  const [sent, setSent] = useState<number[]>([]);
  const [busy, setBusy] = useState<number | null>(null);
  const submit = async (n: number) => {
    const answer = (drafts[n] || '').trim();
    if (!answer) return;
    setBusy(n);
    try {
      await onAnswer(questions[n], answer);
      setSent((s) => [...s, n]);
    } catch {
      // The chat shows its own error notice.
    } finally {
      setBusy(null);
    }
  };
  return (
    <div className="mt-3 space-y-2">
      {questions.map((q, n) => (
        <div key={n} className="rounded-2xl border border-white/10 bg-white/[0.03] p-2.5 space-y-2">
          {showText && <div className="text-[13px] text-white font-medium px-1">{q}</div>}
          {sent.includes(n) ? (
            <div className="text-[12px] text-neutral-400 px-1">Answer sent to {botName}.</div>
          ) : (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                void submit(n);
              }}
              className="flex items-center gap-2"
            >
              <input
                value={drafts[n] || ''}
                onChange={(e) => setDrafts((d) => ({ ...d, [n]: e.target.value }))}
                placeholder={questions.length > 1 ? `Answer ${n + 1}` : `Answer ${botName}`}
                aria-label={`Answer: ${q}`}
                maxLength={2000}
                className="flex-1 min-w-0 h-8 px-3 rounded-xl bg-white/5 border border-white/10 text-[13px] text-white outline-none focus:border-white/30 placeholder-neutral-500"
              />
              <button
                type="submit"
                disabled={busy !== null || !(drafts[n] || '').trim()}
                className="h-8 px-3 rounded-xl bg-accent text-accent-fg text-[12px] font-medium disabled:opacity-40"
              >
                {busy === n ? 'Sending…' : 'Answer'}
              </button>
            </form>
          )}
        </div>
      ))}
    </div>
  );
};

/** A message's own box in the column (inside its wrapper, whose spacing
 *  changes as messages go in above it). */
const anchorOf = (list: HTMLElement, noteId: string): HTMLElement | null => {
  const wrapper = list.querySelector<HTMLElement>(`[data-note="${noteId}"]`);
  return (wrapper?.firstElementChild as HTMLElement | null) ?? wrapper;
};

interface ChatStreamProps {
  thread: Thread | null;
  /** The office's name, for its group chat (which has no room name of its own). */
  officeName?: string;
  notes: Note[];
  /** The room `notes` belong to; they lag behind `thread` while a room loads. */
  notesLoadedFor?: string | null;
  /** Older messages exist before the first one shown. */
  hasEarlier?: boolean;
  /** How many older messages, when known. */
  earlierCount?: number | null;
  /** Loads the page of messages before the first one shown. */
  onLoadEarlier?: () => Promise<void>;
  /** The signed-in person: their own messages are never "new". */
  myUserId?: string;
  /** The bots answering in this room, with the AI each one uses. */
  roomBots?: { agent: Agent; model: string }[];
  /** Opens a bot's settings (name, character, AI). */
  onOpenBot?: (agent: Agent) => void;
  /** A bot's one-tap button was pressed. */
  onAction?: (action: NoteAction) => void;
  /** The office's apps, for record cards (their layout picks the fields). */
  apps?: OfficeApp[];
  /** Opens a record from a card in its app. */
  onOpenRecord?: (appSlug: string, recordId: string) => void;
  /** Sends a message as the person (answers to a bot's questions). */
  onSend?: (text: string) => Promise<void>;
  /** Deletes one message (after the person confirms). */
  onDeleteNote?: (note: Note) => void;
  /** Files dropped on the chat (they go with the next message). */
  onDropFiles?: (files: File[]) => void;
  /** The office this room belongs to is stopped (its bots start no work). */
  paused?: boolean;
  /** Runs or stops the office's bots. */
  /** This office's spend this month and its cap, shown as a chip; null
   *  hides it (desktop app, guests). */
  spend?: { spent: number; cap: number | null; reached: boolean } | null;
  /** Opens where the cap is set. */
  onOpenSpend?: () => void;
  onToggleRun?: () => void;
  /** Opens the office's team (all its bots). */
  onOpenTeam?: () => void;
  isGuest?: boolean;
  onOpenOnboard: () => void;
  onOpenAuth: OpenAuth;
  /** Puts an example request in the message box (for guests). */
  onUseExample?: (text: string) => void;
  bottomDock: React.ReactNode;
  /** Which credit limit the workspace has hit, if any. */
  creditLimit?: 'daily' | 'balance' | null;
  upgradeUrl?: string | null;
  onUseOwnKey?: () => void;
  /** The room's sessions, shown in place of the messages while no session
   *  is open. Without it the room shows its messages as one stream. */
  sessionList?: React.ReactNode;
  /** The open session: its header (back, title, state) replaces the room's. */
  session?: SessionRow | null;
  /** Back to the list of sessions. */
  onCloseSession?: () => void;
  /** Searches the open session's messages. */
  onSearchSession?: (q: string) => Promise<Note[]>;
  /** The approval the open session waits on: its card follows the messages. */
  sessionApproval?: Approval | null;
  onDecideApproval?: (id: string, decision: 'approved' | 'rejected') => Promise<boolean>;
  /** How far the person had read (the server's place, for a session);
   *  undefined uses what this device remembers for the room. */
  seenSeq?: number | null;
  /** The newest message shown, each time it changes (a session is read). */
  onSeen?: (seq: number) => void;
}

export const ChatStream: React.FC<ChatStreamProps> = ({
  thread,
  officeName,
  notes,
  notesLoadedFor,
  hasEarlier = false,
  earlierCount = null,
  onLoadEarlier,
  myUserId,
  roomBots = [],
  onOpenBot,
  onAction,
  apps,
  onOpenRecord,
  onSend,
  onDeleteNote,
  onDropFiles,
  paused = false,
  onToggleRun,
  spend,
  onOpenSpend,
  onOpenTeam,
  isGuest = false,
  onOpenOnboard,
  onOpenAuth,
  onUseExample,
  bottomDock,
  creditLimit,
  upgradeUrl,
  onUseOwnKey,
  sessionList,
  session = null,
  onCloseSession,
  onSearchSession,
  sessionApproval = null,
  onDecideApproval,
  seenSeq,
  onSeen,
}) => {
  const listRef = useRef<HTMLDivElement>(null);
  const [limitDismissed, setLimitDismissed] = useState<string | null>(null);
  // Buttons already pressed in this view, so a task is not sent twice.
  const [pressed, setPressed] = useState<string[]>([]);
  const showLimit = !!creditLimit && limitDismissed !== creditLimit;
  const t = useT();

  // What is shown: the open session, else the room. The notes shown are
  // its own (not the last one's, still loading).
  const viewKey = session?.id ?? thread?.id ?? null;
  const ready = !!thread && (notesLoadedFor === undefined || notesLoadedFor === viewKey);
  const mine = (n: Note) =>
    n.id.startsWith('local-') || (n.author_kind === 'human' && (!myUserId || n.author_user_id === myUserId));
  // What was already seen when the room opened, fixed for this visit, so
  // the "New" line stays put while messages arrive.
  const seenAtOpen = useMemo(
    () =>
      ready && thread
        ? { seen: seenSeq !== undefined ? seenSeq : readLastSeen(thread.id), newest: newestSeq(notes) }
        : null,
    // Only a newly opened (or newly loaded) room or session re-reads it.
    [viewKey, ready]
  );
  const firstUnread =
    seenAtOpen && seenAtOpen.seen !== null
      ? notes.findIndex(
          (n) =>
            typeof n.seq === 'number' &&
            n.seq > (seenAtOpen.seen as number) &&
            (seenAtOpen.newest === null || n.seq <= seenAtOpen.newest) &&
            !mine(n)
        )
      : -1;
  // The line marks where unread starts, so it needs a read message (or the
  // room's very first one) above it.
  const newLineAt = firstUnread > 0 || (firstUnread === 0 && !hasEarlier) ? firstUnread : -1;

  // Scrolling: a room opens at its first unread message or its newest one,
  // at once; only messages that arrive while it is open scroll smoothly.
  const openedFor = useRef<string | null>(null);
  const lastNoteId = useRef<string | null>(null);
  const atBottom = useRef(true);
  // When the column last scrolled itself down: a message that lands while
  // that smooth scroll is still moving follows it too.
  const autoScrolledAt = useRef(0);
  // Before older messages go in above: the message at the top and where it was.
  const prepending = useRef<{
    anchorId: string | null;
    offset: number;
    height: number;
    top: number;
    firstId: string | undefined;
  } | null>(null);
  const [loadingEarlier, setLoadingEarlier] = useState(false);
  const [openSteps, setOpenSteps] = useState<string[]>([]);

  useLayoutEffect(() => {
    const el = listRef.current;
    if (!el || !ready || !thread || !viewKey) return;
    const last = notes[notes.length - 1];
    if (openedFor.current !== viewKey) {
      openedFor.current = viewKey;
      lastNoteId.current = last?.id ?? null;
      prepending.current = null;
      setOpenSteps([]);
      const target = newLineAt >= 0 ? notes[newLineAt] : firstUnread >= 0 ? notes[firstUnread] : null;
      const node = target ? el.querySelector<HTMLElement>(`[data-note="${target.id}"]`) : null;
      if (node) {
        el.scrollTop += node.getBoundingClientRect().top - el.getBoundingClientRect().top - 56;
      } else {
        el.scrollTop = el.scrollHeight;
      }
      atBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 120;
      return;
    }
    const prepend = prepending.current;
    if (prepend && notes[0]?.id !== prepend.firstId) {
      // Older messages went in above: keep the one in view where it was.
      prepending.current = null;
      const anchor = prepend.anchorId ? anchorOf(el, prepend.anchorId) : null;
      if (anchor) el.scrollTop += anchor.getBoundingClientRect().top - el.getBoundingClientRect().top - prepend.offset;
      // It folded into a group of steps: keep the distance from the bottom.
      else el.scrollTop = prepend.top + (el.scrollHeight - prepend.height);
      return;
    }
    if (last && last.id !== lastNoteId.current) {
      lastNoteId.current = last.id;
      if (atBottom.current || mine(last) || Date.now() - autoScrolledAt.current < 1000) {
        autoScrolledAt.current = Date.now();
        el.scrollTo({ top: el.scrollHeight, behavior: 'smooth' });
      }
    }
  }, [notes, ready, viewKey]);

  // Everything shown counts as seen: a session tells the server, a room
  // without sessions remembers it on this device.
  useEffect(() => {
    if (!ready || !thread) return;
    const newest = newestSeq(notes);
    if (newest === null) return;
    if (onSeen) onSeen(newest);
    else writeLastSeen(thread.id, newest);
  }, [notes, ready, thread]);

  // Search in the open session: matching messages replace the column
  // until the search is cleared.
  const [searchOpen, setSearchOpen] = useState(false);
  const [searchText, setSearchText] = useState('');
  const [found, setFound] = useState<Note[] | null>(null);
  const [searching, setSearching] = useState(false);
  useEffect(() => {
    setSearchOpen(false);
    setSearchText('');
    setFound(null);
  }, [viewKey]);
  const runSearch = async () => {
    const q = searchText.trim();
    if (!q || !onSearchSession) {
      setFound(null);
      return;
    }
    setSearching(true);
    try {
      setFound(await onSearchSession(q));
    } catch {
      setFound([]);
    } finally {
      setSearching(false);
    }
  };

  const loadEarlier = async () => {
    const el = listRef.current;
    if (!onLoadEarlier || loadingEarlier) return;
    // The first message at least partly in view anchors the scroll position.
    const top = el?.getBoundingClientRect().top ?? 0;
    const inView = el
      ? Array.from(el.querySelectorAll<HTMLElement>('[data-note]')).find((n) => n.getBoundingClientRect().bottom > top)
      : undefined;
    const anchorId = inView?.dataset.note ?? null;
    const anchor = el && anchorId ? anchorOf(el, anchorId) : null;
    if (el)
      prepending.current = {
        anchorId,
        offset: anchor ? anchor.getBoundingClientRect().top - top : 0,
        height: el.scrollHeight,
        top: el.scrollTop,
        firstId: notes[0]?.id,
      };
    setLoadingEarlier(true);
    try {
      await onLoadEarlier();
    } finally {
      setLoadingEarlier(false);
    }
  };

  const isGroup = thread?.kind === 'office';
  // A bot's own room is named after the bot; a shared room keeps its name.
  const soleBot = !isGroup && roomBots.length === 1 ? roomBots[0].agent : null;
  const channelTitle = thread
    ? isGroup
      ? officeName || t('Office')
      : soleBot?.name ?? roomName(thread.title)
    : t('Chat');
  const contextMenu = useContextMenu();
  // Files dragged over the chat: a drop zone, as in other chat apps.
  const [dropping, setDropping] = useState(false);
  const carriesFiles = (e: React.DragEvent) => Array.from(e.dataTransfer?.types ?? []).includes('Files');
  const noteItems = (note: Note): RowMenuItem[] => [
    {
      label: t('Copy message'),
      onSelect: () => {
        navigator.clipboard?.writeText(note.body).catch(() => undefined);
      },
    },
    ...(onDeleteNote ? [{ label: t('Delete message'), danger: true, onSelect: () => onDeleteNote(note) }] : []),
  ];
  // Right-click on a message: copying selected text keeps the browser's
  // menu; otherwise the message's own menu opens.
  const onNoteContext = (e: React.MouseEvent, note: Note) => {
    if ((window.getSelection()?.toString() ?? '').trim()) return;
    contextMenu.open(e, noteItems(note));
  };
  const noteMenu = (note: Note, side: 'left' | 'right') => (
    <span
      className={`absolute top-0 z-10 ${
        side === 'right' ? '-left-8' : 'right-0'
      } [@media(hover:hover)]:opacity-0 group-hover:opacity-100 focus-within:opacity-100`}
    >
      <RowMenu label={t('Message options')} items={noteItems(note)} />
    </span>
  );

  // Scroll position: near the bottom, live messages follow along.
  const onListScroll = () => {
    const el = listRef.current;
    if (el) atBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 120;
  };

  // The column's items: single messages, and runs of a bot's short steps
  // folded into one line. A run never crosses a day or the "New" line.
  type Item = { kind: 'note'; note: Note; i: number } | { kind: 'steps'; notes: Note[] };
  const items: Item[] = [];
  for (let i = 0; i < notes.length; ) {
    const note = notes[i];
    let j = i;
    if (isStep(note)) {
      j = i + 1;
      while (
        j < notes.length &&
        isStep(notes[j]) &&
        notes[j].author_name === note.author_name &&
        dayKey(notes[j].created_at) === dayKey(note.created_at) &&
        j !== newLineAt
      )
        j++;
    }
    if (j - i >= MIN_STEP_RUN) {
      items.push({ kind: 'steps', notes: notes.slice(i, j) });
      i = j;
    } else {
      items.push({ kind: 'note', note, i });
      i++;
    }
  }

  const timeOf = (note: Note) => new Date(note.created_at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });

  // "Ada did 6 things · found the client, priced 3 visits, … · Show"
  const renderSteps = (steps: Note[], gap: string) => {
    const key = steps[0].id;
    const open = openSteps.includes(key);
    const summary = steps
      .slice(0, 3)
      .map((n) => {
        const text = n.body.trim().replace(/[.!…]+$/, '');
        return /^[A-Z][a-z]/.test(text) ? text[0].toLowerCase() + text.slice(1) : text;
      })
      .join(', ');
    return (
      <div className={gap}>
        <button
          type="button"
          aria-expanded={open}
          onClick={() => setOpenSteps((o) => (open ? o.filter((x) => x !== key) : [...o, key]))}
          className="w-full flex items-center gap-2 px-3 py-2 rounded-[10px] bg-white/[0.04] hover:bg-white/[0.07] text-left text-[12.5px] text-neutral-300 transition-colors"
        >
          <ListChecks className="w-3.5 h-3.5 text-neutral-500 flex-shrink-0" aria-hidden="true" />
          <span className="min-w-0 flex-1 truncate">
            <span className="font-medium text-neutral-100">
              {t('{bot} did {n} things', { bot: steps[0].author_name || 'Bot', n: steps.length })}
            </span>
            <span className="text-neutral-400"> · {summary}</span>
          </span>
          <span className="text-[11.5px] text-neutral-400 flex-shrink-0">{open ? t('Hide') : t('Show')}</span>
        </button>
        {open && (
          <ul className="mt-2 ml-3 pl-3 border-l border-white/10 space-y-1">
            {steps.map((n) => (
              <li key={n.id} className="text-[12.5px] text-neutral-300 select-text" onContextMenu={(e) => onNoteContext(e, n)}>
                <span className="text-[10.5px] text-neutral-500 tabular-nums mr-2">{timeOf(n)}</span>
                {n.body.trim()}
              </li>
            ))}
          </ul>
        )}
      </div>
    );
  };

  const renderNote = (note: Note, i: number, sameSpeaker: boolean, gap: string) => {
    const isBot = note.author_kind === 'agent' || !note.author_user_id;
    const time = new Date(note.created_at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
    const name = note.author_name || 'Bot';

    if (!isBot) {
      return (
        <div
          key={note.id}
          className={`flex flex-col items-end ${gap}`}
          onContextMenu={(e) => onNoteContext(e, note)}
        >
          <div className="group relative max-w-[80%]">
            {noteMenu(note, 'right')}
            <div className="px-3.5 py-2 text-[14px] leading-relaxed select-text glass-bubble-user text-white">
              <Markdown text={note.body} />
            </div>
          </div>
          <span className="text-[10px] text-neutral-500 mt-1 pr-1">{time}</span>
        </div>
      );
    }

    return (
      <div key={note.id} className={`group relative ${gap}`} onContextMenu={(e) => onNoteContext(e, note)}>
        {!sameSpeaker && (
          <div className="flex items-center gap-2 text-[12px] mb-1">
            <span className="font-semibold text-neutral-100">{name}</span>
            <span className="text-[10px] text-neutral-500">{time}</span>
          </div>
        )}
        {(() => {
          const { questions, rest } = questionsIn(note.body);
          const bot = roomBots.find(
            (b) => b.agent.id === note.author_agent_id || b.agent.name === note.author_name
          )?.agent;
          // Only recent questions get answer boxes; old ones are history.
          const recent = i >= notes.length - 12;
          return (
            <>
              <Markdown text={rest} className="text-[14px] leading-relaxed text-neutral-200 select-text" />
              {questions.length > 0 && recent && onSend && (
                <QuestionBoxes
                  questions={questions}
                  showText={rest !== note.body}
                  botName={name}
                  onAnswer={(q, a) =>
                    onSend(`${bot?.handle && isGroup ? `@${bot.handle} ` : ''}${q}
${a}`)
                  }
                />
              )}
            </>
          );
        })()}
        {note.cards?.map((card, n) =>
          card?.type === 'app_record_card' && card.record_id ? (
            <AppRecordCard
              key={`${note.id}:card:${n}`}
              card={card}
              app={apps?.find((a) => a.slug === card.app_slug)}
              onOpen={onOpenRecord}
            />
          ) : null
        )}
        {note.actions && note.actions.length > 0 && onAction && (
          <div className="flex flex-wrap gap-1.5 mt-2">
            {note.actions.map((action, n) => {
              const key = `${note.id}:${n}`;
              const done = pressed.includes(key);
              return (
                <button
                  key={key}
                  type="button"
                  disabled={done}
                  title={action.message}
                  onClick={() => {
                    if (action.kind === 'send' || action.kind === 'forget') setPressed((p) => [...p, key]);
                    onAction(action);
                  }}
                  className="h-7 px-3 rounded-full border border-white/15 text-[12px] text-neutral-200 hover:text-white hover:border-white/30 hover:bg-white/[0.05] transition-colors disabled:opacity-40 disabled:cursor-default"
                >
                  {done
                    ? action.kind === 'forget'
                      ? t('Forgotten')
                      : t('Sent')
                    : action.kind === 'allow_private'
                    ? t('Use the owner’s Gmail and Calendar here')
                    : action.label}
                </button>
              );
            })}
          </div>
        )}
        {/* Under the end of a reply (a bot's run of messages is one
            reply): copy, read aloud, and a menu with feedback. */}
        {(() => {
          const next = notes[i + 1];
          const runContinues =
            !!next && (next.author_kind === 'agent' || !next.author_user_id) && next.author_name === note.author_name;
          return runContinues ? null : (
            <ReplyActions
              noteId={note.id}
              text={note.body}
              botName={name}
              onDelete={onDeleteNote ? () => onDeleteNote(note) : undefined}
              // The newest reply always shows them; older ones on hover.
              className={
                i === notes.length - 1
                  ? ''
                  : '[@media(hover:hover)]:opacity-0 group-hover:opacity-100 focus-within:opacity-100 transition-opacity'
              }
            />
          );
        })()}
      </div>
    );
  };

  const emptyState = isGuest ? (
    <div className="w-full max-w-md flex flex-col items-center gap-4">
      <div className="space-y-1.5">
        <div className="text-base font-semibold text-white tracking-tight">{t('An office run by AI bots')}</div>
        <div className="text-xs text-neutral-400 leading-relaxed">
          {t('Tell it what your business needs. Bots answer customers, keep track of leads and invoices, and ask you before anything important goes out.')}
        </div>
      </div>
      {onUseExample && (
        <div className="w-full space-y-2">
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
      <GuestActions onAuth={onOpenAuth} />
    </div>
  ) : !thread ? (
    <>
      <div className="text-sm font-medium text-neutral-300">{t('No rooms yet')}</div>
      <div className="text-xs text-neutral-400 max-w-sm mt-1">
        {t('Add a bot with + next to an office, or set up an office for your business.')}
      </div>
      <button
        onClick={onOpenOnboard}
        className="mt-4 px-4 py-2 rounded-full bg-accent text-accent-fg text-xs font-semibold hover:bg-accent/90 transition-colors"
      >
        {t('Set up office')}
      </button>
    </>
  ) : isGroup ? (
    <>
      <div className="text-sm font-medium text-neutral-300">{t('Talk to your whole team')}</div>
      <div className="text-xs text-neutral-400 max-w-sm mt-1">
        {t('Write what you need. The Architect hands it to the right bot, and every bot sees the same conversation. To talk to one bot directly, mention it with @name, or open its room.')}
      </div>
    </>
  ) : session ? (
    <>
      <div className="text-sm font-medium text-neutral-300">{t('No messages in this session yet')}</div>
      <div className="text-xs text-neutral-400 max-w-sm mt-1">{t('Write below to reply in this session.')}</div>
    </>
  ) : thread.title === '#assistant' ? (
    <>
      <div className="text-sm font-medium text-neutral-300">{t('Ask your Assistant anything')}</div>
      <div className="text-xs text-neutral-400 max-w-sm mt-1">
        {t('Questions, writing, plans or code. No setup needed.')}
      </div>
    </>
  ) : (
    <>
      <div className="text-sm font-medium text-neutral-300">{t('No messages yet')}</div>
      <div className="text-xs text-neutral-400 max-w-sm mt-1">
        {t('Ask your bots below to research leads, schedule videos, generate invoices, or review proposals.')}
      </div>
    </>
  );

  // An open session's header: back to the list, its title, who and where
  // from, its state, and search.
  const stateTone: Record<SessionRow['state'], string> = {
    needs_you: 'bg-amber-400 text-black',
    working: 'border border-white/15 text-neutral-200',
    failed: 'border border-red-400/50 text-red-300',
    done: 'border border-white/10 text-neutral-400',
  };
  const closeSearch = () => {
    setSearchOpen(false);
    setSearchText('');
    setFound(null);
  };
  const sessionHeader = session ? (
    <div className="panel-header gap-2 pl-2.5 pr-3.5 sm:pr-4 border-b border-white/[0.08]">
      <button
        type="button"
        onClick={onCloseSession}
        aria-label={t('Back to sessions')}
        title={t('Back to sessions')}
        className="w-8 h-8 rounded-[10px] flex items-center justify-center flex-shrink-0 text-neutral-400 hover:text-white hover:bg-white/[0.06] transition-colors"
      >
        <ChevronLeft className="w-[18px] h-[18px]" aria-hidden="true" />
      </button>
      <div className="min-w-0 flex-1">
        <h2 className="text-[15px] font-semibold text-white tracking-tight truncate leading-tight">{session.title}</h2>
        <div className="text-[10.5px] leading-tight text-neutral-400 truncate">
          {[
            session.bot_name || t('You'),
            session.source ? t('from {source}', { source: session.source }) : null,
            session.note_count === 1 ? t('1 message') : t('{n} messages', { n: session.note_count }),
          ]
            .filter(Boolean)
            .join(' · ')}
        </div>
      </div>
      <span
        className={`h-[26px] px-2.5 rounded-full text-[11.5px] font-semibold flex items-center flex-shrink-0 whitespace-nowrap ${
          stateTone[session.state]
        }`}
      >
        {t(STATE_LABELS[session.state])}
      </span>
      {onSearchSession && (
        <button
          type="button"
          aria-label={t('Search in this session')}
          title={t('Search in this session')}
          aria-pressed={searchOpen}
          onClick={() => (searchOpen ? closeSearch() : setSearchOpen(true))}
          className={`w-[30px] h-[30px] rounded-full border flex items-center justify-center flex-shrink-0 transition-colors ${
            searchOpen ? 'border-white/30 text-white' : 'border-white/10 text-neutral-400 hover:text-white hover:border-white/20'
          }`}
        >
          <Search className="w-3.5 h-3.5" aria-hidden="true" />
        </button>
      )}
    </div>
  ) : null;
  const searchBar =
    session && searchOpen ? (
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void runSearch();
        }}
        className="flex-shrink-0 flex items-center gap-2 px-4 py-1.5 border-b border-white/[0.08]"
      >
        <Search className="w-3.5 h-3.5 text-neutral-500 flex-shrink-0" aria-hidden="true" />
        <input
          autoFocus
          value={searchText}
          onChange={(e) => setSearchText(e.target.value)}
          placeholder={t('Search this session…')}
          aria-label={t('Search in this session')}
          maxLength={200}
          className="flex-1 min-w-0 h-8 bg-transparent text-[13px] text-white outline-none placeholder-neutral-500 select-text"
        />
        {found !== null && (
          <span className="text-[11.5px] text-neutral-500 whitespace-nowrap">
            {found.length === 1 ? t('1 found') : t('{n} found', { n: found.length })}
          </span>
        )}
        <button
          type="button"
          onClick={closeSearch}
          aria-label={t('Close search')}
          className="w-7 h-7 rounded-full flex items-center justify-center text-neutral-400 hover:text-white hover:bg-white/[0.06] flex-shrink-0"
        >
          <X className="w-3.5 h-3.5" aria-hidden="true" />
        </button>
      </form>
    ) : null;
  const searchResults =
    found === null ? null : found.length === 0 ? (
      <div className="flex-1 flex items-center justify-center text-sm text-neutral-400">
        {searching ? t('Loading…') : t('Nothing found in this session')}
      </div>
    ) : (
      <div className="space-y-5">
        {found.map((n) => (
          <div key={n.id} onContextMenu={(e) => onNoteContext(e, n)}>
            <div className="flex items-center gap-2 text-[12px] mb-1">
              <span className="font-semibold text-neutral-100">{n.author_name || 'Bot'}</span>
              <span className="text-[10px] text-neutral-500">
                {dayLabel(n.created_at, t('Today'), t('Yesterday'))} {timeOf(n)}
              </span>
            </div>
            <Markdown text={n.body} className="text-[14px] leading-relaxed text-neutral-200 select-text" />
          </div>
        ))}
      </div>
    );

  return (
    <div
      className="w-full h-full flex flex-col justify-between relative overflow-hidden select-none"
      onDragEnter={(e) => {
        if (onDropFiles && carriesFiles(e)) {
          e.preventDefault();
          setDropping(true);
        }
      }}
      onDragOver={(e) => {
        if (onDropFiles && carriesFiles(e)) {
          e.preventDefault();
          e.dataTransfer.dropEffect = 'copy';
        }
      }}
      onDragLeave={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDropping(false);
      }}
      onDrop={(e) => {
        if (!onDropFiles || !carriesFiles(e)) return;
        e.preventDefault();
        setDropping(false);
        onDropFiles(Array.from(e.dataTransfer.files));
      }}
    >
      {contextMenu.menu}
      {dropping && (
        <div
          role="status"
          className="absolute inset-2 z-40 rounded-2xl border-2 border-dashed border-white/40 bg-black/60 backdrop-blur-sm flex flex-col items-center justify-center gap-1 pointer-events-none"
        >
          <div className="text-sm font-semibold text-white">{t('Drop files to add them')}</div>
          <div className="text-xs text-neutral-300">{t('PDF, Word, text, CSV or HTML. Your bots can read them.')}</div>
        </div>
      )}
      {/* Room header: the room, and who answers here with which AI. An
          open session has its own header instead. */}
      {sessionHeader ?? (
      <div className="panel-header justify-between gap-2 sm:gap-3 px-4 sm:px-5 border-b border-white/[0.08]">
        <div className="flex items-center gap-2 min-w-0 flex-1">
          {thread && !isGroup && roomBots.length > 0 && (
            <span className="flex -space-x-1.5 flex-shrink-0" aria-hidden="true">
              {roomBots.slice(0, 3).map(({ agent }) => (
                <BotAvatar key={agent.id} name={agent.name} id={agent.id} size={22} />
              ))}
            </span>
          )}
          <div className="min-w-0">
            <h2 className="text-[15px] font-semibold text-white tracking-tight truncate leading-tight">{channelTitle}</h2>
            {/* A bot's room: which AI it answers with, small, under its name.
                (An office's room has several bots; its title stands alone.) */}
            {thread && !isGroup && roomBots.length > 0 && (
              <button
                type="button"
                onClick={() => onOpenBot?.(roomBots[0].agent)}
                title={t('{bot} answers with {model}. Change it in its settings.', {
                  bot: roomBots[0].agent.name,
                  model: roomBots[0].model,
                })}
                className="block max-w-full truncate text-left text-[10.5px] leading-tight text-neutral-400 hover:text-white transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/40 rounded"
              >
                {roomBots[0].model}
                {roomBots.length > 1 ? ` · +${roomBots.length - 1}` : ''}
              </button>
            )}
          </div>
        </div>

        {thread && (
          <div className="flex items-center gap-1.5 flex-shrink-0">
            {isGroup && roomBots.length > 0 && (
              <button
                onClick={onOpenTeam}
                title={t('The bots of this office')}
                aria-label={roomBots.length === 1 ? t('1 bot') : t('{n} bots', { n: roomBots.length })}
                className="h-7 px-2.5 rounded-full border border-white/10 text-[11.5px] text-neutral-300 hover:text-white hover:border-white/20 transition-colors flex-shrink-0 flex items-center gap-1"
              >
                {/* Phones: an icon and the number, so the office's name fits. */}
                <Users className="w-3 h-3 text-neutral-500 sm:hidden" aria-hidden="true" />
                <span className="sm:hidden">{roomBots.length}</span>
                <span className="hidden sm:inline">
                  {roomBots.length === 1 ? t('1 bot') : t('{n} bots', { n: roomBots.length })}
                </span>
              </button>
            )}
            {spend && (
              <button
                onClick={onOpenSpend}
                title={
                  spend.cap
                    ? `${t("Spent this month of this office's monthly cap.")} ${
                        spend.reached ? t('Paid work is stopped until you raise it or the 1st.') : t('Click to change the cap.')
                      }`
                    : t('Spent this month. Click to set a monthly cap.')
                }
                className={`h-7 px-2.5 rounded-full text-[11.5px] flex items-center gap-1.5 flex-shrink-0 transition-colors border ${
                  spend.reached
                    ? 'border-red-400/50 text-white'
                    : spend.cap && spend.spent >= spend.cap * 0.8
                    ? 'border-amber-400/50 text-neutral-200'
                    : 'border-white/10 text-neutral-300 hover:text-white hover:border-white/20'
                }`}
              >
                {spend.reached && <span className="w-1.5 h-1.5 rounded-full bg-red-400" aria-hidden="true" />}
                <Zap className="w-3 h-3 text-neutral-500" aria-hidden="true" />
                <span className="font-medium whitespace-nowrap">
                  {spend.cap
                    ? t('{spent}/{cap} cr/mo', { spent: formatCredits(spend.spent), cap: formatCredits(spend.cap) })
                    : t('{spent} cr/mo', { spent: formatCredits(spend.spent) })}
                </span>
                {spend.reached && <span className="sr-only">{t('Cap reached')}</span>}
              </button>
            )}
            {onToggleRun && (
              <button
                onClick={onToggleRun}
                title={paused ? t("Run: let this office's bots work again") : t("Stop: this office's bots start no new work")}
                aria-label={paused ? t('Run the office') : t('Stop the office')}
                aria-pressed={!paused}
                className={`h-7 flex items-center justify-center gap-1.5 rounded-full text-[11.5px] font-medium transition-colors flex-shrink-0 ${
                  paused
                    ? 'px-2.5 bg-accent text-accent-fg hover:bg-accent/90'
                    : 'w-7 sm:w-auto sm:px-2.5 border border-white/10 text-neutral-300 hover:text-white hover:border-white/20'
                }`}
              >
                {paused ? <Play className="w-3 h-3 fill-current" /> : <Square className="w-2.5 h-2.5 fill-current" />}
                {/* A running office's Stop is an icon on phones; Run keeps its word. */}
                <span className={paused ? '' : 'hidden sm:inline'}>{paused ? t('Run') : t('Stop')}</span>
              </button>
            )}
          </div>
        )}
      </div>
      )}
      {searchBar}

      {thread && paused && (
        // Theme colours only (white/neutral follow light and dark themes),
        // so the notice stays readable in every theme.
        <div
          role="status"
          className="flex-shrink-0 px-5 py-2 flex items-center gap-2 text-[12px] text-neutral-300 bg-white/[0.04] border-b border-white/10"
        >
          <Square className="w-2.5 h-2.5 fill-current text-neutral-500 flex-shrink-0" />
          <span>
            <span className="font-medium text-white">{t('This office is stopped.')}</span>{' '}
            {t("Its bots won't answer or start work until you press Run.")}
          </span>
        </div>
      )}

      {/* Message stream: one centred column, like a chat assistant. Your
          messages are right-aligned bubbles; a bot's words are plain text
          under its name, using the whole column. */}
      {sessionList && !session && thread && !isGuest ? (
        sessionList
      ) : (
      <div ref={listRef} className="flex-1 min-h-0 overflow-y-auto [overflow-anchor:none]" onScroll={onListScroll}>
        <div className="max-w-3xl mx-auto px-5 py-5 min-h-full flex flex-col">
          {searchResults ? (
            searchResults
          ) : (notes.length === 0 && !sessionApproval && (ready || !session)) || isGuest || !thread ? (
            <div className="flex-1 flex flex-col items-center justify-center text-center p-6 text-neutral-500">
              {emptyState}
            </div>
          ) : !ready ? null : (
            <>
              {hasEarlier && onLoadEarlier && (
                <div className="flex justify-center mb-4">
                  <button
                    type="button"
                    onClick={() => void loadEarlier()}
                    disabled={loadingEarlier}
                    className="h-7 px-3 rounded-full border border-white/10 bg-white/[0.04] text-[12px] text-neutral-300 hover:text-white hover:border-white/20 transition-colors disabled:opacity-50"
                  >
                    {loadingEarlier
                      ? t('Loading…')
                      : earlierCount === 1
                      ? t('1 earlier message · Load earlier')
                      : earlierCount
                      ? t('{n} earlier messages · Load earlier', { n: earlierCount })
                      : t('Load earlier')}
                  </button>
                </div>
              )}
              {items.map((item, k) => {
                const first = item.kind === 'steps' ? item.notes[0] : item.note;
                const prevItem = items[k - 1];
                const prevLast = prevItem ? (prevItem.kind === 'steps' ? prevItem.notes[prevItem.notes.length - 1] : prevItem.note) : null;
                const newDay = !prevLast || dayKey(prevLast.created_at) !== dayKey(first.created_at);
                const newLine = newLineAt >= 0 && notes[newLineAt]?.id === first.id;
                const divided = newDay || newLine;
                // A run of messages from the same bot shows its name once.
                const sameSpeaker =
                  !divided &&
                  prevItem?.kind === 'note' &&
                  isBotNote(first) &&
                  isBotNote(prevItem.note) &&
                  prevItem.note.author_name === first.author_name;
                const sameBot = !divided && !!prevLast && isBotNote(prevLast) && prevLast.author_name === first.author_name;
                const gap = k === 0 || divided ? '' : sameSpeaker || (item.kind === 'steps' && sameBot) ? 'mt-1.5' : 'mt-6';
                return (
                  <React.Fragment key={item.kind === 'steps' ? `steps:${first.id}` : first.id}>
                    {newDay && (
                      <div role="separator" className={`flex items-center gap-3 text-[11px] text-neutral-500 ${k === 0 ? 'mb-4' : 'my-5'}`}>
                        <span className="flex-1 h-px bg-white/[0.08]" />
                        <span>{dayLabel(first.created_at, t('Today'), t('Yesterday'))}</span>
                        <span className="flex-1 h-px bg-white/[0.08]" />
                      </div>
                    )}
                    {newLine && (
                      <div
                        role="separator"
                        aria-label={t('New messages')}
                        className={`flex items-center gap-3 text-[11px] font-semibold text-amber-300 ${newDay ? 'mb-4' : 'my-5'}`}
                      >
                        <span className="flex-1 h-px bg-amber-400/50" />
                        <span>{t('New')}</span>
                        <span className="flex-1 h-px bg-amber-400/50" />
                      </div>
                    )}
                    <div data-note={first.id}>
                      {item.kind === 'steps'
                        ? renderSteps(item.notes, gap)
                        : renderNote(item.note, item.i, sameSpeaker, gap)}
                    </div>
                  </React.Fragment>
                );
              })}
              {/* The approval this session waits on, as in Approvals. */}
              {sessionApproval && sessionApproval.status === 'pending' && onDecideApproval && (
                <div className={items.length > 0 ? 'mt-6' : ''}>
                  <ApprovalCard approval={sessionApproval} onDecide={onDecideApproval} />
                </div>
              )}
            </>
          )}
        </div>
      </div>
      )}

      {showLimit && (
        <div
          role="status"
          className="flex-shrink-0 mx-3 mb-2 px-3.5 py-2.5 rounded-xl border border-amber-500/30 bg-amber-950/40 text-amber-100 text-xs flex items-center gap-3"
        >
          <Zap className="w-4 h-4 text-amber-400 flex-shrink-0" />
          <div className="flex-1 min-w-0">
            <div className="font-semibold">
              {creditLimit === 'daily' ? "You've reached today's AI credit limit" : "Your plan's AI credits are used up"}
            </div>
            <div className="text-[11px] text-amber-200/80">
              {creditLimit === 'daily'
                ? 'Bots using the platform AI resume tomorrow. Upgrade for a higher limit, or use your own OpenRouter key now.'
                : 'Bots using the platform AI are paused. Upgrade your plan, or use your own OpenRouter key now.'}
            </div>
          </div>
          {upgradeUrl && (
            <a
              href={upgradeUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="px-3 py-1.5 rounded-full bg-accent text-accent-fg font-semibold hover:bg-accent/90 transition-colors flex-shrink-0"
            >
              Upgrade
            </a>
          )}
          {onUseOwnKey && (
            <button
              onClick={onUseOwnKey}
              className="px-3 py-1.5 rounded-full bg-white/10 hover:bg-white/15 text-white transition-colors flex-shrink-0"
            >
              Use my own key
            </button>
          )}
          <button
            onClick={() => setLimitDismissed(creditLimit ?? null)}
            aria-label="Dismiss"
            className="opacity-60 hover:opacity-100 flex-shrink-0"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}

      {/* Composer, level with the sidebar's account row */}
      <div className="panel-footer !h-auto min-h-[66px] px-3 py-2.5 justify-center">
        {bottomDock}
      </div>
    </div>
  );
};
