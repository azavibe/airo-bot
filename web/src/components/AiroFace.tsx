import React, { useEffect, useState } from 'react';

// Airo's face: two eyes and a mouth on a soft panel, drawn in the accent
// colour so it follows the theme. It shows what Airo is doing instead of
// a spinner: it blinks now and then, looks down at the message bar while
// someone types, looks around while it thinks, talks while it reads a reply
// aloud and smiles when something is done. With reduced motion it keeps
// the same expressions but holds still.

export type AiroMood = 'idle' | 'listening' | 'thinking' | 'speaking' | 'happy';

function useReducedMotion(): boolean {
  const [reduced, setReduced] = useState(() =>
    typeof window !== 'undefined' && !!window.matchMedia?.('(prefers-reduced-motion: reduce)').matches
  );
  useEffect(() => {
    const query = window.matchMedia?.('(prefers-reduced-motion: reduce)');
    if (!query) return;
    const change = () => setReduced(query.matches);
    query.addEventListener?.('change', change);
    return () => query.removeEventListener?.('change', change);
  }, []);
  return reduced;
}

/** Blinks at a random moment every few seconds (never with reduced motion). */
function useBlink(enabled: boolean): boolean {
  const [closed, setClosed] = useState(false);
  useEffect(() => {
    if (!enabled) return;
    let timer = 0;
    const next = () => {
      timer = window.setTimeout(() => {
        setClosed(true);
        timer = window.setTimeout(() => {
          setClosed(false);
          next();
        }, 130);
      }, 2400 + Math.random() * 3600);
    };
    next();
    return () => window.clearTimeout(timer);
  }, [enabled]);
  return closed;
}

// Where the eyes look, in viewBox units.
const LOOK: Record<AiroMood, [number, number]> = {
  idle: [0, 0],
  listening: [0, 5],
  thinking: [-5, -4],
  speaking: [0, 0],
  happy: [0, -1],
};

export const AiroFace: React.FC<{ mood: AiroMood; size?: number; className?: string }> = ({
  mood,
  size = 96,
  className = '',
}) => {
  const reduced = useReducedMotion();
  const blink = useBlink(!reduced && mood !== 'happy');
  const [dx, dy] = LOOK[mood];
  const height = Math.round(size * 0.66);
  const move = reduced ? '' : 'transition-transform duration-300 ease-out';
  // Glow only where it can be seen; a tiny face stays crisp.
  const glow = size >= 48 ? { filter: 'drop-shadow(0 0 6px rgb(var(--c-accent) / 0.55))' } : undefined;

  return (
    <div
      aria-hidden="true"
      className={`relative flex-shrink-0 rounded-[30%] bg-white/[0.05] border border-white/10 ${className}`}
      style={{ width: size, height }}
    >
      <svg viewBox="0 0 120 80" width="100%" height="100%" className="text-accent overflow-visible">
        <g
          className={`${move} ${mood === 'thinking' && !reduced ? 'airo-think' : ''}`}
          style={{ transform: `translate(${dx}px, ${dy}px)`, transformOrigin: '60px 34px', ...glow }}
        >
          {mood === 'happy' ? (
            <g fill="none" stroke="currentColor" strokeWidth="6" strokeLinecap="round">
              <path d="M30 38 Q40 24 50 38" />
              <path d="M70 38 Q80 24 90 38" />
            </g>
          ) : (
            <g fill="currentColor">
              {[34, 74].map((x) => (
                <rect
                  key={x}
                  x={x}
                  y={18}
                  width={12}
                  height={28}
                  rx={6}
                  className={reduced ? '' : 'transition-transform duration-100'}
                  style={{
                    transformBox: 'fill-box',
                    transformOrigin: 'center',
                    transform: `scaleY(${blink ? 0.12 : mood === 'listening' ? 1.08 : 1})`,
                  }}
                />
              ))}
            </g>
          )}
          {mood === 'speaking' ? (
            <rect
              x={51}
              y={56}
              width={18}
              height={7}
              rx={3.5}
              fill="currentColor"
              className={reduced ? '' : 'airo-talk'}
              style={{ transformBox: 'fill-box', transformOrigin: 'center' }}
            />
          ) : mood === 'happy' ? (
            <path d="M48 56 Q60 66 72 56" fill="none" stroke="currentColor" strokeWidth="5" strokeLinecap="round" />
          ) : (
            <rect x={53} y={58} width={14} height={4} rx={2} fill="currentColor" opacity={mood === 'thinking' ? 0.45 : 0.7} />
          )}
        </g>
      </svg>
    </div>
  );
};
