//! Who may add, change and remove a connection, and what has to be true of it. Knows nothing of HTTP.

use loamz_agents_integration::{About, ActingAs, NewAddress};
use loamz_agents_stores::{Connection, ConnectionCreated, Connections, NewConnection};

use super::{LinkedConnection, WorkspaceConnections};
use crate::{
    error::{Error, Result},
    member::{Member, Standing},
    state::Shared,
};

const MAX_NAME_BYTES: usize = 64;
const MAX_ADDRESS_BYTES: usize = 2048;
const MIN_SECRET_BYTES: usize = 8;
const MAX_SECRET_BYTES: usize = 4096;

/// What a person typed to add a connection.
pub(super) struct Draft<'a> {
    pub kind: &'a str,
    pub name: Option<&'a str>,
    pub address: &'a str,
    pub secret: Option<&'a str>,
}

/// The name stands in the names of tools, so it is made of what those may have.
fn is_valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_BYTES
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn check_secret(secret: &str, shown: &[&str]) -> Result<()> {
    let usable = (MIN_SECRET_BYTES..=MAX_SECRET_BYTES).contains(&secret.len())
        && secret.bytes().all(|b| b.is_ascii_graphic());
    // A secret that is also the name or in the address would be shown to everybody.
    let shown_elsewhere = shown.iter().any(|text| text.contains(secret));
    if usable && !shown_elsewhere {
        return Ok(());
    }
    Err(Error::Invalid(format!(
        "a secret is {MIN_SECRET_BYTES} to {MAX_SECRET_BYTES} characters without spaces, and stands nowhere else"
    )))
}

fn check_may_add(m: &Member, about: &About) -> Result<()> {
    if !m.standing.may_build() {
        return Err(Error::NotFound);
    }
    if about.only_admins_add && m.standing != Standing::Admin {
        return Err(Error::Invalid(format!(
            "only an admin of the workspace connects it to {}",
            about.title
        )));
    }
    Ok(())
}

/// Whether the person may give the connection another secret or remove it: an admin, and whoever added it when members may add its kind.
pub(super) fn may_change(
    connections: &WorkspaceConnections,
    m: &Member,
    connection: &Connection,
) -> bool {
    let kind = connections.kind(&connection.kind);
    let members_add_it = kind.is_some_and(|kind| !kind.about().only_admins_add);
    let added_it = connection.owner == m.caller.subject;
    m.standing == Standing::Admin || (members_add_it && added_it && m.standing.may_build())
}

impl WorkspaceConnections {
    /// The name a new connection gets: that of its kind, when a workspace has one of it.
    fn name_for<'a>(&self, about: &About, given: Option<&'a str>) -> Result<&'a str>
    where
        'static: 'a,
    {
        if about.one_per_workspace {
            return Ok(about.kind);
        }
        let name = given.unwrap_or_default();
        if !is_valid_name(name) {
            return Err(Error::Invalid(
                "use letters, numbers, dash or underscore in a connection name".into(),
            ));
        }
        if self.kind(name).is_some() {
            return Err(Error::Invalid(format!("{name} is the name of a kind")));
        }
        Ok(name)
    }

    /// A system is reached in one way only, so an address that a kind claims is not taken by another kind.
    fn refuse_claimed(&self, address: &str, by_kind: &str) -> Result<()> {
        let others = self.kinds().iter().map(|kind| (kind, kind.about()));
        let claimed = others
            .filter(|(_, about)| about.kind != by_kind)
            .find(|(kind, _)| kind.claims(address));
        match claimed {
            None => Ok(()),
            Some((_, about)) => Err(Error::Invalid(format!(
                "this address is {0}'s: connect to it as {0}",
                about.title
            ))),
        }
    }
}

