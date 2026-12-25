//! Pages written by hand.

/// A page of 600 by 800 with the font `F`. `resources` are further entries of
/// its resources, `objects` are further objects, from number 7 on. Number 6 is
/// the picture `I`.
pub fn page(steps: &str, resources: &str, objects: &[&str]) -> Vec<u8> {
    page_with(steps, resources, objects, &[])
}

/// The same with parts of its objects replaced; each part has to be there.
pub fn page_with(
    steps: &str,
    resources: &str,
    objects: &[&str],
    changes: &[(&str, &str)],
) -> Vec<u8> {
    let content = stream("", steps);
    let mut all = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Kids [3 0 R] /Count 1 /MediaBox [0 0 600 800] >>".to_owned(),
        format!(
            "<< /Type /Page /Parent 2 0 R /Contents 5 0 R /Resources << /Font << /F 4 0 R >> {resources} >> >>"
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_owned(),
        content,
        stream(
            "/Subtype /Image /Width 1 /Height 1 /BitsPerComponent 8 /ColorSpace /DeviceGray",
            "x",
        ),
    ];
    all.extend(objects.iter().map(|&object| object.to_owned()));
    for (from, to) in changes {
        assert!(all.iter().any(|object| object.contains(from)), "{from}");
        for object in &mut all {
            *object = object.replace(from, to);
        }
    }
    let mut out = String::from("%PDF-1.4\n");
    let mut places = Vec::new();
    for (number, object) in (1..).zip(&all) {
        places.push(out.len());
        out.push_str(&format!("{number} 0 obj\n{object}\nendobj\n"));
    }
    let table = out.len();
    out.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", all.len() + 1));
    for place in places {
        out.push_str(&format!("{place:010} 00000 n \n"));
    }
    out.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF",
        all.len() + 1
    ));
    out.into_bytes()
}

pub fn stream(entries: &str, content: &str) -> String {
    format!(
        "<< {entries} /Length {} >>\nstream\n{content}\nendstream",
        content.len()
    )
}
