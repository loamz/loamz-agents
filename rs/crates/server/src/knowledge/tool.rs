//! The tool that lets an agent search the collections it was given.

use std::sync::Arc;

use super::{
    api::PassageView,
    service::{KnowledgeApi, SearchAccess, label},
};
use crate::files::Files;

pub(crate) struct SearchTool {
    pub api: KnowledgeApi,
    pub files: Option<Arc<dyn Files>>,
    pub token: String,
    pub workspace: String,
    pub catalogs: Vec<String>,
    pub collections: Vec<String>,
}

#[async_trait::async_trait]
impl loamz_agents_kernel::Tool for SearchTool {
    fn spec(&self) -> loamz_agents_kernel::ToolSpec {
        loamz_agents_kernel::ToolSpec {
            name: "search_knowledge".into(),
            description:
                "Find passages and their sources in the collections this agent can search.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {"question": {"type": "string"}},
                "required": ["question"],
                "additionalProperties": false
            }),
        }
    }

    async fn call(
        &self,
        args: serde_json::Value,
    ) -> std::result::Result<String, loamz_agents_kernel::ToolError> {
        use loamz_agents_kernel::ToolError;
        let question = args["question"]
            .as_str()
            .and_then(|q| label(q, 4096).ok())
            .ok_or_else(|| ToolError("provide a question of up to 4096 bytes".into()))?;
        let access = SearchAccess {
            files: self.files.as_deref(),
            token: &self.token,
            workspace: &self.workspace,
            catalogs: Some(&self.catalogs),
        };
        let mut hits = Vec::new();
        for id in &self.collections {
            hits.extend(
                self.api
                    .search(&access, id, question, 5)
                    .await
                    .map_err(|_| ToolError("knowledge search did not finish".into()))?,
            );
        }
        hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        let passages: Vec<PassageView> = hits.into_iter().take(10).map(Into::into).collect();
        let text = serde_json::to_string(&passages)
            .map_err(|_| ToolError("knowledge search could not return its answer".into()))?;
        Ok(crate::tools::clip(text))
    }
}