pub(super) async fn add(app: &Shared, m: &Member, draft: &Draft<'_>) -> Result<Connection> {
    let connections = &app.connections;
    let kind = connections.kind(draft.kind).ok_or_else(|| {
        Error::Invalid("this server does not connect to that kind of system".into())
    })?;
    let about = kind.about();
    check_may_add(m, about)?;

    let name = connections.name_for(about, draft.name)?;
    if draft.address.len() > MAX_ADDRESS_BYTES {
        return Err(Error::Invalid("the address is too long".into()));
    }
    if let Some(secret) = draft.secret {
        check_secret(secret, &[draft.address, name])?;
    }
    connections.refuse_claimed(draft.address, about.kind)?;
    let address = kind
        .check(&NewAddress {
            address: draft.address,
            secret: draft.secret,
            person: &ActingAs::from(&m.caller),
        })
        .await?;

    // The secret is kept first: a connection that is there can be used.
    let secret_ref = connections.keep_secret(draft.secret).await?;
    let new = NewConnection {
        id: &Connections::new_id(),
        workspace: &m.ws,
        kind: about.kind,
        name,
        address: &address,
        secret_ref: &secret_ref,
        owner: &m.caller.subject,
    };
    let taken = match connections.store.create(&new).await {
        Ok(ConnectionCreated::Done(connection)) => return Ok(connection),
        Ok(ConnectionCreated::NameTaken) if !about.one_per_workspace => Error::Conflict(format!(
            "the name {name} is in use, or was before. Choose another: agents find tools by it"
        )),
        Ok(ConnectionCreated::NameTaken | ConnectionCreated::AddressTaken) => Error::Conflict(
            format!("the workspace is connected to this {} already", about.title),
        ),
        Err(error) => error.into(),
    };
    connections.destroy_secret(&secret_ref).await?;
    Err(taken)
}

/// Gives a connection another secret, or with none takes away the one it has.
pub(super) async fn change_secret(
    app: &Shared,
    m: &Member,
    id: &str,
    secret: Option<&str>,
) -> Result<()> {
    let connections = &app.connections;
    let connection = connections.store.get(&m.ws, id).await?;
    let connection = connection.ok_or(Error::NotFound)?;
    if !may_change(connections, m, &connection) {
        return Err(Error::NotFound);
    }
    if let Some(secret) = secret {
        let kind = connections.kind(&connection.kind).ok_or(Error::NotFound)?;
        check_secret(secret, &[&connection.address, &connection.name])?;
        kind.check(&NewAddress {
            address: &connection.address,
            secret: Some(secret),
            person: &ActingAs::from(&m.caller),
        })
        .await?;
    }

    let new_ref = connections.keep_secret(secret).await?;
    let replaced = connections
        .store
        .replace_secret(&m.ws, id, &new_ref, &m.caller.subject)
        .await?;
    let Some(old_ref) = replaced else {
        // Somebody removed the connection in the meantime.
        connections.destroy_secret(&new_ref).await?;
        return Err(Error::NotFound);
    };
    if connections.destroy_secret(&old_ref).await.is_err() {
        tracing::warn!(reference = %old_ref, "an old connection secret could not be destroyed");
    }
    Ok(())
}

/// Removes a connection and destroys its secret. Asked again, it destroys a secret that was left the first time.
pub(super) async fn remove(app: &Shared, m: &Member, id: &str) -> Result<()> {
    let connections = &app.connections;
    let connection = connections.store.get(&m.ws, id).await?;
    let allowed = match &connection {
        Some(connection) => may_change(connections, m, connection),
        None => m.standing == Standing::Admin,
    };
    if !allowed {
        return Err(Error::NotFound);
    }

    let one_per_workspace = connection.is_some_and(|c| c.name == c.kind);
    let deleted = connections
        .store
        .delete(&m.ws, id, one_per_workspace, &m.caller.subject)
        .await?
        .ok_or(Error::NotFound)?;
    connections.destroy_secret(&deleted.secret_ref).await?;
    Ok(connections.store.finish_delete(&m.ws, id).await?)
}

/// Checks that the system still takes the connection as it is, and answers.
pub(super) async fn test(m: &Member, connection: &LinkedConnection) -> Result<()> {
    let LinkedConnection { kind, link } = connection;
    let now = link.open().await?;
    kind.check(&NewAddress {
        address: &now.address,
        secret: now.secret.as_deref(),
        person: &ActingAs::from(&m.caller),
    })
    .await?;
    kind.offers(link.as_ref()).await?;
    Ok(())
}
