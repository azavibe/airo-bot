// Files for the chat and the office's documents: what can be read, how big,
// and how one is added to an office (POST /api/offices/:id/documents). The
// server reads PDF, Word (.docx), text, Markdown, CSV and HTML files; a
// document is then something the office's bots can search and use.

export const ACCEPT = '.pdf,.docx,.txt,.md,.markdown,.csv,.tsv,.html,.htm';
export const MAX_FILE_BYTES = 8 * 1024 * 1024;
/** Files that can go with one message. */
export const MAX_ATTACHMENTS = 5;

const READABLE = ['pdf', 'docx', 'txt', 'md', 'markdown', 'csv', 'tsv', 'html', 'htm', 'text'];

const extensionOf = (name: string) => (name.split('.').pop() ?? '').toLowerCase();

export const isPicture = (file: File) =>
  file.type.startsWith('image/') || ['png', 'jpg', 'jpeg', 'gif', 'webp', 'heic', 'bmp', 'svg'].includes(extensionOf(file.name));

/** Why a file can't be added, or null when it can. */
export function whyNotReadable(file: File): string | null {
  if (isPicture(file)) {
    return 'Pictures can’t be read yet. Add a PDF, Word, text, CSV or HTML file.';
  }
  if (!READABLE.includes(extensionOf(file.name))) {
    return `“${file.name}” can’t be read. Add a PDF, Word (.docx), text, Markdown, CSV or HTML file.`;
  }
  if (file.size > MAX_FILE_BYTES) {
    return `“${file.name}” is too big. Files are at most 8 MB.`;
  }
  return null;
}

export const toBase64 = (buf: ArrayBuffer): string => {
  const bytes = new Uint8Array(buf);
  let binary = '';
  for (let i = 0; i < bytes.length; i += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  }
  return btoa(binary);
};

/** A short, printable fingerprint of what is being added, so a double
 *  click or a retry adds it once (idempotency keys are at most 128
 *  printable characters). */
export const fingerprint = (...parts: (string | number)[]): string => {
  let h1 = 0x811c9dc5;
  let h2 = 0x01000193;
  for (const ch of parts.join('\u0000')) {
    const c = ch.codePointAt(0) ?? 0;
    h1 = Math.imul(h1 ^ c, 0x01000193) >>> 0;
    h2 = Math.imul(h2 + c, 0x5bd1e995) >>> 0;
  }
  return `${h1.toString(16)}${h2.toString(16)}`;
};

/** Adds a file to an office's documents; resolves with the document's title. */
export async function addDocument(officeId: string, file: File): Promise<string> {
  const content = toBase64(await file.arrayBuffer());
  let res: Response;
  try {
    res = await fetch(`/api/offices/${officeId}/documents`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
      body: JSON.stringify({
        filename: file.name,
        content_base64: content,
        idempotency_key: `file:${fingerprint(file.name, file.size, file.lastModified)}`,
      }),
    });
  } catch {
    throw new Error('Could not reach Airobot. Check your connection and try again.');
  }
  const data = await res.json().catch(() => null);
  if (res.status === 413) throw new Error('That file is too big. Files are at most 8 MB.');
  if (!res.ok) throw new Error(data?.error || 'That did not work. Please try again.');
  return (data?.document?.title as string | undefined) ?? file.name;
}
