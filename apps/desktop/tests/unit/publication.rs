use uuid::Uuid;

use crate::core::{port::publication::Receipt, publication::decide_publication};

#[test]
fn a_used_request_id_rejects_a_different_expected_revision_with_the_same_content() {
    let request_id = Uuid::from_u128(1);
    let receipt = Receipt {
        expected_revision: 4,
        revision: 5,
        content_hash: "snapshot-a".into(),
    };

    let result = decide_publication(5, Some(receipt), 5, "snapshot-a", request_id);

    let error = result.err().expect("a changed request must be rejected");
    assert!(error.to_string().contains(&request_id.to_string()));
}
