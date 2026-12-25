"""Samples of the Python libraries."""
import sys

out = sys.argv[1]
SANS = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"
LINES = [
    "FATURA",
    "Fatura No: ORN2026000000017",
    "Satıcı: Uydurma Kırtasiye Ltd. Şti.",
    "Çizgili defter  450,00 TL",
    "İğne, ağ ve şömiz  784,56 TL",
]
SUM = "Genel Toplam: 1.234,56 TL"


def reportlab(name, last):
    from reportlab.pdfbase import pdfmetrics
    from reportlab.pdfbase.ttfonts import TTFont
    from reportlab.pdfgen.canvas import Canvas

    pdfmetrics.registerFont(TTFont("Sans", SANS))
    canvas = Canvas(f"{out}/reportlab-{name}.pdf", invariant=1)
    canvas.setFont("Sans", 11)
    for at, line in enumerate(LINES):
        canvas.drawString(60, 760 - 20 * at, line)
    last(canvas)
    canvas.save()


def bar(canvas):
    canvas.setFillColorRGB(0.13, 0.27, 0.4)
    canvas.rect(50, 640, 300, 20, stroke=0, fill=1)
    canvas.setFillColorRGB(1, 1, 1)
    canvas.drawString(60, 646, SUM)


def dark(canvas):
    canvas.setFillColorCMYK(0, 0, 0, 1)
    canvas.rect(50, 640, 300, 20, stroke=0, fill=1)
    canvas.drawString(60, 646, SUM)


def scan(canvas):
    canvas.drawString(60, 646, SUM)
    canvas.drawImage("dot.png", 0, 0, 595, 842)


def letterhead(canvas):
    canvas.drawImage("dot.png", 50, 640, 300, 20)
    canvas.drawString(60, 646, SUM)


def unseen(canvas):
    text = canvas.beginText(60, 646)
    text.setTextRenderMode(3)
    text.textLine(SUM)
    canvas.drawText(text)


def form(canvas):
    canvas.drawString(60, 646, SUM)
    canvas.acroForm.textfield(name="made-up", value="1.234,56", x=60, y=600)


for sample in (bar, dark, scan, letterhead, unseen, form):
    reportlab(sample.__name__, sample)

import cairo

surface = cairo.PDFSurface(f"{out}/cairo-plain.pdf", 595, 842)
surface.set_metadata(cairo.PDF_METADATA_CREATE_DATE, "2026-01-01T00:00:00Z")
context = cairo.Context(surface)
context.select_font_face("DejaVu Sans")
context.set_font_size(11)
for at, line in enumerate(LINES):
    context.move_to(60, 80 + 20 * at)
    context.show_text(line)
context.set_source_rgba(0.13, 0.27, 0.4, 0.9)
context.rectangle(50, 180, 300, 20)
context.fill()
context.set_source_rgb(1, 1, 1)
context.move_to(60, 194)
context.show_text(SUM)
surface.finish()

import matplotlib

matplotlib.use("pdf")
from matplotlib import pyplot

figure = pyplot.figure(figsize=(6, 4))
for at, line in enumerate([*LINES, SUM]):
    figure.text(0.1, 0.9 - 0.1 * at, line, fontsize=11)
figure.savefig(f"{out}/matplotlib-plain.pdf", metadata={"CreationDate": None})

from fpdf import FPDF

pdf = FPDF()
pdf.add_page()
pdf.add_font("Sans", "", SANS)
pdf.set_font("Sans", size=11)
for line in LINES:
    pdf.cell(0, 8, line, new_x="LMARGIN", new_y="NEXT")
pdf.set_fill_color(34, 68, 102)
pdf.set_text_color(255)
pdf.cell(0, 8, SUM, fill=True)
pdf.output(f"{out}/fpdf2-plain.pdf")
