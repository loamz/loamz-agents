//! The volumes that knowledge is imported from. Whoever asks for a passage is asked for again at the place its file is in, so that nobody
//! finds in the index what they may not read in the original.

use std::{fmt, sync::Arc};

use loamz_agents_integration::{ActingAs, FileAccess, FileEntry, Files};
use loamz_agents_stores::ConnectionParts;

use super::LocalFiles;
use crate::{
    auth::Caller,
    connections::{LinkedConnection, WorkspaceConnections},
    error::{Error, Result},
    state::Shared,
};

/// How a volume is written down with an import and its documents: `<volume>` for one of this server, `<connection>/<volume>` for one of
/// a connection. A volume's own name has no slash in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VolumeName<'a> {
    pub connection: Option<&'a str>,
    pub volume: &'a str,
}

impl<'a> VolumeName<'a> {
    #[must_use]
    pub fn parse(written: &'a str) -> Self {
        match written.split_once('/') {
            Some((connection, volume)) => Self {
                connection: Some(connection),
                volume,
            },
            None => Self {
                connection: None,
                volume: written,
            },
        }
    }
}

impl fmt::Display for VolumeName<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(connection) = self.connection {
            write!(f, "{connection}/")?;
        }
        f.write_str(self.volume)
    }
}

/// Reads volumes with the rights of one person or agent.
#[derive(Clone)]
pub struct VolumeReader {
    own_files: Option<LocalFiles>, // None when the operator named no folder to keep files in
    connections: Arc<WorkspaceConnections>,
    workspace: String,
    acting: ActingAs,
    parts: Option<ConnectionParts>, // What an agent was given; a person sees all that they may see
}

/// What to ask a connection for its files with.
struct ConnectionFiles<'a> {
    files: &'a dyn Files,
    access: FileAccess<'a>,
}

impl VolumeReader {
    #[must_use]
    pub fn for_person(app: &Shared, workspace: &str, person: &Caller) -> Self {
        Self {
            own_files: app.files.clone(),
            connections: app.connections.clone(),
            workspace: workspace.to_owned(),
            acting: person.into(),
            parts: None,
        }
    }

    #[must_use]
    pub fn for_agent(
        app: &Shared,
        workspace: &str,
        acting: &ActingAs,
        parts: &ConnectionParts,
    ) -> Self {
        Self {
            own_files: app.files.clone(),
            connections: app.connections.clone(),
            workspace: workspace.to_owned(),
            acting: acting.clone(),
            parts: Some(parts.clone()),
        }
    }

    /// The files of a volume. `NotFound` when it is not there, or may not be seen.
    pub async fn list(&self, volume: &str) -> Result<Vec<FileEntry>> {
        let name = VolumeName::parse(volume);
        let Some(connection) = name.connection else {
            let files = self.own_files.as_ref().ok_or(Error::NotFound)?;
            return files.list(&self.workspace, name.volume).await;
        };
        let connection = self.connection(connection).await?;
        let there = self.files_of(&connection)?;
        Ok(there.files.list(&there.access, name.volume).await?)
    }

    pub async fn read(&self, volume: &str, path: &str, max_bytes: usize) -> Result<Vec<u8>> {
        let name = VolumeName::parse(volume);
        let Some(connection) = name.connection else {
            let files = self.own_files.as_ref().ok_or(Error::NotFound)?;
            return files
                .read(&self.workspace, name.volume, path, max_bytes)
                .await;
        };
        let connection = self.connection(connection).await?;
        let ConnectionFiles { files, access } = self.files_of(&connection)?;
        Ok(files.read(&access, name.volume, path, max_bytes).await?)
    }

    /// What to tell a person who named a volume that was not found.
    pub async fn not_found(&self, volume: &str) -> Error {
        let Some(connection) = VolumeName::parse(volume).connection else {
            return Error::NotFound;
        };
        match self.connection(connection).await {
            Ok(connection) => match connection.kind.files() {
                Some(files) => Error::Invalid(files.not_found_hint().into()),
                None => Error::Invalid("that connection has no files".into()),
            },
            Err(error) => error,
        }
    }

    async fn connection(&self, id: &str) -> Result<LinkedConnection> {
        let connection = self.connections.find(&self.workspace, id).await?;
        connection.ok_or(Error::NotFound)
    }

    fn files_of<'a>(&'a self, connection: &'a LinkedConnection) -> Result<ConnectionFiles<'a>> {
        let LinkedConnection { kind, link } = connection;
        let given = self.parts.as_ref().filter(|_| kind.about().has_parts);
        let parts = given.map(|given| given.get(link.prefix()).map_or(&[][..], Vec::as_slice));
        Ok(ConnectionFiles {
            files: kind.files().ok_or(Error::NotFound)?,
            access: FileAccess {
                link: link.as_ref(),
                acting: &self.acting,
                parts,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::VolumeName;

    #[test]
    fn a_volume_is_written_down_so_that_it_can_be_found_again() {
        for written in ["reports", "connection-1/reports"] {
            assert_eq!(VolumeName::parse(written).to_string(), written);
        }
        assert_eq!(VolumeName::parse("reports").connection, None);
        assert_eq!(VolumeName::parse("c1/reports").connection, Some("c1"));
    }
}
