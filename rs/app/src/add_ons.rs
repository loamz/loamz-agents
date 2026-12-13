//! The add-ons this program is built with. To add one: a feature and a dependency in `Cargo.toml`, its settings here, and a line in
//! [`AddOnSettings::registry`]. Without any, the server still runs.

use clap::Args;
use loamz_agents_integration::{Registry, settings::SettingsError};

#[derive(Args)]
pub struct AddOnSettings {
    #[cfg(feature = "loamz-data")]
    #[command(flatten)]
    loamz_data: loamz_agents_loamz_data::Settings,

    #[cfg(feature = "mcp")]
    #[command(flatten)]
    mcp: loamz_agents_mcp::Settings,

    #[cfg(feature = "exa")]
    #[command(flatten)]
    exa: loamz_agents_exa::Settings,

    #[cfg(feature = "document-reader")]
    #[command(flatten)]
    document_reader: loamz_agents_document_reader::Settings,
}

impl AddOnSettings {
    /// What the operator set up. `sign_in` is where this server reaches the sign-in provider.
    #[allow(
        clippy::unnecessary_wraps,
        unused_mut,
        unused_variables,
        clippy::unused_self
    )] // With fewer add-ons, less of this is needed
    pub fn registry(&self, sign_in: &str) -> Result<Registry, SettingsError> {
        let mut registry = Registry::default();

        #[cfg(feature = "loamz-data")]
        if let Some(data) = self.loamz_data.connection_kind(sign_in)? {
            registry.add_connection_kind(std::sync::Arc::new(data));
        }

        #[cfg(feature = "mcp")]
        registry.add_connection_kind(std::sync::Arc::new(self.mcp.connection_kind()));

        #[cfg(feature = "exa")]
        if let Some(search) = self.exa.web_search()? {
            registry.set_web_search(std::sync::Arc::new(search));
        }

        #[cfg(feature = "document-reader")]
        if let Some(reader) = self.document_reader.document_reader()? {
            registry.add_document_reader(std::sync::Arc::new(reader));
        }

        Ok(registry)
    }
}
