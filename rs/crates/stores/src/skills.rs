//! Workspace skills and their immutable versions.

use serde::{Deserialize, Serialize};
use sqlx::{AnyConnection, Row, any::AnyRow};

use crate::{
    Db, DbError, audit,
    clock::{new_id, now_ms},
};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct SkillRef {
    pub id: String,
    pub name: String,
    pub version: i64,
}

pub struct SkillInfo {
    pub reference: SkillRef,
    pub description: String,
    pub published_version: i64,
    pub mine: bool,
}

pub struct Skill {
    pub info: SkillInfo,
    pub markdown: String,
}

pub struct NewSkill<'a> {
    pub name: &'a str,
    pub description: &'a str,
    pub markdown: &'a str,
}

#[derive(Clone)]
pub struct Skills(Db);

impl Skills {
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self(db)
    }

    pub async fn create(
        &self,
        workspace: &str,
        owner: &str,
        skill: &NewSkill<'_>,
    ) -> Result<bool, DbError> {
        let id = new_id();
        let now = now_ms();
        let mut tx = self.0.change(workspace).await?;
        let inserted = sqlx::query("INSERT INTO skills (id, workspace, owner, name) VALUES ($1, $2, $3, $4) ON CONFLICT(workspace, name) DO NOTHING")
            .bind(&id).bind(workspace).bind(owner).bind(skill.name)
            .execute(&mut *tx).await?.rows_affected();
        if inserted == 0 {
            return Ok(false);
        }
        insert(&mut tx, &id, 1, skill).await?;
        audit::record(&mut tx, now, owner, "skill.create", &id, skill.name).await?;
        tx.commit().await?;
        Ok(true)
    }

    pub async fn list(&self, workspace: &str, person: &str) -> Result<Vec<SkillInfo>, DbError> {
        let rows = sqlx::query("SELECT s.id, s.name, s.owner, s.published_version, v.version, v.description FROM skills s JOIN skill_versions v ON v.skill_id = s.id AND v.version = CASE WHEN s.owner = $2 THEN (SELECT MAX(version) FROM skill_versions WHERE skill_id = s.id) ELSE s.published_version END WHERE s.workspace = $1 ORDER BY s.name")
            .bind(workspace).bind(person).fetch_all(self.0.pool()).await?;
        rows.iter().map(|row| info(row, person)).collect()
    }

    /// With zero, return the latest visible version. Only the owner can read drafts or older versions through the catalog.
    pub async fn get(
        &self,
        workspace: &str,
        person: &str,
        name: &str,
        version: i64,
    ) -> Result<Option<Skill>, DbError> {
        let row = sqlx::query("SELECT s.id, s.name, s.owner, s.published_version, v.version, v.description, v.markdown FROM skills s JOIN skill_versions v ON v.skill_id = s.id AND v.version = CASE WHEN $4 > 0 THEN $4 WHEN s.owner = $2 THEN (SELECT MAX(version) FROM skill_versions WHERE skill_id = s.id) ELSE s.published_version END WHERE s.workspace = $1 AND s.name = $3 AND (s.owner = $2 OR s.published_version = v.version)")
            .bind(workspace).bind(person).bind(name).bind(version).fetch_optional(self.0.pool()).await?;
        row.as_ref().map(|row| skill_of(row, person)).transpose()
    }

    pub async fn published(
        &self,
        workspace: &str,
        name: &str,
    ) -> Result<Option<SkillRef>, DbError> {
        let row = sqlx::query("SELECT id, name, published_version AS version FROM skills WHERE workspace = $1 AND name = $2 AND published_version > 0")
            .bind(workspace).bind(name).fetch_optional(self.0.pool()).await?;
        row.as_ref().map(reference).transpose()
    }

    /// A reference came from a published version at attachment time; unpublishing or deleting revokes it.
    pub async fn attached(
        &self,
        workspace: &str,
        pinned: &SkillRef,
        with_markdown: bool,
    ) -> Result<Option<Skill>, DbError> {
        let row = sqlx::query("SELECT s.id, s.name, s.owner, s.published_version, v.version, v.description, CASE WHEN $5 THEN v.markdown ELSE '' END AS markdown FROM skills s JOIN skill_versions v ON v.skill_id = s.id WHERE s.workspace = $1 AND s.id = $2 AND s.name = $3 AND v.version = $4 AND s.published_version > 0")
            .bind(workspace).bind(&pinned.id).bind(&pinned.name).bind(pinned.version).bind(with_markdown).fetch_optional(self.0.pool()).await?;
        row.as_ref().map(|row| skill_of(row, "")).transpose()
    }

    pub async fn save(
        &self,
        workspace: &str,
        owner: &str,
        skill: &NewSkill<'_>,
    ) -> Result<Option<i64>, DbError> {
        let now = now_ms();
        let mut tx = self.0.change(workspace).await?;
        let Some(id) = owned_id(&mut tx, workspace, owner, skill.name).await? else {
            return Ok(None);
        };
        let next: i64 =
            sqlx::query("SELECT MAX(version) + 1 AS next FROM skill_versions WHERE skill_id = $1")
                .bind(&id)
                .fetch_one(&mut *tx)
                .await?
                .try_get("next")?;
        insert(&mut tx, &id, next, skill).await?;
        audit::record(&mut tx, now, owner, "skill.version", &id, &next.to_string()).await?;
        tx.commit().await?;
        Ok(Some(next))
    }

    pub async fn publish(
        &self,
        workspace: &str,
        owner: &str,
        name: &str,
        version: i64,
    ) -> Result<bool, DbError> {
        let now = now_ms();
        let mut tx = self.0.change(workspace).await?;
        let Some(id) = owned_id(&mut tx, workspace, owner, name).await? else {
            return Ok(false);
        };
        let changed = sqlx::query("UPDATE skills SET published_version = $1 WHERE id = $2 AND ($1 = 0 OR EXISTS (SELECT 1 FROM skill_versions WHERE skill_id = $2 AND version = $1))")
            .bind(version).bind(&id).execute(&mut *tx).await?.rows_affected();
        if changed == 0 {
            return Ok(false);
        }
        let action = if version == 0 {
            "skill.unpublish"
        } else {
            "skill.publish"
        };
        audit::record(&mut tx, now, owner, action, &id, &version.to_string()).await?;
        tx.commit().await?;
        Ok(true)
    }

    pub async fn delete(&self, workspace: &str, owner: &str, name: &str) -> Result<bool, DbError> {
        let now = now_ms();
        let mut tx = self.0.change(workspace).await?;
        let Some(id) = owned_id(&mut tx, workspace, owner, name).await? else {
            return Ok(false);
        };
        sqlx::query("DELETE FROM skills WHERE id = $1")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        audit::record(&mut tx, now, owner, "skill.delete", &id, name).await?;
        tx.commit().await?;
        Ok(true)
    }
}

