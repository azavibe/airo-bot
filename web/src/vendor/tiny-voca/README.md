# tiny-voca (vendored)

The browser build of [tiny-voca](https://github.com/n4ze3m/tiny-voca), a
4.5M-parameter English text-to-speech model, copied unchanged from its `js/`
folder at commit `61b258f` (25 November 2026): `tiny-voca.js` (the model),
`text.js` (sentences) and `dizione/` (the phonemizer). Apache License 2.0,
code and weights; see `LICENSE`.

`utils/vocaWorker.ts` runs it in a Web Worker. The model file it reads
(`gguf/tiny-voca-js.gguf`, about 8 MB) is downloaded from Hugging Face on
first use and kept in the browser's Cache API.

To update: copy the same files from a newer commit, change the commit above,
and check that `npm run build` passes and a sentence still speaks.
