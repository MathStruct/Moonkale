//! `RemoteSource` — a `Source` that lives on the server.
//!
//! Holds only the descriptor the server returned from `open_folder`; every
//! call is a server function. Errors from the transport become
//! `SourceError::Io`; errors from the remote source come through as
//! themselves (the server functions return `Result<Result<_, SourceError>,
//! ServerFnError>` on purpose, so a `Conflict` on the server is a `Conflict`
//! on the client).

use dioxus::prelude::ServerFnError;
use moonkale_core::{
    async_trait, Applied, NodeId, Query, QueryResult, Source, SourceDescriptor, SourceError,
    SourceId, Transaction, Version,
};

#[derive(Clone, Debug)]
pub struct RemoteSource {
    descriptor: SourceDescriptor,
}

impl RemoteSource {
    /// Open a folder on the server; returns the folder and its index.
    pub async fn open_folder(
        path: &str,
        embed: Option<moonkale_llm::LlmSettings>,
    ) -> Result<Vec<Self>, SourceError> {
        let descriptors = crate::open_folder(path.to_string(), embed)
            .await
            .map_err(transport)?;
        Ok(descriptors
            .into_iter()
            .map(|descriptor| Self { descriptor })
            .collect())
    }

    pub fn from_descriptor(descriptor: SourceDescriptor) -> Self {
        Self { descriptor }
    }
}

fn transport(e: ServerFnError) -> SourceError {
    SourceError::Io(e.to_string())
}

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl Source for RemoteSource {
    fn id(&self) -> SourceId {
        self.descriptor.id.clone()
    }

    fn descriptor(&self) -> SourceDescriptor {
        self.descriptor.clone()
    }

    fn forwards_queries(&self) -> bool {
        true
    }

    async fn query(&self, query: Query) -> Result<QueryResult, SourceError> {
        crate::query_source(self.id(), query)
            .await
            .map_err(transport)?
    }

    async fn fetch_text(&self, node: NodeId) -> Result<(String, Version), SourceError> {
        crate::fetch_text_from(self.id(), node)
            .await
            .map_err(transport)?
    }

    async fn fetch_bytes(&self, node: NodeId) -> Result<(Vec<u8>, Version), SourceError> {
        use base64::Engine;
        let (b64, version) = crate::fetch_bytes_from(self.id(), node)
            .await
            .map_err(transport)??;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|e| SourceError::Io(e.to_string()))?;
        Ok((bytes, version))
    }

    async fn preview_text(&self, tx: Transaction) -> Result<(), SourceError> {
        crate::preview_text_at(self.id(), tx)
            .await
            .map_err(transport)?
    }

    async fn read_rows(
        &self,
        table: String,
        limit: usize,
    ) -> Result<moonkale_core::RowPage, SourceError> {
        crate::read_rows_at(self.id(), table, limit)
            .await
            .map_err(transport)?
    }
    async fn query_rows(
        &self,
        table: String,
        query: moonkale_core::TableQuery,
    ) -> Result<moonkale_core::RowPage, SourceError> {
        crate::query_rows_at(self.id(), table, query)
            .await
            .map_err(transport)?
    }
    async fn aggregate_rows(
        &self,
        table: String,
        agg: moonkale_core::TableAggregate,
    ) -> Result<moonkale_core::TableAggregateResult, SourceError> {
        crate::aggregate_rows_at(self.id(), table, agg)
            .await
            .map_err(transport)?
    }
    async fn preview_rows(&self, batch: moonkale_core::RowBatch) -> Result<(), SourceError> {
        crate::preview_rows_at(self.id(), batch)
            .await
            .map_err(transport)?
    }
    async fn apply_rows(
        &self,
        batch: moonkale_core::RowBatch,
    ) -> Result<Vec<Option<moonkale_core::RowSnapshot>>, SourceError> {
        crate::apply_rows_at(self.id(), batch)
            .await
            .map_err(transport)?
    }

    async fn apply(&self, tx: Transaction) -> Result<Applied, SourceError> {
        crate::apply_to(self.id(), tx).await.map_err(transport)?
    }

    async fn refresh(&self, node: NodeId) -> Result<(), SourceError> {
        crate::refresh_source(self.id(), node)
            .await
            .map_err(transport)?
    }

    async fn refresh_batch(&self, nodes: &[NodeId]) -> Result<(), SourceError> {
        crate::refresh_source_batch(self.id(), nodes.to_vec())
            .await
            .map_err(transport)?
    }

    /// The server's watcher, through one long poll per call (Milestone 16).
    async fn changes_since(
        &self,
        since: u64,
    ) -> Result<Option<moonkale_core::Changes>, SourceError> {
        crate::source_changes(self.id(), since)
            .await
            .map_err(transport)?
    }
}

#[cfg(test)]
mod truth_tests {
    use super::*;
    #[test]
    fn transport_preserves_store_ownership_without_granting_writes() {
        let id = SourceId::new("unison:fixture");
        let descriptor = SourceDescriptor {
            truth: moonkale_core::SourceTruth::Store,
            root: NodeId::derive(&id, "root"),
            id,
            display_name: "Store fixture".into(),
            family: moonkale_core::SourceFamily::Custom("unison".into()),
            capabilities: Default::default(),
        };
        let wire = serde_json::to_string(&descriptor).unwrap();
        let remote = RemoteSource::from_descriptor(serde_json::from_str(&wire).unwrap());
        assert_eq!(remote.descriptor(), descriptor);
        assert!(!remote.descriptor().capabilities.write);
    }
}
