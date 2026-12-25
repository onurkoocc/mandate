# The free producers that write the samples of ../samples. See ../README.md.
FROM debian:bookworm-slim
ARG DEBIAN_FRONTEND=noninteractive
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends \
      chromium cups-filters firefox-esr fonts-dejavu-core fonts-liberation fop \
      ghostscript groff libreoffice-calc libreoffice-writer lmodern mupdf-tools \
      nodejs npm php-cli php-dompdf php-tcpdf python3-cairo \
      python3-matplotlib python3-pip python3-reportlab qpdf texlive-latex-base \
      texlive-latex-recommended texlive-luatex texlive-xetex weasyprint wkhtmltopdf \
      xauth xvfb \
 && rm -rf /var/lib/apt/lists/*
RUN pip3 install --break-system-packages --no-cache-dir typst==0.15.2 fpdf2==2.9.0 \
 && mkdir /npm && cd /npm && npm init -y >/dev/null && npm install --silent pdfkit@0.21.0 jspdf@4.2.1 pdf-lib@1.17.1
WORKDIR /make
