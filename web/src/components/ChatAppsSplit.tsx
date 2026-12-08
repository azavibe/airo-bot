import React, { useRef, useState } from 'react';
import { ChevronLeft, ChevronRight, GripHorizontal, LayoutGrid, MessageSquare } from 'lucide-react';
import { useT } from '../i18n';

// The chat and the apps side by side, next to the fixed left sidebar. They
// can trade places (drag a panel's grip onto the other, or click it): the
// apps may sit in the middle with the chat at the side. Whichever is at the
// right has a handle on the seam that folds it into a slim rail and back, so
// the other fills the space. The choice is remembered on this device.
// On a phone there is only the chat.

type Panel = 'chat' | 'apps';
const KEY = 'air.panelLayout';

interface Layout {
  swapped: boolean;
  sideHidden: boolean;
}

const load = (): Layout => {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? '{}');
    return { swapped: v.swapped === true, sideHidden: v.sideHidden === true };
  } catch {
    return { swapped: false, sideHidden: false };
  }
};

export const ChatAppsSplit: React.FC<{ chat: React.ReactNode; apps: React.ReactNode; className?: string }> = ({
  chat,
  apps,
  className = '',
}) => {
  const t = useT();
  const [layout, setLayout] = useState<Layout>(load);
  const [over, setOver] = useState<Panel | null>(null);
  const dragging = useRef<Panel | null>(null);

  const update = (next: Layout) => {
    setLayout(next);
    try {
      localStorage.setItem(KEY, JSON.stringify(next));
    } catch {
      // Not remembered after this visit.
    }
  };
  const swap = () => update({ ...layout, swapped: !layout.swapped });
  const toggleSide = () => update({ ...layout, sideHidden: !layout.sideHidden });

  const first: Panel = layout.swapped ? 'apps' : 'chat';
  const second: Panel = layout.swapped ? 'chat' : 'apps';
  const nodes: Record<Panel, React.ReactNode> = { chat, apps };
  const names: Record<Panel, string> = { chat: t('Chat'), apps: t('Apps') };

  const grip = (id: Panel) => (
    <button
      type="button"
      draggable
      onDragStart={(e) => {
        dragging.current = id;
        e.dataTransfer.effectAllowed = 'move';
        e.dataTransfer.setData('text/airo-panel', id);
      }}
      onDragEnd={() => {
        dragging.current = null;
        setOver(null);
      }}
      onClick={swap}
      aria-label={t('Swap the chat and the apps')}
      title={t('Drag onto the other panel, or click, to swap places')}
      className="hidden md:flex absolute top-0 left-1/2 -translate-x-1/2 z-20 h-3.5 w-12 items-center justify-center rounded-b-lg text-neutral-500 hover:text-white bg-white/0 hover:bg-white/10 opacity-0 hover:opacity-100 focus-visible:opacity-100 transition-opacity cursor-grab active:cursor-grabbing focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/40"
    >
      <GripHorizontal className="w-3.5 h-3.5" aria-hidden="true" />
    </button>
  );

  const dropTarget = (id: Panel) => ({
    onDragOver: (e: React.DragEvent) => {
      if (!dragging.current || dragging.current === id) return;
      e.preventDefault();
      if (over !== id) setOver(id);
    },
    onDragLeave: () => setOver((o) => (o === id ? null : o)),
    onDrop: (e: React.DragEvent) => {
      if (!dragging.current || dragging.current === id) return;
      e.preventDefault();
      dragging.current = null;
      setOver(null);
      swap();
    },
  });

  const panel = (id: Panel, side: boolean) => {
    const folded = side && layout.sideHidden;
    return (
      <div
        key={id}
        {...dropTarget(id)}
        className={`relative h-full min-h-0 min-w-0 ${
          // On a phone, the chat only.
          id === 'apps' ? 'hidden md:block' : 'block'
        } ${
          side
            ? folded
              ? 'md:flex-none md:w-11'
              : 'md:flex-none md:basis-[44%]'
            : 'flex-1 min-w-0'
        } transition-[flex-basis,width] duration-200`}
      >
        {/* The panel itself stays mounted when folded, so the chat keeps its
            draft and the apps their place. */}
        <div
          className={`glass-panel h-full min-h-0 overflow-hidden flex flex-col transition-shadow ${
            over === id ? 'ring-2 ring-white/40' : ''
          } ${folded ? 'md:hidden' : ''}`}
        >
          {nodes[id]}
        </div>
        {!folded && grip(id)}
        {folded && (
          <div className="hidden md:flex glass-panel h-full flex-col items-center pt-3 gap-3 text-neutral-400">
            <button
              type="button"
              onClick={toggleSide}
              aria-label={t('Show {name}', { name: names[id] })}
              title={t('Show {name}', { name: names[id] })}
              className="w-8 h-8 rounded-lg flex items-center justify-center hover:text-white hover:bg-white/10 transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/40"
            >
              {id === 'chat' ? <MessageSquare className="w-4 h-4" /> : <LayoutGrid className="w-4 h-4" />}
            </button>
          </div>
        )}
        {side && (
          <button
            type="button"
            onClick={toggleSide}
            aria-label={folded ? t('Show {name}', { name: names[id] }) : t('Hide {name}', { name: names[id] })}
            title={folded ? t('Show {name}', { name: names[id] }) : t('Hide {name}', { name: names[id] })}
            aria-expanded={!folded}
            className="hidden md:flex absolute -left-[13px] top-1/2 -translate-y-1/2 z-30 w-[22px] h-12 items-center justify-center rounded-full border border-white/15 bg-surface text-neutral-400 hover:text-white hover:border-white/30 shadow-lg transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/40"
          >
            {folded ? <ChevronLeft className="w-3.5 h-3.5" /> : <ChevronRight className="w-3.5 h-3.5" />}
          </button>
        )}
      </div>
    );
  };

  return (
    <div className={`flex gap-3.5 h-full min-h-0 ${className}`}>
      {panel(first, false)}
      {panel(second, true)}
    </div>
  );
};
