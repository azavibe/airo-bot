// tiny-voca (vendor/tiny-voca): a small English voice, run in this worker
// so making speech never freezes the page. It speaks the same protocol as
// voiceWorker.ts: "load" (with download progress), then "speak", which
// answers with one WAV blob for the text, sentence by sentence inside.

import { readGGUF, TinyVoca } from '../vendor/tiny-voca/tiny-voca.js';
import { fromGGUF, type Phonemizer } from '../vendor/tiny-voca/dizione/engine.js';
import { utterancesOf, limited, wav } from '../vendor/tiny-voca/text.js';

/** The file the vendored code reads (about 8 MB).
 * TODO(air): pinned to the model repo's main branch, as Kokoro is; a commit
 * would guard against a file the vendored code can't read, but Hugging Face
 * wasn't reachable to look one up. Serving it from our own origin would also
 * drop the third-party request, at the cost of 8 MB in the image. */
export const VOCA_URL = 'https://huggingface.co/n4ze3m/tiny-voca/resolve/main/gguf/tiny-voca-js.gguf';
const CACHE = 'tiny-voca-v1';

let voca: TinyVoca | null = null;
let phonemizer: Phonemizer | null = null;
let loading: Promise<void> | null = null;

const post = (m: Record<string, unknown>) => (self as unknown as Worker).postMessage(m);

/** The model file: from the browser cache, or downloaded with progress. */
async function download(): Promise<ArrayBuffer> {
  let cache: Cache | null = null;
  try {
    cache = await caches.open(CACHE);
    const hit = await cache.match(VOCA_URL);
    if (hit) return await hit.arrayBuffer();
  } catch {
    // No Cache API (some private windows): download every time.
  }
  const res = await fetch(VOCA_URL);
  if (!res.ok || !res.body) throw new Error(`Couldn't download the voice (${res.status}).`);
  const total = Number(res.headers.get('content-length')) || 8_000_000;
  const reader = res.body.getReader();
  const parts: Uint8Array[] = [];
  let loaded = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    parts.push(value);
    loaded += value.length;
    post({ type: 'progress', file: 'tiny-voca', loaded, total: Math.max(total, loaded) });
  }
  const bytes = new Uint8Array(loaded);
  let at = 0;
  for (const p of parts) {
    bytes.set(p, at);
    at += p.length;
  }
  try {
    await cache?.put(VOCA_URL, new Response(bytes.slice().buffer));
  } catch {
    // Not cached; it downloads again next time.
  }
  return bytes.buffer;
}

function load(): Promise<void> {
  if (voca && phonemizer) return Promise.resolve();
  loading ??= (async () => {
    const file = readGGUF(await download());
    voca = new TinyVoca(file);
    phonemizer = await fromGGUF(file);
  })().catch((err) => {
    loading = null;
    throw err;
  });
  return loading;
}

/** One WAV for the text: each sentence made and joined. */
function speak(text: string, voice: string, speed: number): Blob {
  if (!voca || !phonemizer) throw new Error('The voice is not loaded.');
  const name = voca.voices.includes(voice) ? voice : voca.voices[0];
  const utterances = utterancesOf(text, phonemizer, voca.config.max_tokens - 12);
  if (!utterances.length) throw new Error('This voice only reads English.');
  const chunks = utterances.map(
    ({ ids, stress }, seed) => voca!.synthesize(ids, stress, { voice: name, speed, seed }).audio
  );
  const whole = new Float32Array(chunks.reduce((n, c) => n + c.length, 0));
  chunks.reduce((at, c) => (whole.set(c, at), at + c.length), 0);
  return new Blob([wav(limited(whole), voca.config.sample_rate)], { type: 'audio/wav' });
}

self.onmessage = async (event: MessageEvent) => {
  const msg = event.data ?? {};
  try {
    if (msg.type === 'load') {
      await load();
      post({ type: 'done', id: msg.id, result: null });
    } else if (msg.type === 'speak') {
      await load();
      // Faster than real time on one thread, so a sentence-sized piece is
      // made well before the previous one finishes playing.
      post({ type: 'done', id: msg.id, result: speak(String(msg.text ?? ''), String(msg.voice ?? ''), Number(msg.speed) || 1) });
    }
  } catch (err) {
    post({ type: 'error', id: msg.id, message: err instanceof Error ? err.message : String(err) });
  }
};

export {};
