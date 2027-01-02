use std::collections::{BTreeMap, HashSet};

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Graph, Position, check_unique, required_name};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DomainKind {
    Core,
    Supporting,
    Generic,
}

impl DomainKind {
    pub const ALL: [Self; 3] = [Self::Core, Self::Supporting, Self::Generic];

    pub fn label(self) -> &'static str {
        match self {
            Self::Core => "コア",
            Self::Supporting => "支援",
            Self::Generic => "汎用",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextPattern {
    #[default]
    Unspecified,
    Partnership,
    SharedKernel,
    CustomerSupplier,
    Conformist,
    AnticorruptionLayer,
    OpenHostService,
    PublishedLanguage,
}

impl ContextPattern {
    pub const ALL: [Self; 8] = [
        Self::Unspecified,
        Self::Partnership,
        Self::SharedKernel,
        Self::CustomerSupplier,
        Self::Conformist,
        Self::AnticorruptionLayer,
        Self::OpenHostService,
        Self::PublishedLanguage,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Unspecified => "未定",
            Self::Partnership => "パートナーシップ",
            Self::SharedKernel => "共有カーネル",
            Self::CustomerSupplier => "顧客／供給者",
            Self::Conformist => "順応者",
            Self::AnticorruptionLayer => "腐敗防止層",
            Self::OpenHostService => "公開ホストサービス",
            Self::PublishedLanguage => "公開言語",
        }
    }

    pub fn is_symmetric(self) -> bool {
        matches!(self, Self::Partnership | Self::SharedKernel)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundedContext {
    pub id: Uuid,
    pub name: String,
    pub domain: Option<DomainKind>,
    pub description: Option<String>,
    pub source_reference: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextRelation {
    pub id: Uuid,
    pub source_id: Uuid,
    pub target_id: Uuid,
    pub label: String,
    pub pattern: ContextPattern,
    pub note: Option<String>,
    pub source_reference: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextMembership {
    pub node_id: Uuid,
    pub context_id: Uuid,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContextSize {
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContextPosition {
    pub context_id: Uuid,
    pub x: f64,
    pub y: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<ContextSize>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ContextMapRecords {
    pub contexts: Vec<BoundedContext>,
    pub memberships: Vec<ContextMembership>,
    pub relations: Vec<ContextRelation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub positions: Vec<ContextPosition>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextMap {
    pub contexts: BTreeMap<Uuid, BoundedContext>,
    pub memberships: BTreeMap<Uuid, Uuid>,
    pub relations: BTreeMap<Uuid, ContextRelation>,
    pub positions: BTreeMap<Uuid, ContextPosition>,
}

impl ContextMap {
    pub fn records(&self) -> ContextMapRecords {
        ContextMapRecords {
            contexts: self.contexts.values().cloned().collect(),
            memberships: self
                .memberships
                .iter()
                .map(|(&node_id, &context_id)| ContextMembership {
                    node_id,
                    context_id,
                })
                .collect(),
            relations: self.relations.values().cloned().collect(),
            positions: self.positions.values().copied().collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.contexts.is_empty()
    }
}

impl Graph {
    pub fn context_map(&self) -> &ContextMap {
        &self.context_map
    }

    pub fn with_context_map(mut self, records: ContextMapRecords) -> Result<Self> {
        let mut seen = HashSet::new();
        for context in records.contexts {
            check_unique(&mut seen, context.id)?;
            self.put_context(context)?;
        }
        seen.clear();
        for membership in records.memberships {
            check_unique(&mut seen, membership.node_id)?;
            self.set_context_membership(membership.node_id, Some(membership.context_id))?;
        }
        seen.clear();
        for relation in records.relations {
            check_unique(&mut seen, relation.id)?;
            self.put_context_relation(relation)?;
        }
        seen.clear();
        for position in records.positions {
            check_unique(&mut seen, position.context_id)?;
            self.put_context_position(position)?;
        }
        Ok(self)
    }

    pub fn put_context(&mut self, mut context: BoundedContext) -> Result<()> {
        context.name = required_name(&context.name, "name", "コンテキスト名")?;
        self.context_map.contexts.insert(context.id, context);
        Ok(())
    }

    pub fn set_context_membership(
        &mut self,
        node_id: Uuid,
        context_id: Option<Uuid>,
    ) -> Result<()> {
        ensure!(
            self.nodes.contains_key(&node_id),
            "所属を設定するカード {node_id} がありません"
        );
        self.validate_membership_target(context_id)?;
        if let Some(id) = context_id {
            self.context_map.memberships.insert(node_id, id);
        } else {
            self.context_map.memberships.remove(&node_id);
        }
        Ok(())
    }

    pub(in crate::core) fn validate_membership_target(
        &self,
        context_id: Option<Uuid>,
    ) -> Result<()> {
        if let Some(id) = context_id {
            ensure!(
                self.context_map.contexts.contains_key(&id),
                "所属先のコンテキスト {id} がありません"
            );
        }
        Ok(())
    }

    pub fn put_context_relation(&mut self, mut relation: ContextRelation) -> Result<()> {
        ensure!(
            relation.source_id != relation.target_id,
            "異なるコンテキストを選んでください"
        );
        for id in [relation.source_id, relation.target_id] {
            ensure!(
                self.context_map.contexts.contains_key(&id),
                "関係先のコンテキスト {id} がありません"
            );
        }
        if relation.label.trim().is_empty() {
            relation.label = relation.pattern.label().to_owned();
        }
        relation.label = required_name(&relation.label, "label", "コンテキスト関係名")?;
        self.context_map.relations.insert(relation.id, relation);
        Ok(())
    }

    pub fn move_context(
        &mut self,
        position: ContextPosition,
        dx: f64,
        dy: f64,
    ) -> Result<Vec<Uuid>> {
        self.validate_context_position(position)?;
        let moved: Vec<_> = self
            .context_map
            .memberships
            .iter()
            .filter(|(_, context_id)| **context_id == position.context_id)
            .filter_map(|(node_id, _)| self.positions.get(node_id))
            .map(|current| Position {
                x: current.x + dx,
                y: current.y + dy,
                ..*current
            })
            .collect();
        self.put_positions(&moved)?;
        self.context_map
            .positions
            .insert(position.context_id, position);
        Ok(moved.into_iter().map(|card| card.node_id).collect())
    }

    pub fn put_context_position(&mut self, position: ContextPosition) -> Result<()> {
        self.validate_context_position(position)?;
        self.context_map
            .positions
            .insert(position.context_id, position);
        Ok(())
    }

    fn validate_context_position(&self, position: ContextPosition) -> Result<()> {
        ensure!(
            self.context_map.contexts.contains_key(&position.context_id),
            "配置するコンテキスト {} がありません",
            position.context_id
        );
        ensure!(
            position.x.is_finite() && position.y.is_finite(),
            "コンテキストの x と y には有限の値を指定してください"
        );
        if let Some(size) = position.size {
            ensure!(
                size.width.is_finite()
                    && size.width > 0.0
                    && size.height.is_finite()
                    && size.height > 0.0,
                "コンテキストの幅と高さには正の有限の値を指定してください"
            );
        }
        Ok(())
    }

    pub fn remove_context(&mut self, id: Uuid) {
        self.context_map.contexts.remove(&id);
        self.context_map.positions.remove(&id);
        self.context_map
            .memberships
            .retain(|_, context_id| *context_id != id);
        self.context_map
            .relations
            .retain(|_, relation| relation.source_id != id && relation.target_id != id);
    }

    pub fn remove_context_relation(&mut self, id: Uuid) {
        self.context_map.relations.remove(&id);
    }
}
