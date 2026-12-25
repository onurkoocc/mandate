// Samples of the Node libraries.
import fs from 'node:fs'
import { jsPDF } from 'jspdf'
import { PDFDocument as Lib, StandardFonts } from 'pdf-lib'
import PDFDocument from 'pdfkit'

const out = process.argv[2]
const sans = '/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf'
const lines = [
  'FATURA',
  'Fatura No: ORN2026000000017',
  'Satıcı: Uydurma Kırtasiye Ltd. Şti.',
  'Çizgili defter  450,00 TL',
  'İğne, ağ ve şömiz  784,56 TL'
]
const sum = 'Genel Toplam: 1.234,56 TL'

const kit = new PDFDocument({ info: { CreationDate: new Date(0) } })
kit.pipe(fs.createWriteStream(out + '/pdfkit-plain.pdf'))
kit.font(sans).fontSize(11)
lines.forEach((line, at) => kit.text(line, 60, 60 + 20 * at))
kit.rect(50, 160, 300, 20).fill('#224466')
kit.fillColor('white').text(sum, 60, 163)
kit.end()

const js = new jsPDF({ unit: 'pt' })
js.addFileToVFS('Sans.ttf', fs.readFileSync(sans).toString('base64'))
js.addFont('Sans.ttf', 'Sans', 'normal')
js.setFont('Sans').setFontSize(11)
lines.forEach((line, at) => js.text(line, 60, 60 + 20 * at))
js.setFillColor(34, 68, 102).rect(50, 160, 300, 20, 'F')
js.setTextColor(255).text(sum, 60, 174)
fs.writeFileSync(out + '/jspdf-plain.pdf', Buffer.from(js.output('arraybuffer')))

const lib = await Lib.create()
const font = await lib.embedFont(StandardFonts.TimesRoman)
lib.addPage([400, 300]).drawText('Total: 1.234,56 TL', { x: 50, y: 200, size: 11, font })
fs.writeFileSync(out + '/pdf-lib-times.pdf', await lib.save())
