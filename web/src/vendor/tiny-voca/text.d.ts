// Types for the vendored plain-JS build (see README.md).
import type { Phonemizer } from './dizione/engine';
export interface Utterance {
  ids: number[];
  stress: number[];
  phonemes: string;
}
export function utterancesOf(text: string, phonemizer: Phonemizer, limit: number): Utterance[];
export function limited(audio: Float32Array): Float32Array;
export function wav(audio: Float32Array, rate: number): ArrayBuffer;
