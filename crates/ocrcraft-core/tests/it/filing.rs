use serde_json::json;

use crate::{run, Folder};

fn amount(text: &str) -> Option<String> {
    let sorted = run("organize.classify", json!({ "title": "x", "text": text })).unwrap();
    sorted["detected_amount"].as_str().map(String::from)
}

#[test]
fn amounts_are_found_before_and_after_the_currency() {
    for (text, want) in [
        ("Gesamt 1.234,56 EUR", "EUR 1.234,56"),
        ("total 1,234.56 USD", "USD 1,234.56"),
        ("Summe EUR 42,00 inkl.", "EUR 42,00"),
        ("Zahlbetrag: 19,99\u{20ac}", "EUR 19,99"),
        ("Zahlbetrag: \u{20ac} 19,99", "EUR 19,99"),
        ("Total $19.99", "USD 19.99"),
        // The number before belongs to a row of its own, the one after to the currency.
        ("Position 7\nEUR 12,50", "EUR 12,50"),
        ("CHF 80.00 am 3. Mai", "CHF 80.00"),
    ] {
        assert_eq!(amount(text).as_deref(), Some(want), "{text}");
    }
    assert_eq!(amount("Kurs EUR / USD"), None);
    assert_eq!(amount("bitte in EUR zahlen"), None);
}

#[test]
fn a_document_without_a_date_does_not_get_todays() {
    let text = "Invoice dated 02/03/2024 for paper";
    let sorted = run(
        "organize.classify",
        json!({ "title": "Paper", "text": text }),
    )
    .unwrap();
    // Second of March or third of February: not for us to guess.
    assert!(sorted["detected_date"].is_null());
    let name = sorted["suggested_filename"].as_str().unwrap();
    assert!(name.starts_with("undated_"), "{name}");
    assert!(sorted["suggested_slug"]
        .as_str()
        .unwrap()
        .contains("/undated-"));

    let dir = Folder::new("undated");
    let filed = run(
        "organize.file",
        json!({ "title": "Paper", "text": text, "archive_root": dir.0 }),
    )
    .unwrap();
    assert!(filed["destination_dir"]
        .as_str()
        .unwrap()
        .ends_with("undated"));
}

#[test]
fn dates_that_do_not_exist_are_not_dates() {
    let date = |text: &str| {
        let sorted = run("organize.classify", json!({ "title": "x", "text": text })).unwrap();
        sorted["detected_date"].as_str().map(String::from)
    };
    assert_eq!(
        date("Rechnung vom 14.03.2026").as_deref(),
        Some("2026-03-14")
    );
    assert_eq!(date("Rechnung vom 4.3.2026").as_deref(), Some("2026-03-04"));
    assert_eq!(
        date("Nr. 99.99.2026 vom 2026-01-31").as_deref(),
        Some("2026-01-31")
    );
    assert_eq!(
        date("only day 25 and month 25: 25/12/2024").as_deref(),
        Some("2024-12-25")
    );
}
