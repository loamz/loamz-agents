//! Where Loamz Data is and how this server signs in to it. The operator decides that once, for every workspace: a person's sign-in must
//! not be sent to an address that somebody typed.

use std::path::PathBuf;

use clap::Args;
use loamz_agents_integration::settings::{SettingsError, required, secret, text};

use crate::{Data, Exchange, LoamzData};

const DEFAULT_AUDIENCE: &str = "loamz-data";
const DEFAULT_CLIENT: &str = "loamz-agents";

#[derive(Args, Default)]
#[command(next_help_heading = "Loamz Data")]
#[group(id = "loamz-data")] // Two add-ons may not share one: it would be `Settings` for all
pub struct Settings {
    /// The address of Loamz Data. With it, an admin can connect a workspace to one of Data's.
    #[arg(long, env = "LOAMZ_AGENTS_DATA_URL")]
    data_url: Option<String>,
    /// The audience of Data's tokens. Default loamz-data.
    #[arg(long, env = "LOAMZ_AGENTS_DATA_AUDIENCE")]
    data_audience: Option<String>,
    /// The client this server exchanges a person's token with. Default loamz-agents.
    #[arg(long, env = "LOAMZ_AGENTS_EXCHANGE_CLIENT_ID")]
    exchange_client_id: Option<String>,
    /// The file holding that client's secret.
    #[arg(long, env = "LOAMZ_AGENTS_EXCHANGE_CLIENT_SECRET_FILE")]
    exchange_client_secret_file: Option<PathBuf>,
}

impl Settings {
    /// Nothing when the operator named no address. `sign_in` is where this server reaches the sign-in provider.
    pub fn connection_kind(&self, sign_in: &str) -> Result<Option<LoamzData>, SettingsError> {
        if text(self.data_url.as_ref()).is_none() {
            return Ok(None);
        }
        let base = required(self.data_url.as_ref(), "LOAMZ_AGENTS_DATA_URL", "")?;
        let client_secret = secret(None, self.exchange_client_secret_file.as_ref())?.ok_or(
            SettingsError::Missing {
                name: "LOAMZ_AGENTS_EXCHANGE_CLIENT_SECRET_FILE",
                hint: "the file holding this server's client secret for token exchange",
            },
        )?;

        let exchange = Exchange {
            endpoint: format!(
                "{}/protocol/openid-connect/token",
                sign_in.trim_end_matches('/')
            ),
            client_id: text(self.exchange_client_id.as_ref())
                .unwrap_or(DEFAULT_CLIENT)
                .to_owned(),
            client_secret,
        };
        let audience = text(self.data_audience.as_ref()).unwrap_or(DEFAULT_AUDIENCE);
        let data = Data::new(base, audience, exchange).map_err(|error| SettingsError::Invalid {
            name: "LOAMZ_AGENTS_DATA_URL",
            reason: error.to_string(),
        })?;
        Ok(Some(LoamzData::new(data)))
    }
}
