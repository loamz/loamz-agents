//! The tool that lets an agent search the collections it was given.

use super::{
    api::PassageView,
    service::{KnowledgeApi, label},
};
use crate::files::{MAX_FILE_BYTES, VolumeReader, media_type};

pub(crate) const NAME: &str = "search_knowledge";
pub(crate) const DESCRIPTION: &str = "Finds relevant passages in the agent’s collections.";

#[derive(Clone)]
pub(crate) struct SearchTool {
    pub api: KnowledgeApi,
    pub volumes: VolumeReader, // With the rights of whom the agent acts as
    pub workspace: String,
    pub collections: Vec<String>,
}

#[async_trait::async_trait]
impl loamz_agents_kernel::Tool for SearchTool {
    fn spec(&self) -> loamz_agents_kernel::ToolSpec {
        loamz_agents_kernel::ToolSpec {
            name: NAME.into(),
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
        let mut hits = Vec::new();
        for id in &self.collections {
            hits.extend(
                self.api
                    .search(&self.workspace, &self.volumes, id, question, 5)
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
                let original =
                    search
                        .volumes
                        .read(&document.volume, &document.file_path, MAX_FILE_BYTES);
                let data = match original.await {
                    Ok(data) => data,
                    Err(crate::error::Error::NotFound) => continue,
                    Err(_) => return Err(failed()),
                };
                let (media_type, bytes) = self.page_image(&document.file_path, data, page).await?;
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

impl PageTool {
    async fn page_image(
        &self,
        path: &str,
        data: Vec<u8>,
        page: u32,
    ) -> Result<(&'static str, Vec<u8>), loamz_agents_kernel::ToolError> {
        use loamz_agents_kernel::ToolError;
        Ok(match media_type(path) {
            Some("application/pdf") => {
                let png = self
                    .0
                    .api
                    .reader
                    .render_page(path, data, page)
                    .await
                    .map_err(|why| ToolError::Failed(why.to_string()))?;
                ("image/png", png)
            }
            Some(picture) => (picture, data),
            None => {
                return Err(ToolError::Failed(
                    "only PDF pages and pictures can be shown; the search has this file's text"
                        .into(),
                ));
            }
        })
    }
}
