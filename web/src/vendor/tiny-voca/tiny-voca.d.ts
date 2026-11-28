// Types for the vendored plain-JS build (see README.md).
export interface GGUF {
  files: Record<string, Uint8Array>;
  tensors: Record<string, unknown>;
}
export function readGGUF(buffer: ArrayBuffer): GGUF;
export class TinyVoca {
  constructor(file: GGUF);
  voices: string[];
  config: { max_tokens: number; sample_rate: number; speakers: string[] };
  synthesize(
    ids: number[],
    stress: number[],
    options?: { voice?: string | number; speed?: number; seed?: number }
  ): { audio: Float32Array };
}
