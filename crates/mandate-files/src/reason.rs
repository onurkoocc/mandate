/// The language of the words that a reader or a writer adds itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    /// Turkish.
    Tr,
    /// English.
    En,
}

/// Why a row or a file is rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reason {
    rule: &'static str,
    column: Option<String>,
    found: String,
}

const TEXTS: &[(&str, &str, &str)] = &[
    ("empty", "boş", "empty"),
    (
        "where",
        "programın sınırına uymuyor",
        "outside the limit of the program",
    ),
    (
        "header_again",
        "sütun adları yineleniyor",
        "the column names again",
    ),
    (
        "too_few_cells",
        "satırda eksik hücre var",
        "the row has too few cells",
    ),
    (
        "too_many_cells",
        "satırda fazla hücre var",
        "the row has too many cells",
    ),
    ("number_form", "sayı değil", "not a number"),
    (
        "number_unclear",
        "nokta ya da virgül ondalık mı, binlik mi belli değil",
        "a point or comma that may be decimal or thousands",
    ),
    (
        "number_too_long",
        "15 basamaktan uzun sayı, tablo dosyasında kesin tutulmaz",
        "a number of more than 15 digits, which a workbook does not hold exactly",
    ),
    (
        "number_range",
        "sayı sınırın dışında",
        "the number is out of range",
    ),
    ("not_whole", "tam sayı değil", "not a whole number"),
    (
        "amount_finer",
        "tutar en küçük birimden ince",
        "the amount is finer than the smallest unit",
    ),
    ("amount_negative", "tutar eksi", "the amount is negative"),
    (
        "currency_unknown",
        "bilinmeyen para birimi",
        "unknown currency",
    ),
    (
        "currency_missing",
        "para birimi yazmıyor",
        "no currency is given",
    ),
    ("currency_differs", "para birimi farklı", "another currency"),
    ("date_form", "tarih değil", "not a date"),
    (
        "date_has_time",
        "tarihte saat de var",
        "the date has a time of day",
    ),
    ("month_form", "ay değil", "not a month"),
    (
        "month_has_day",
        "ay yerine gün yazıyor",
        "a day where a month belongs",
    ),
    (
        "is_a_date",
        "hücre tarih olarak biçimlenmiş",
        "the cell is formatted as a date",
    ),
    ("is_a_number", "hücre sayı", "the cell is a number"),
    (
        "number_display",
        "hücredeki sayı dosyada başka biçimde görünüyor",
        "the number is shown in another form than it is stored",
    ),
    (
        "is_yes_or_no",
        "hücre doğru/yanlış değeri",
        "the cell is a true/false value",
    ),
    (
        "yes_or_no_form",
        "evet ya da hayır değil",
        "neither yes nor no",
    ),
    (
        "choice_unknown",
        "listede olmayan değer",
        "not one of the choices",
    ),
    ("cell_error", "hücrede hata var", "the cell holds an error"),
    (
        "no_saved_value",
        "formülün kayıtlı değeri yok",
        "the formula has no saved value",
    ),
    (
        "text_nul",
        "metinde sıfır karakteri var",
        "the text holds a NUL character",
    ),
    (
        "other_kind",
        "bu okuyucunun okumadığı dosya türü",
        "a kind of file this reader does not read",
    ),
    ("no_text", "metin yok", "no text"),
    (
        "too_large",
        "dosya sınırı aşıyor",
        "the file is over a limit",
    ),
    (
        "file_damaged",
        "dosya bozuk ya da yarım",
        "the file is damaged or incomplete",
    ),
    ("not_utf8", "metin UTF-8 değil", "the text is not UTF-8"),
    (
        "xml_doctype",
        "XML dosyasında DOCTYPE var",
        "the XML has a DOCTYPE",
    ),
    ("not_an_invoice", "e-Fatura değil", "not an e-invoice"),
    (
        "missing_element",
        "faturada eksik alan",
        "a field is missing in the invoice",
    ),
    (
        "element_twice",
        "faturada alan iki kez yazılmış",
        "a field stands twice in the invoice",
    ),
    (
        "element_inside",
        "faturanın bir alanının içinde başka alan var",
        "a field of the invoice has another one inside it",
    ),
    (
        "invoice_type",
        "bilinmeyen fatura tipi",
        "unknown invoice type",
    ),
    (
        "tax_number_form",
        "vergi ya da kimlik no biçimi yanlış",
        "the tax number has a wrong form",
    ),
    (
        "ettn_form",
        "ETTN biçimi yanlış",
        "the ETTN has a wrong form",
    ),
    (
        "lines_differ",
        "kalemlerin toplamı faturayı tutmuyor",
        "the lines do not add up to the invoice",
    ),
    (
        "totals_differ",
        "faturanın toplamları birbirini tutmuyor",
        "the totals of the invoice do not agree",
    ),
    ("pdf_locked", "PDF şifreli", "the PDF is encrypted"),
    (
        "pdf_letters",
        "PDF'teki harflerin karşılığı yazmıyor",
        "the PDF does not say which letters it shows",
    ),
    (
        "pdf_unread_page",
        "sayfada okunur metin yok, taranmış olabilir",
        "a page has no readable text, it may be a scan",
    ),
    (
        "pdf_hidden_text",
        "PDF'te görünmeyen metin var",
        "the PDF holds text that is not visible",
    ),
    (
        "pdf_form",
        "PDF'te doldurulmuş form alanı var",
        "the PDF has filled form fields",
    ),
    (
        "pdf_unsupported",
        "PDF'in bu özelliği okunmuyor",
        "a feature of the PDF is not read",
    ),
];

const SHOWN: usize = 80;

pub(crate) fn cut(text: &str, most: usize) -> String {
    let mut chars = text.chars();
    let mut out: String = chars.by_ref().take(most).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

impl Reason {
    /// A reason under the name `rule`, for one column, with what was found
    /// there. `where` is the rule for a row that the program's own limit
    /// refuses.
    #[must_use]
    pub fn new(rule: &'static str, column: Option<&str>, found: &str) -> Reason {
        Reason {
            rule,
            column: column.map(str::to_owned),
            found: cut(found.trim(), SHOWN),
        }
    }

    /// The name of the rule.
    #[must_use]
    pub fn rule(&self) -> &'static str {
        self.rule
    }

    /// The column it is about.
    #[must_use]
    pub fn column(&self) -> Option<&str> {
        self.column.as_deref()
    }

    /// The reason in words.
    #[must_use]
    pub fn text(&self, language: Language) -> String {
        let words = TEXTS.iter().find(|(rule, _, _)| *rule == self.rule).map_or(
            self.rule,
            |(_, tr, en)| match language {
                Language::Tr => tr,
                Language::En => en,
            },
        );
        let mut out = String::new();
        if let Some(column) = &self.column {
            out.push_str(column);
            out.push_str(": ");
        }
        out.push_str(words);
        if !self.found.is_empty() {
            out.push_str(" (");
            out.push_str(&self.found);
            out.push(')');
        }
        out
    }
}
