//! The tool that shows a model a file of its conversation: a chart its Python saved, or a page of something the person sent.

use async_trait::async_trait;
use loamz_agents_kernel::{Attachment, Tool, ToolError, ToolOutput, ToolSpec};
use loamz_agents_knowledge::ReadError;
use serde_json::{Value, json};

use super::attach::{bytes, is_what_it_says};
use crate::{error::Error, files::media_type, state::Shared};

pub(super) struct ViewFile {
    pub app: Shared,
    pub workspace: String,
    pub session: String,
}

#[async_trait]
impl Tool for ViewFile {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "view_file".into(),
            description: "Shows you a picture, or a page of a PDF, from this conversation's files: what the person attached and what your Python saved in /workspace. After saving a chart, call this to look at it.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "The file's name, as attached or as saved."},
                    "page": {"type": "integer", "minimum": 1, "description": "For a PDF; the first when left out."}
                },
                "required": ["path"],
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
        arguments: Value,
    ) -> Result<loamz_agents_kernel::Answer, ToolError> {
        let path = arguments["path"]
            .as_str()
            .ok_or_else(|| ToolError::Failed("a path is needed".into()))?;
        let path = path.strip_prefix("/workspace/").unwrap_or(path);
        let page = arguments["page"]
            .as_u64()
            .and_then(|p| u32::try_from(p).ok())
            .unwrap_or(1);
        let kind = media_type(path)
            .ok_or_else(|| ToolError::Failed("only pictures and PDFs can be shown".into()))?;
        let data = bytes(&self.app, &self.workspace, &self.session, path)
            .await
            .map_err(|error| match error {
                Error::NotFound => ToolError::Failed(format!("there is no file {path}")),
                _ => ToolError::Failed("the file could not be opened".into()),
            })?;
        if !is_what_it_says(kind, &data) {
            return Err(ToolError::Failed(format!(
                "{path} is not the file its name says"
            )));
        }
        let (text, kind, data) = if kind == "application/pdf" {
            let png = self
                .app
                .knowledge
                .reader
                .render_page(path, data, page)
                .await
                .map_err(|why| match why {
                    ReadError::Unreadable(why) | ReadError::Unavailable(why) => {
                        ToolError::Failed(why)
                    }
                })?;
            (format!("{path}, page {page}:"), "image/png", png)
        } else {
            (format!("{path}:"), kind, data)
        };
        Ok(ToolOutput {
            text,
            attachments: vec![Attachment {
                name: path.into(),
                media_type: kind.into(),
                bytes: data.into(),
            }],
        }
        .into())
    }
}
