<?php
require_once '/usr/share/php/tcpdf/tcpdf.php';
class Bare extends TCPDF
{
    public function __construct()
    {
        parent::__construct();
        $this->tcpdflink = false;
    }
}

$pdf = $argv[2] === 'bare' ? new Bare() : new TCPDF();
$pdf->setPrintHeader(false);
$pdf->setPrintFooter(false);
$font = TCPDF_FONTS::addTTFfont('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf', 'TrueTypeUnicode', '', 32, getcwd() . '/');
$pdf->SetFont($font, '', 11, getcwd() . "/$font.php");
$pdf->AddPage();
$pdf->SetFillColor(34, 68, 102);
$lines = ['FATURA', 'Fatura No: ORN2026000000017', 'Satıcı: Uydurma Kırtasiye Ltd. Şti.', 'Çizgili defter 450,00 TL', 'İğne, ağ ve şömiz 784,56 TL'];
foreach ($lines as $line) $pdf->Cell(0, 8, $line, 0, 1);
$pdf->SetTextColor(255, 255, 255);
$pdf->Cell(0, 8, 'Genel Toplam: 1.234,56 TL', 1, 1, 'L', true);
$pdf->Output($argv[1], 'F');
