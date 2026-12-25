#!/bin/bash
# Writes the samples into /out. Every text in them is made up.
set -u
out=/out
work=$(mktemp -d)
cd "$work"
cp /make/* .
export HOME="$work" SOURCE_DATE_EPOCH=1767225600 TZ=UTC
try() { local name=$1; shift; "$@" >"$name.log" 2>&1 || echo "$name: exit $?"; }
dot='<img src="dot.png" style="position:absolute;left:0;top:0;width:100%;height:100%">'

page() { # <file> <style of the amount line> <what is laid over it>
  sed -e "s|@STYLE@|$2|" -e "s|@OVER@|$3|" page.html >"$1.html"
}
python3 -c "import cairo; s=cairo.ImageSurface(cairo.FORMAT_RGB24,4,4); c=cairo.Context(s); c.set_source_rgb(.8,.2,.2); c.paint(); s.write_to_png('dot.png')"
page plain '' ''
page white 'color:#fff' ''
page clear 'opacity:0' ''
page covered '' "$dot"
page gradient 'background:linear-gradient(90deg,#113,#336);color:#fff' ''
page cut 'height:0;overflow:hidden' ''

for one in plain white clear covered gradient cut baseline outlines; do
  try "chromium-$one" chromium --headless --no-sandbox --disable-gpu --allow-file-access-from-files --no-pdf-header-footer --print-to-pdf="$out/chromium-$one.pdf" "file://$work/$one.html"
done
for one in plain white covered; do
  try "wkhtmltopdf-$one" xvfb-run -a wkhtmltopdf --quiet --enable-local-file-access "$one.html" "$out/wkhtmltopdf-$one.pdf"
  try "weasyprint-$one" weasyprint "$one.html" "$out/weasyprint-$one.pdf"
  [ "$one" = covered ] || try "dompdf-$one" php dompdf.php "$one.html" "$out/dompdf-$one.pdf"
  try "firefox-$one" python3 firefox.py "file://$work/$one.html" "$out/firefox-$one.pdf"
done
for one in plain bare; do
  try "tcpdf-$one" php tcpdf.php "$out/tcpdf-$one.pdf" "$one"
done
for one in writer writer-white; do
  try "libreoffice-$one" soffice --headless --convert-to pdf --outdir "$out" "$one.fodt"
done
mv "$out/writer.pdf" "$out/libreoffice-writer.pdf"
mv "$out/writer-white.pdf" "$out/libreoffice-white.pdf"
try calc soffice --headless --infilter=CSV:44,34,76 --convert-to pdf --outdir "$out" table.csv
mv "$out/table.pdf" "$out/libreoffice-calc.pdf"
try fop fop -c fop.xml page.fo "$out/fop-plain.pdf"
try pdflatex pdflatex -interaction=nonstopmode page.tex
mv page.pdf "$out/pdftex-plain.pdf"
for one in xelatex lualatex; do
  try "$one" "$one" -interaction=nonstopmode -jobname="$one" unicode.tex
  mv "$one.pdf" "$out/$one-plain.pdf"
done
try groff sh -c "groff -Kutf8 -Tpdf -ms page.ms > $out/groff-plain.pdf"
try cups sh -c "PPD= /usr/lib/cups/filter/texttopdf 1 made-up made-up 1 '' page.txt > $out/cups-text.pdf"
try typst python3 -c "import typst; typst.compile('page.typ', output='$out/typst-plain.pdf')"
try python python3 page.py "$out"
ln -s /npm/node_modules node_modules
try node node page.mjs "$out"
try ghostscript gs -q -dBATCH -dNOPAUSE -sDEVICE=pdfwrite -o "$out/ghostscript-again.pdf" "$out/cairo-plain.pdf"
try qpdf qpdf --object-streams=generate --linearize "$out/libreoffice-writer.pdf" "$out/qpdf-linear.pdf"
try locked qpdf --encrypt "" made-up 256 -- "$out/libreoffice-writer.pdf" "$out/qpdf-locked.pdf"
try mutool mutool clean -gggz "$out/typst-plain.pdf" "$out/mutool-clean.pdf"
for log in *.log; do [ -s "$log" ] && { echo "== $log"; tail -n 4 "$log"; }; done
dpkg-query -W -f '${Package} ${Version}\n' chromium wkhtmltopdf weasyprint firefox-esr php-dompdf php-tcpdf libreoffice-core fop texlive-binaries groff cups-filters python3-reportlab python3-matplotlib python3-cairo ghostscript qpdf mupdf-tools
pip3 list 2>/dev/null | grep -iE '^(typst|fpdf2) '
grep -E '"(pdfkit|jspdf|pdf-lib)"' /npm/package.json
ls -l "$out"
