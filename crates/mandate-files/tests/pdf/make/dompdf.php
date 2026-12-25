<?php
require_once '/usr/share/php/dompdf/autoload.php';
$work = getcwd();
$options = new Dompdf\Options(['chroot' => [$work, '/usr/share/fonts'], 'tempDir' => $work, 'fontDir' => $work, 'fontCache' => $work]);
$pdf = new Dompdf\Dompdf($options);
foreach (['normal' => 'DejaVuSans', 'bold' => 'DejaVuSans-Bold'] as $weight => $file) {
    $style = ['family' => 'DejaVu Sans', 'weight' => $weight, 'style' => 'normal'];
    $pdf->getFontMetrics()->registerFont($style, "/usr/share/fonts/truetype/dejavu/$file.ttf");
}
$pdf->loadHtmlFile($argv[1]);
$pdf->render();
file_put_contents($argv[2], $pdf->output());
