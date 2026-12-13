//! The tool that lets an agent search the collections it was given.

use std::sync::Arc;

use super::{
    api::PassageView,
    service::{KnowledgeApi, SearchAccess, label},
};
use crate::files::{Access, Files, MAX_FILE_BYTES, media_type};

#[derive(Clone)]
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

    fn rules(&self) -> loamz_agents_kernel::Rules {
        loamz_agents_kernel::Rules::READ
    }

    async fn call(
        &self,
        _: &str,
        args: serde_json::Value,
    ) -> std::result::Result<loamz_agents_kernel::Answer, loamz_agents_kernel::ToolError> {
        use loamz_agents_kernel::ToolError;
        let question = args["question"]
            .as_str()
            .and_then(|q| label(q, 4096).ok())
            .ok_or_else(|| ToolError::Failed("provide a question of up to 4096 bytes".into()))?;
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
                    .map_err(|_| ToolError::Failed("knowledge search did not finish".into()))?,
            );
        }
        hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        let passages: Vec<PassageView> = hits.into_iter().take(10).map(Into::into).collect();
        let text = serde_json::to_string(&passages).map_err(|_| {
            ToolError::Failed("knowledge search could not return its answer".into())
        })?;
        Ok(crate::tools::clip(text).into())
    }
}

/// Opens a page of the original of a document the search found, so the model can look at it: a table, a figure, a scan the text
/// got wrong. It reaches what the search reaches, as the same person.
pub(crate) struct PageTool(pub SearchTool);

#[async_trait::async_trait]
impl loamz_agents_kernel::Tool for PageTool {
    fn spec(&self) -> loamz_agents_kernel::ToolSpec {
        loamz_agents_kernel::ToolSpec {
            name: "view_page".into(),
            description: "Shows you a page of the original file behind a search_knowledge passage, as a picture. Use it when the passage's text is not enough: tables, figures, scans, exact numbers. A passage may run onto the next page.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "source": {"type": "string", "description": "The passage's source."},
                    "page": {"type": "integer", "minimum": 1, "description": "The passage's page; 1 for a picture."}
                },
                "required": ["source", "page"],
                "additionalProperties": false
            }),
        }
    }

    fn rules(&self) -> loamz_agents_kernel::Rules {
        loamz_agents_kernel::Rules::READ
    }

    async fn call(
        &self,
        _: &str,
        args: serde_json::Value,
    ) -> std::result::Result<loamz_agents_kernel::Answer, loamz_agents_kernel::ToolError> {
        use loamz_agents_kernel::{Attachment, ToolError, ToolOutput};
        let source = args["source"]
            .as_str()
            .ok_or_else(|| ToolError::Failed("a source is needed".into()))?;
        let page = args["page"]
            .as_u64()
            .and_then(|p| u32::try_from(p).ok())
            .filter(|p| *p > 0)
            .ok_or_else(|| ToolError::Failed("a page number from 1 is needed".into()))?;
        let failed = || ToolError::Failed("the original could not be opened".into());
        let search = &self.0;
        let none = || ToolError::Failed("there is no original file to open for that source".into());
        let files = search.files.as_ref().ok_or_else(none)?;
        let access = Access {
            workspace: &search.workspace,
            token: &search.token,
            catalogs: Some(&search.catalogs),
        };
        for id in &search.collections {
            let documents = search
                .api
                .store
                .documents(&search.workspace, id)
                .await
                .map_err(|_| failed())?;
            let found = documents
                .into_iter()
                .filter(|d| d.source == source && !d.volume.is_empty());
            for document in found {
                // Reading asks the file's owner again whether this person may still see it.
                let data = match files
                    .read(
                        &access,
                        &document.volume,
                        &document.file_path,
                        MAX_FILE_BYTES,
                    )
                    .await
                {
                    Ok(data) => data,
                    Err(crate::error::Error::NotFound) => continue,
                    Err(_) => return Err(failed()),
                };
                let (media_type, bytes) = match media_type(&document.file_path) {
                    Some("application/pdf") => {
                        let png = search
                            .api
                            .reader
                            .render_page(&document.file_path, data, page)
                            .await
                            .map_err(|why| ToolError::Failed(why.to_string()))?;
                        ("image/png", png)
                    }
                    Some(picture) => (picture, data),
                    None => {
                        return Err(ToolError::Failed(
                            "only PDF pages and pictures can be shown; the search has this file's text".into(),
                        ));
                    }
                };
                return Ok(ToolOutput {
                    text: format!("{source}, page {page}:"),
                    attachments: vec![Attachment {
                        name: document.file_path,
                        media_type: media_type.into(),
                        bytes: bytes.into(),
                    }],
                }
                .into());
            }
        }
        Err(none())
    }
}
