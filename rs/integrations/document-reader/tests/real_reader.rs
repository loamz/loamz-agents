//! The Rust adapter against the real document reader (`services/reader/`), over the fixtures it ships. Run with the service up:
//! `LOAMZ_TEST_READER_URL=http://127.0.0.1:8002 cargo test -p loamz-agents-document-reader --test real_reader -- --include-ignored`
#![allow(clippy::expect_used)]

use loamz_agents_document_reader::HttpReader;
use loamz_agents_knowledge::{DocumentReader as _, ReadError};

fn fixture(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../services/reader/tests/fixtures")
        .join(name);
    std::fs::read(&path).expect("fixture")
}

#[tokio::test]
#[ignore = "needs the document reader running"]
async fn real_files_become_text_and_a_damaged_one_says_so() {
    let url = std::env::var("LOAMZ_TEST_READER_URL").expect("LOAMZ_TEST_READER_URL");
    let reader = HttpReader::new(&url, None);
    for name in [
        "test_invoice.pdf",
        "documents/sample.docx",
        "documents/sample.xlsx",
        "documents/sample.pptx",
        "documents/sample.odt",
        "documents/scanned_page.pdf",
    ] {
        match reader.read(name, fixture(name)).await {
            Ok(read) => println!(
                "{name}: {} characters, unread pages {:?}: {:?}",
                read.text.len(),
                read.unread_pages,
                read.text.chars().take(80).collect::<String>()
            ),
            Err(why) => println!("{name}: {why}"),
        }
    }
    assert!(
        reader
            .read("documents/sample.docx", fixture("documents/sample.docx"))
            .await
            .is_ok()
    );
    // A file that starts like an Office file and is not one.
    let damaged = reader
        .read(
            "broken.docx",
            b"PK\x03\x04 then nothing a zip holds".to_vec(),
        )
        .await;
    assert!(
        matches!(damaged, Err(ReadError::Unreadable(_))),
        "{damaged:?}"
    );
}
