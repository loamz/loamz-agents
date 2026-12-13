//! Agents: what a person in a workspace has made, as versions that never change, one of them published.

use std::collections::BTreeMap;

use sqlx::Row;

use crate::{
    Db, DbError, SkillRef, audit,
    clock::{new_id, now_ms},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    pub id: String,
    pub workspace: String,
    pub owner: String,
    pub name: String,
    /// 0 until a version is published.
    pub published_version: i64,
    /// The newest version (0 when none was saved).
    pub latest_version: i64,
    pub created_ms: i64,
    pub updated_ms: i64,
}

/// What an agent may use of each connection that has parts to choose from: their ids, by the name in front of the connection's tools. A
/// connection that is not named gives it no part.
pub type ConnectionParts = BTreeMap<String, Vec<String>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentVersion {
    pub agent_id: String,
    pub version: i64,
    pub instructions: String,
    /// The names of the tools the agent may use.
    pub tools: Vec<String>,
    pub connections: ConnectionParts,
    pub knowledge: Vec<String>,
    pub skills: Vec<SkillRef>,
    pub created_by: String,
    pub created_ms: i64,
}

/// What `save` answers: the agent, or that the name is taken.
#[derive(Debug, PartialEq, Eq)]
pub enum Saved<T> {
    Done(T),
    NameTaken,
}

#[derive(Clone)]
pub struct Agents {
    db: Db,
}

const AGENT: &str = "a.id, a.workspace, a.owner, a.name, a.published_version, a.created_ms, a.updated_ms, COALESCE((SELECT MAX(version) FROM agent_versions v WHERE v.agent_id = a.id), 0) AS latest";

fn agent_of(r: &sqlx::any::AnyRow) -> Result<Agent, DbError> {
    Ok(Agent {
        id: r.try_get("id")?,
        workspace: r.try_get("workspace")?,
        owner: r.try_get("owner")?,
        name: r.try_get("name")?,
        published_version: r.try_get("published_version")?,
        latest_version: r.try_get("latest")?,
        created_ms: r.try_get("created_ms")?,
        updated_ms: r.try_get("updated_ms")?,
    })
}

fn version_of(r: &sqlx::any::AnyRow) -> Result<AgentVersion, DbError> {
    let list = |s: String| serde_json::from_str::<Vec<String>>(&s).unwrap_or_default();
    Ok(AgentVersion {
        agent_id: r.try_get("agent_id")?,
        version: r.try_get("version")?,
        instructions: r.try_get("instructions")?,
        tools: list(r.try_get("tools")?),
        connections: serde_json::from_str(&r.try_get::<String, _>("connections")?)?,
        knowledge: list(r.try_get("knowledge")?),
        skills: serde_json::from_str(&r.try_get::<String, _>("skills")?)
            .map_err(|err| sqlx::Error::Decode(Box::new(err)))?,
        created_by: r.try_get("created_by")?,
        created_ms: r.try_get("created_ms")?,
    })
}

impl Agents {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Makes an agent with its first version (nothing is published yet).
    pub async fn create(
        &self,
        workspace: &str,
        owner: &str,
        name: &str,
        first: &NewVersion<'_>,
    ) -> Result<Saved<Agent>, DbError> {
        let id = new_id();
        let now = now_ms();
        let mut tx = self.db.change(workspace).await?;
        // Looked at under the workspace's lock, so two people cannot both find the name free.
        let taken: i64 =
            sqlx::query("SELECT COUNT(*) AS n FROM agents WHERE workspace = $1 AND name = $2")
                .bind(workspace)
                .bind(name)
                .fetch_one(&mut *tx)
                .await?
                .try_get("n")?;
        if taken > 0 {
            return Ok(Saved::NameTaken);
        }
        sqlx::query("INSERT INTO agents (id, workspace, owner, name, published_version, created_ms, updated_ms) VALUES ($1, $2, $3, $4, 0, $5, $5)")
            .bind(&id)
            .bind(workspace)
            .bind(owner)
            .bind(name)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        insert_version(&mut tx, &id, 1, first, owner, now).await?;
        audit::record(&mut tx, now, owner, "agent.create", &id, name).await?;
        tx.commit().await?;
        Ok(Saved::Done(
            self.get(workspace, &id)
                .await?
                .ok_or(sqlx::Error::RowNotFound)?,
        ))
    }

