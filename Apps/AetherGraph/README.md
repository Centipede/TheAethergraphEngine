## System dependencies

On Debian/Ubuntu, install OpenSSL development headers (needed by openssl-sys) before building:

```bash
sudo apt update
sudo apt install pkg-config libssl-dev
```

### Tesseract, for local OCR (optional)

Recognition runs either through a locally installed Tesseract or through the
OCR microservice, whichever is chosen in Settings. Only the local route needs
anything installed here; if you use the microservice, skip this.

```bash
sudo apt install tesseract-ocr
sudo apt install tesseract-ocr-dan     # one package per language you scan
```

`tesseract --list-langs` shows what is installed and where the language data
lives. Settings takes the path to the binary — leave it blank to use whatever
`tesseract` resolves to on the path — and reports the version and the languages
it found, so a missing install shows up there rather than on the first scan.

AetherGraph runs Tesseract as a straight command. To run it under Docker, or on
another machine, use the OCR microservice in `Apps/OcrMicroService/` and
configure the invocation there.

### PDFium, for PDF import (optional)

Importing pages from a PDF needs the PDFium shared library. Everything else
works without it: when the library is missing the Ingestor simply shows its
"Append/Insert from PDF" buttons disabled, with the reason.

It is one file, and it is not packaged by Debian or Ubuntu, so fetch it from
[bblanchon/pdfium-binaries](https://github.com/bblanchon/pdfium-binaries):

```bash
curl -L -o pdfium.tgz \
  https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/8125/pdfium-linux-x64.tgz
mkdir -p pdfium && tar -xzf pdfium.tgz -C pdfium
cp pdfium/lib/libpdfium.so .      # next to the aethergraph executable
```

**Use the `chromium/8125` release.** The `pdfium_8125` feature in `Cargo.toml`
pins the API these bindings expect; a library older than that is missing
symbols and will not load. Both must move together.

Use the plain `pdfium-*.tgz` archives, not the `pdfium-v8-*` ones: the build
flags have to match the crate's features, and V8 and XFA are off here.

The server looks for the library in this order:

1. `PDFIUM_LIB_PATH` (a directory, or the library file itself)
2. the **PDFium library path** set in Settings
3. the directory holding the executable
4. the current directory, then the system library path

`libpdfium.so` is gitignored, so it will not be committed by accident.

Note that the library is bound once per process, so **changing the path in
Settings takes effect when the server restarts**, not immediately. PDFium's
initialiser runs once and is never torn down, so rebinding a live instance is
not safe.

PDFium is BSD-3-Clause; if you redistribute the library, carry the `licenses/`
directory from the archive with it.
