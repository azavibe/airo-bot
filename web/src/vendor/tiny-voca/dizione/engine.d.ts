// Types for the vendored plain-JS build (see ../README.md).
import type { GGUF } from '../tiny-voca';
export class Phonemizer {
  phonemize(text: string): { ids: number[]; stress: number[]; symbols: string[] };
}
export function fromGGUF(file: GGUF): Promise<Phonemizer>;
