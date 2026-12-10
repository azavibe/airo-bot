import { useSyncExternalStore } from 'react';

/** Whether a CSS media query matches now; follows changes (rotation,
 *  resizing the window). False where there is no window. */
export const useMedia = (query: string): boolean =>
  useSyncExternalStore(
    (onChange) => {
      const mq = typeof window !== 'undefined' ? window.matchMedia?.(query) : undefined;
      mq?.addEventListener('change', onChange);
      return () => mq?.removeEventListener('change', onChange);
    },
    () => (typeof window !== 'undefined' ? !!window.matchMedia?.(query).matches : false),
    () => false
  );

/** A phone-wide screen (below Tailwind's `sm`, 640px). Use it only where
 *  CSS alone can't decide, such as which items a menu lists. */
export const useNarrow = (): boolean => useMedia('(max-width: 639px)');