    /// The agents of a workspace, by name. A person sees the ones they made and the ones that are published.
    pub async fn list(&self, workspace: &str, person: &str) -> Result<Vec<Agent>, DbError> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!("SELECT {AGENT} FROM agents a WHERE a.workspace = $1 AND (a.owner = $2 OR a.published_version > 0) ORDER BY a.name")))
            .bind(workspace)
            .bind(person)
            .fetch_all(self.db.pool())
            .await?;
        rows.iter().map(agent_of).collect()
    }

    pub async fn get(&self, workspace: &str, id: &str) -> Result<Option<Agent>, DbError> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {AGENT} FROM agents a WHERE a.workspace = $1 AND a.id = $2"
        )))
        .bind(workspace)
        .bind(id)
        .fetch_optional(self.db.pool())
        .await?;
        row.as_ref().map(agent_of).transpose()
    }

    pub async fn version(
        &self,
        agent_id: &str,
        version: i64,
    ) -> Result<Option<AgentVersion>, DbError> {
        let row = sqlx::query("SELECT agent_id, version, instructions, tools, connections, knowledge, skills, created_by, created_ms FROM agent_versions WHERE agent_id = $1 AND version = $2")
            .bind(agent_id)
            .bind(version)
            .fetch_optional(self.db.pool())
            .await?;
        row.as_ref().map(version_of).transpose()
    }

    pub async fn versions(&self, agent_id: &str) -> Result<Vec<AgentVersion>, DbError> {
        let rows = sqlx::query("SELECT agent_id, version, instructions, tools, connections, knowledge, skills, created_by, created_ms FROM agent_versions WHERE agent_id = $1 ORDER BY version DESC")
            .bind(agent_id)
            .fetch_all(self.db.pool())
            .await?;
        rows.iter().map(version_of).collect()
    }

    /// Saves a new version (the next number). Only the agent's owner does this; the caller checks.
    pub async fn add_version(
        &self,
        agent: &Agent,
        version: &NewVersion<'_>,
        by: &str,
    ) -> Result<i64, DbError> {
        let now = now_ms();
        let mut tx = self.db.change(&agent.workspace).await?;
        // The next number is read under the lock: what the caller saw may be old.
        let next: i64 = sqlx::query(
            "SELECT COALESCE(MAX(version), 0) + 1 AS n FROM agent_versions WHERE agent_id = $1",
        )
        .bind(&agent.id)
        .fetch_one(&mut *tx)
        .await?
        .try_get("n")?;
        insert_version(&mut tx, &agent.id, next, version, by, now).await?;
        sqlx::query("UPDATE agents SET updated_ms = $1 WHERE id = $2")
            .bind(now)
            .bind(&agent.id)
            .execute(&mut *tx)
            .await?;
        audit::record(
            &mut tx,
            now,
            by,
            "agent.version",
            &agent.id,
            &next.to_string(),
        )
        .await?;
        tx.commit().await?;
        Ok(next)
    }

    /// Publishes a version, or with 0 takes the agent back from the workspace.
    pub async fn publish(&self, agent: &Agent, version: i64, by: &str) -> Result<(), DbError> {
        let now = now_ms();
        let mut tx = self.db.change(&agent.workspace).await?;
        sqlx::query("UPDATE agents SET published_version = $1, updated_ms = $2 WHERE id = $3")
            .bind(version)
            .bind(now)
            .bind(&agent.id)
            .execute(&mut *tx)
            .await?;
        let action = if version == 0 {
            "agent.unpublish"
        } else {
            "agent.publish"
        };
        audit::record(&mut tx, now, by, action, &agent.id, &version.to_string()).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn delete(&self, agent: &Agent, by: &str) -> Result<(), DbError> {
        let mut tx = self.db.change(&agent.workspace).await?;
        sqlx::query("DELETE FROM agents WHERE id = $1")
            .bind(&agent.id)
            .execute(&mut *tx)
            .await?;
        let deployments = crate::deployments::agent_deleted(&mut tx, &agent.id).await?;
        audit::record(
            &mut tx,
            now_ms(),
            by,
            "agent.delete",
            &agent.id,
            &agent.name,
        )
        .await?;
        tx.commit().await?;
        crate::deployments::stop_deployments(&self.db, &deployments).await
    }
}

/// The definition of one version, before it has a number.
pub struct NewVersion<'a> {
    pub instructions: &'a str,
    pub tools: &'a [String],
    pub connections: &'a ConnectionParts,
    pub knowledge: &'a [String],
    pub skills: &'a [SkillRef],
}

async fn insert_version(
    tx: &mut sqlx::AnyConnection,
    agent_id: &str,
    version: i64,
    v: &NewVersion<'_>,
    by: &str,
    now: i64,
) -> Result<(), DbError> {
    sqlx::query("INSERT INTO agent_versions (agent_id, version, instructions, tools, connections, knowledge, skills, created_by, created_ms) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)")
        .bind(agent_id)
        .bind(version)
        .bind(v.instructions)
        .bind(serde_json::to_string(v.tools).unwrap_or_else(|_| "[]".into()))
        .bind(serde_json::to_string(v.connections)?)
        .bind(serde_json::to_string(v.knowledge).unwrap_or_else(|_| "[]".into()))
        .bind(serde_json::to_string(v.skills).map_err(|err| sqlx::Error::Encode(Box::new(err)))?)
        .bind(by)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    Ok(())
}
