# PDF samples

`samples/` holds PDF files of free programs. `samples.rs` says for each what
the reader has to give: the whole text, or the name of the rule that refuses
it. The program is the first part of the file name.

Every text in them is made up. No file comes from a person, a company or the
web. The files were written on 2026-12-25 by `make/make.sh` in the container of
`make/Dockerfile`, without a network:

```sh
docker build -t pdf-samples make
docker run --rm --network none --shm-size 512m -v "$PWD/make:/make:ro" -v "$PWD/samples:/out" pdf-samples bash /make/make.sh
```

A new run gives other bytes, because some programs write the time.

| Program | Version |
|---|---|
| Chromium | 156.0.8078.159 |
| Firefox ESR | 153.9.0 |
| wkhtmltopdf | 0.12.6 |
| WeasyPrint | 57.2 |
| dompdf | 2.0.3 |
| TCPDF | 6.6.2 |
| LibreOffice | 7.4.7 |
| Apache FOP | 2.8 |
| pdfTeX, XeTeX, LuaTeX | TeX Live 2022 |
| groff | 1.22.4 |
| cups-filters | 1.28.17 |
| Typst | 0.15.2 |
| ReportLab | 3.6.12 |
| cairo, through pycairo | 1.20.1 of pycairo |
| matplotlib | 3.6.3 |
| fpdf2 | 2.9.0 |
| PDFKit | 0.21.0 |
| jsPDF | 4.2.1 |
| pdf-lib | 1.17.1 |
| Ghostscript | 10.0.0, from the file of cairo |
| qpdf | 11.3.0, from the file of LibreOffice |
| MuPDF | 1.21.1, from the file of Typst |

The files embed parts of two fonts, whose licences allow it: DejaVu (its own free
licence) and Latin Modern (GUST Font License). Microsoft
Word and Adobe programs are not free and are not here.

What the refused samples are about:

- `*-white`: the amount is written in the colour of the page.
- `chromium-outlines`: the amount is a drawing. `chromium-baseline` is no refusal: small
  text beside large text on one line, where a gap was once lost.
- `reportlab-dark`: black on black. `reportlab-unseen`: drawn without a colour.
- `tcpdf-plain`: TCPDF adds an invisible line about itself to each file.
  `tcpdf-bare` is the same page without it.
- `matplotlib-plain`: letters outside Latin-1 are drawings and not text.
- `cups-text`, `groff-plain`: the font has no Turkish letters.
- `pdf-lib-times`: the file does not say how wide the letters are.
- `reportlab-form`, `qpdf-locked`: a filled field, and a password.
