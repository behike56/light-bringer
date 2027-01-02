use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{graph::Graph, port::publication::Receipt};

pub enum PublishDecision {
    Write(i64),
    Replay(Receipt),
}

pub fn decide_publication(
    current: i64,
    previous: Option<Receipt>,
    expected_revision: i64,
    content_hash: &str,
    request_id: Uuid,
) -> Result<PublishDecision> {
    if let Some(receipt) = previous {
        ensure!(
            receipt.expected_revision == expected_revision && receipt.content_hash == content_hash,
            "公開要求 ID {request_id} は異なる期待リビジョンまたは内容で使用済みです"
        );
        return Ok(PublishDecision::Replay(receipt));
    }
    ensure!(
        current == expected_revision,
        "公開リビジョンが競合しました（期待値 {expected_revision}、現在値 {current}）"
    );
    let revision = current
        .checked_add(1)
        .context("公開リビジョンが上限に達しました")?;
    Ok(PublishDecision::Write(revision))
}

pub fn graph_hash(graph: &Graph) -> Result<String> {
    // Hash the normalized records in UUID order, independently of the exchange format version.
    let business_graph = (
        graph.mode(),
        graph.nodes(),
        graph.edges(),
        graph.positions(),
    );
    let encoded = if graph.context_map().is_empty() {
        serde_json::to_vec(&business_graph)?
    } else {
        serde_json::to_vec(&(business_graph, graph.context_map().records()))?
    };
    Ok(Sha256::digest(encoded)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_checks_the_receipt_before_the_current_revision() {
        let request_id = Uuid::from_u128(1);
        let receipt = || Receipt {
            expected_revision: 1,
            revision: 2,
            content_hash: "original".into(),
        };

        assert!(matches!(
            decide_publication(3, Some(receipt()), 1, "original", request_id),
            Ok(PublishDecision::Replay(receipt)) if receipt.revision == 2
        ));
        assert!(decide_publication(3, Some(receipt()), 1, "changed", request_id).is_err());
        assert!(decide_publication(3, None, 1, "original", request_id).is_err());
        assert!(matches!(
            decide_publication(3, None, 3, "original", request_id),
            Ok(PublishDecision::Write(4))
        ));
        assert!(decide_publication(i64::MAX, None, i64::MAX, "original", request_id).is_err());
    }
}