fn reference(row: &AnyRow) -> Result<SkillRef, DbError> {
    Ok(SkillRef {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        version: row.try_get("version")?,
    })
}

fn info(row: &AnyRow, person: &str) -> Result<SkillInfo, DbError> {
    Ok(SkillInfo {
        reference: reference(row)?,
        description: row.try_get("description")?,
        published_version: row.try_get("published_version")?,
        mine: row.try_get::<String, _>("owner")? == person,
    })
}

fn skill_of(row: &AnyRow, person: &str) -> Result<Skill, DbError> {
    Ok(Skill {
        info: info(row, person)?,
        markdown: row.try_get("markdown")?,
    })
}

async fn owned_id(
    connection: &mut AnyConnection,
    workspace: &str,
    owner: &str,
    name: &str,
) -> Result<Option<String>, DbError> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM skills WHERE workspace = $1 AND owner = $2 AND name = $3",
    )
    .bind(workspace)
    .bind(owner)
    .bind(name)
    .fetch_optional(connection)
    .await?)
}

async fn insert(
    connection: &mut AnyConnection,
    id: &str,
    version: i64,
    skill: &NewSkill<'_>,
) -> Result<(), DbError> {
    sqlx::query("INSERT INTO skill_versions (skill_id, version, description, markdown) VALUES ($1, $2, $3, $4)")
        .bind(id).bind(version).bind(skill.description).bind(skill.markdown)
        .execute(connection).await?;
    Ok(())
}
