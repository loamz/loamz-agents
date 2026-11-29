from __future__ import annotations

import asyncio
import json
import time
from typing import Any

from loamz.engine.sql import Database, Row, Tx, migrate
from loamz.server.agents.features.directory.agents.model import AgentLimits, AgentProfile, Look

COMPONENT = "directory.agents"
SCRIPTS = [
    """
    CREATE TABLE IF NOT EXISTS directory_agents (
        tenant_id TEXT NOT NULL,
        id TEXT NOT NULL,
        user_id TEXT NOT NULL,
        name TEXT NOT NULL,
        role TEXT NOT NULL,
        instructions TEXT NOT NULL,
        allowed_tools TEXT,
        model TEXT,
        avatar_key TEXT,
        created_at DOUBLE PRECISION NOT NULL,
        updated_at DOUBLE PRECISION NOT NULL,
        PRIMARY KEY (tenant_id, id)
    );
    CREATE INDEX IF NOT EXISTS directory_agents_owner_idx
        ON directory_agents (tenant_id, user_id, created_at, id);
    CREATE TABLE IF NOT EXISTS directory_contacts (
        tenant_id TEXT NOT NULL,
        agent_id TEXT NOT NULL,
        contact_id TEXT NOT NULL,
        note TEXT NOT NULL,
        PRIMARY KEY (tenant_id, agent_id, contact_id)
    );
    """,
    # Each agent's own marketplace skills, tools and connectors (a JSON list of listing ids).
    "ALTER TABLE directory_agents ADD COLUMN abilities TEXT;",
    # Which tools of each connector this agent may use (a JSON object: connector id -> tool name -> allow | ask).
    "ALTER TABLE directory_agents ADD COLUMN tool_access TEXT;",
    # Its icon and colour when it has no photo (a JSON object: {"icon": ..., "color": ...}).
    "ALTER TABLE directory_agents ADD COLUMN look TEXT;",
    # The Loamz Data workspace it belongs to, when it has one.
    "ALTER TABLE directory_agents ADD COLUMN data_workspace TEXT;",
    """
    ALTER TABLE directory_agents ADD COLUMN status TEXT NOT NULL DEFAULT 'draft';
    ALTER TABLE directory_agents ADD COLUMN published_version INTEGER;
    ALTER TABLE directory_agents ADD COLUMN risk_tier TEXT NOT NULL DEFAULT 'low';
    ALTER TABLE directory_agents ADD COLUMN limits_json TEXT;
    CREATE TABLE agent_versions (tenant_id TEXT NOT NULL, agent_id TEXT NOT NULL, owner TEXT NOT NULL, version INTEGER NOT NULL,
      definition TEXT NOT NULL, created_at DOUBLE PRECISION NOT NULL, PRIMARY KEY (tenant_id, agent_id, version));
    CREATE TABLE agent_audit (id TEXT PRIMARY KEY, tenant_id TEXT NOT NULL, workspace_id TEXT NOT NULL, actor TEXT NOT NULL,
      action TEXT NOT NULL, agent_id TEXT NOT NULL, run_id TEXT NOT NULL, at DOUBLE PRECISION NOT NULL);
    CREATE INDEX agent_audit_tenant_time ON agent_audit (tenant_id, at, id);
    CREATE TABLE agent_workspace_limits (tenant_id TEXT NOT NULL, workspace_id TEXT NOT NULL, limits_json TEXT NOT NULL,
      PRIMARY KEY (tenant_id, workspace_id));
    """,
    "ALTER TABLE directory_agents ADD COLUMN data_catalogs TEXT;",
]

_COLUMNS = "id, tenant_id, user_id, name, role, instructions, allowed_tools, abilities, tool_access, model, avatar_key, look, data_workspace, status, published_version, risk_tier, limits_json, created_at, data_catalogs"


def _profile(row: Row) -> AgentProfile:
    tools = row["allowed_tools"]
    return AgentProfile(
        id=row["id"],
        tenant_id=row["tenant_id"],
        user_id=row["user_id"],
        name=row["name"],
        role=row["role"],
        instructions=row["instructions"],
        allowed_tools=None if tools is None else tuple(json.loads(tools)),
        abilities=tuple(json.loads(row["abilities"] or "[]")),
        tool_access=json.loads(row["tool_access"] or "{}"),
        model=row["model"],
        avatar_key=row["avatar_key"],
        look=Look.model_validate_json(row["look"]) if row["look"] else None,
        data_workspace=row["data_workspace"],
        status=row["status"],
        published_version=row["published_version"],
        risk_tier=row["risk_tier"],
        limits=AgentLimits.model_validate_json(row["limits_json"]) if row["limits_json"] else None,
        created_at=row["created_at"],
        data_catalogs=tuple(json.loads(row["data_catalogs"] or "[]")),
    )


class AgentsStore:
    """Agent profiles and contacts. Every statement is keyed by the tenant, and a person's reads by the user too."""

    def __init__(self, database: Database) -> None:
        self._db = database
        self._ready = False
        self._migrating = asyncio.Lock()

    async def _ensure(self) -> None:
        if self._ready:
            return
        # Two first calls at once must not both run the scripts (an ALTER TABLE cannot be applied twice).
        async with self._migrating:
            if not self._ready:
                await migrate(self._db, COMPONENT, SCRIPTS)
                self._ready = True

    async def _tx(self) -> Any:
        await self._ensure()
        return self._db.transaction()

    async def insert(self, profile: AgentProfile) -> None:
        async with await self._tx() as tx:
            await tx.execute(
                f"INSERT INTO directory_agents ({_COLUMNS}, updated_at) "
                "VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                profile.id,
                profile.tenant_id,
                profile.user_id,
                profile.name,
                profile.role,
                profile.instructions,
                None if profile.allowed_tools is None else json.dumps(profile.allowed_tools),
                json.dumps(profile.abilities),
                json.dumps(profile.tool_access),
                profile.model,
                profile.avatar_key,
                None if profile.look is None else profile.look.model_dump_json(),
                profile.data_workspace,
                profile.status,
                profile.published_version,
                profile.risk_tier,
                profile.limits.model_dump_json() if profile.limits else None,
                profile.created_at,
                json.dumps(profile.data_catalogs),
                profile.created_at,
            )
            await self.audit(
                tx,
                profile.tenant_id,
                profile.data_workspace or "",
                profile.user_id,
                "agent.create",
                profile.id,
            )

    async def get(self, tenant_id: str, user_id: str, agent_id: str) -> AgentProfile | None:
        async with await self._tx() as tx:
            row = await tx.fetchone(
                f"SELECT {_COLUMNS} FROM directory_agents "
                "WHERE tenant_id = ? AND user_id = ? AND id = ?",
                tenant_id,
                user_id,
                agent_id,
            )
        return None if row is None else _profile(row)

    async def list(self, tenant_id: str, user_id: str) -> list[AgentProfile]:
        async with await self._tx() as tx:
            rows = await tx.fetchall(
                f"SELECT {_COLUMNS} FROM directory_agents "
                "WHERE tenant_id = ? AND user_id = ? ORDER BY created_at, id",
                tenant_id,
                user_id,
            )
        return [_profile(r) for r in rows]

    async def many(self, tenant_id: str, user_id: str, ids: list[str]) -> list[AgentProfile]:
        """The caller's own agents among `ids`, oldest first."""
        if not ids:
            return []
        marks = ", ".join("?" for _ in ids)
        async with await self._tx() as tx:
            rows = await tx.fetchall(
                f"SELECT {_COLUMNS} FROM directory_agents "
                f"WHERE tenant_id = ? AND user_id = ? AND id IN ({marks}) ORDER BY created_at, id",
                tenant_id,
                user_id,
                *ids,
            )
        return [_profile(r) for r in rows]

    async def update(self, profile: AgentProfile) -> None:
        async with await self._tx() as tx:
            await tx.lock(f"agent:{profile.tenant_id}:{profile.id}")
            await tx.execute(
                "UPDATE directory_agents SET name = ?, role = ?, instructions = ?, allowed_tools = ?, "
                "abilities = ?, tool_access = ?, model = ?, avatar_key = ?, look = ?, risk_tier = ?, limits_json = ?, data_catalogs = ?, updated_at = ? WHERE tenant_id = ? AND user_id = ? AND id = ?",
                profile.name,
                profile.role,
                profile.instructions,
                None if profile.allowed_tools is None else json.dumps(profile.allowed_tools),
                json.dumps(profile.abilities),
                json.dumps(profile.tool_access),
                profile.model,
                profile.avatar_key,
                None if profile.look is None else profile.look.model_dump_json(),
                profile.risk_tier,
                profile.limits.model_dump_json() if profile.limits else None,
                json.dumps(profile.data_catalogs),
                time.time(),
                profile.tenant_id,
                profile.user_id,
                profile.id,
            )
            await self.audit(
                tx,
                profile.tenant_id,
                profile.data_workspace or "",
                profile.user_id,
                "agent.update",
                profile.id,
            )

    async def delete(self, tenant_id: str, user_id: str, agent_id: str) -> bool:
        async with await self._tx() as tx:
            await tx.lock(f"agent:{tenant_id}:{agent_id}")
            row = await tx.fetchone(
                "SELECT data_workspace FROM directory_agents WHERE tenant_id = ? AND user_id = ? AND id = ?",
                tenant_id,
                user_id,
                agent_id,
            )
            if row is None:
                return False
            await tx.execute(
                "DELETE FROM agent_versions WHERE tenant_id = ? AND agent_id = ?",
                tenant_id,
                agent_id,
            )
            await tx.execute(
                "DELETE FROM agent_audit WHERE tenant_id = ? AND agent_id = ?", tenant_id, agent_id
            )
            # Keep an operational record without the erased agent or its run ids.
            await self.audit(tx, tenant_id, row["data_workspace"] or "", user_id, "agent.delete")
            await tx.execute(
                "DELETE FROM directory_contacts WHERE tenant_id = ? AND (agent_id = ? OR contact_id = ?)",
                tenant_id,
                agent_id,
                agent_id,
            )
            return bool(
                await tx.execute(
                    "DELETE FROM directory_agents WHERE tenant_id = ? AND user_id = ? AND id = ?",
                    tenant_id,
                    user_id,
                    agent_id,
                )
            )

    @staticmethod
    async def audit(
        tx: Tx, tenant: str, workspace: str, actor: str, action: str, agent: str = "", run: str = ""
    ) -> None:
        from uuid import uuid4

        await tx.execute(
            "INSERT INTO agent_audit (id, tenant_id, workspace_id, actor, action, agent_id, run_id, at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            uuid4().hex,
            tenant,
            workspace,
            actor,
            action,
            agent,
            run,
            time.time(),
        )

    async def publish(
        self, tenant: str, owner: str, agent: str, source: int | None = None
    ) -> int | None:
        async with await self._tx() as tx:
            await tx.lock(f"agent:{tenant}:{agent}")
            row = await tx.fetchone(
                f"SELECT {_COLUMNS} FROM directory_agents WHERE tenant_id = ? AND user_id = ? AND id = ?",
                tenant,
                owner,
                agent,
            )
            if row is None:
                return None
            profile = _profile(row)
            if source is not None:
                old = await tx.fetchone(
                    "SELECT definition FROM agent_versions WHERE tenant_id = ? AND agent_id = ? AND version = ?",
                    tenant,
                    agent,
                    source,
                )
                if old is None:
                    return None
                profile = AgentProfile.model_validate_json(old["definition"])
            previous = await tx.fetchone(
                "SELECT MAX(version) AS version FROM agent_versions WHERE tenant_id = ? AND agent_id = ?",
                tenant,
                agent,
            )
            number = int(previous["version"] or 0) + 1
            profile = profile.model_copy(
                update={"status": "published", "published_version": number}
            )
            await tx.execute(
                "INSERT INTO agent_versions (tenant_id, agent_id, owner, version, definition, created_at) VALUES (?, ?, ?, ?, ?, ?)",
                tenant,
                agent,
                owner,
                number,
                profile.model_dump_json(),
                time.time(),
            )
            await tx.execute(
                "UPDATE directory_agents SET status = ?, published_version = ?, updated_at = ? WHERE tenant_id = ? AND user_id = ? AND id = ?",
                "published",
                number,
                time.time(),
                tenant,
                owner,
                agent,
            )
            await self.audit(
                tx,
                tenant,
                profile.data_workspace or "",
                owner,
                "agent.publish" if source is None else "agent.rollback",
                agent,
            )
            return number

    async def retire(self, tenant: str, owner: str, agent: str) -> bool:
        async with await self._tx() as tx:
            await tx.lock(f"agent:{tenant}:{agent}")
            row = await tx.fetchone(
                "SELECT data_workspace FROM directory_agents WHERE tenant_id = ? AND user_id = ? AND id = ?",
                tenant,
                owner,
                agent,
            )
            if row is None:
                return False
            await tx.execute(
                "UPDATE directory_agents SET status = ?, updated_at = ? WHERE tenant_id = ? AND user_id = ? AND id = ?",
                "retired",
                time.time(),
                tenant,
                owner,
                agent,
            )
            await self.audit(tx, tenant, row["data_workspace"] or "", owner, "agent.retire", agent)
            return True

    async def published(self, tenant: str, owner: str, agent: str) -> AgentProfile | None:
        async with await self._tx() as tx:
            row = await tx.fetchone(
                "SELECT v.definition FROM directory_agents a JOIN agent_versions v ON v.tenant_id = a.tenant_id AND v.agent_id = a.id AND v.version = a.published_version WHERE a.tenant_id = ? AND a.user_id = ? AND a.id = ? AND a.status = 'published'",
                tenant,
                owner,
                agent,
            )
        return AgentProfile.model_validate_json(row["definition"]) if row else None

    async def versions(self, tenant: str, owner: str, agent: str) -> list[dict[str, object]]:
        async with await self._tx() as tx:
            rows = await tx.fetchall(
                "SELECT version, created_at FROM agent_versions WHERE tenant_id = ? AND owner = ? AND agent_id = ? ORDER BY version DESC",
                tenant,
                owner,
                agent,
            )
        return [{"version": int(row["version"]), "created_at": row["created_at"]} for row in rows]

    async def workspace_limits(self, tenant: str, workspace: str) -> AgentLimits:
        async with await self._tx() as tx:
            row = await tx.fetchone(
                "SELECT limits_json FROM agent_workspace_limits WHERE tenant_id = ? AND workspace_id = ?",
                tenant,
                workspace,
            )
        return AgentLimits.model_validate_json(row["limits_json"]) if row else AgentLimits()

    async def put_workspace_limits(
        self, tenant: str, workspace: str, actor: str, limits: AgentLimits
    ) -> None:
        async with await self._tx() as tx:
            await tx.execute(
                "INSERT INTO agent_workspace_limits (tenant_id, workspace_id, limits_json) VALUES (?, ?, ?) ON CONFLICT (tenant_id, workspace_id) DO UPDATE SET limits_json = excluded.limits_json",
                tenant,
                workspace,
                limits.model_dump_json(),
            )
            await self.audit(tx, tenant, workspace, actor, "agent.limits.update")

    async def audit_denial(
        self, tenant: str, workspace: str, actor: str, agent: str, run: str
    ) -> None:
        async with await self._tx() as tx:
            await self.audit(tx, tenant, workspace, actor, "agent.tool.denied", agent, run)

    async def audit_page(
        self,
        tenant: str,
        workspace: str,
        actor: str | None,
        action: str | None,
        agent: str | None,
        run: str | None,
        since: float | None,
        until: float | None,
        limit: int,
        offset: int,
    ) -> list[dict[str, object]]:
        query = "SELECT id, actor, action, agent_id, run_id, at FROM agent_audit WHERE tenant_id = ? AND workspace_id = ?"
        params: list[object] = [tenant, workspace]
        for field, value in (
            ("actor", actor),
            ("action", action),
            ("agent_id", agent),
            ("run_id", run),
        ):
            if value is not None:
                query += f" AND {field} = ?"
                params.append(value)
        if since is not None:
            query += " AND at >= ?"
            params.append(since)
        if until is not None:
            query += " AND at < ?"
            params.append(until)
        query += " ORDER BY at DESC, id DESC LIMIT ? OFFSET ?"
        params.extend((limit, offset))
        async with await self._tx() as tx:
            rows = await tx.fetchall(query, *params)
        return [
            {
                "id": row["id"],
                "who": row["actor"],
                "what": row["action"],
                "agent": row["agent_id"],
                "run": row["run_id"],
                "when": row["at"],
            }
            for row in rows
        ]

    # ── contacts ────────────────────────────────────────────────────────────
    async def contacts(self, tenant_id: str, agent_id: str) -> list[tuple[AgentProfile, str]]:
        """The agents `agent_id` may message with the owner's note on each, oldest first."""
        async with await self._tx() as tx:
            rows = await tx.fetchall(
                "SELECT a.id, a.tenant_id, a.user_id, a.name, a.role, a.instructions, a.allowed_tools, "
                "a.abilities, a.tool_access, a.model, a.avatar_key, a.look, a.data_workspace, a.status, a.published_version, a.risk_tier, a.limits_json, a.created_at, c.note FROM directory_contacts c "
                "JOIN directory_agents a ON a.tenant_id = c.tenant_id AND a.id = c.contact_id "
                "WHERE c.tenant_id = ? AND c.agent_id = ? ORDER BY a.created_at, a.id",
                tenant_id,
                agent_id,
            )
        return [(_profile(r), r["note"]) for r in rows]

    async def set_contacts(self, tenant_id: str, agent_id: str, contacts: dict[str, str]) -> None:
        """Replace the whole allow-list in one transaction."""
        async with await self._tx() as tx:
            await self._replace_contacts(tx, tenant_id, agent_id, contacts)

    @staticmethod
    async def _replace_contacts(
        tx: Tx, tenant_id: str, agent_id: str, contacts: dict[str, str]
    ) -> None:
        await tx.execute(
            "DELETE FROM directory_contacts WHERE tenant_id = ? AND agent_id = ?",
            tenant_id,
            agent_id,
        )
        for contact_id, note in contacts.items():
            await tx.execute(
                "INSERT INTO directory_contacts (tenant_id, agent_id, contact_id, note) "
                "VALUES (?, ?, ?, ?)",
                tenant_id,
                agent_id,
                contact_id,
                note,
            )

    async def erase(self, tenant_id: str, user_id: str | None = None) -> int:
        """Remove a user's agents (and their contacts), or (no user) the whole tenant's."""
        async with await self._tx() as tx:
            if user_id is None:
                await tx.execute("DELETE FROM agent_audit WHERE tenant_id = ?", tenant_id)
                await tx.execute("DELETE FROM agent_versions WHERE tenant_id = ?", tenant_id)
                await tx.execute(
                    "DELETE FROM agent_workspace_limits WHERE tenant_id = ?", tenant_id
                )
                await tx.execute("DELETE FROM directory_contacts WHERE tenant_id = ?", tenant_id)
                return await tx.execute(
                    "DELETE FROM directory_agents WHERE tenant_id = ?", tenant_id
                )
            await tx.execute(
                "DELETE FROM agent_audit WHERE tenant_id = ? AND (actor = ? OR agent_id IN (SELECT id FROM directory_agents WHERE tenant_id = ? AND user_id = ?))",
                tenant_id,
                user_id,
                tenant_id,
                user_id,
            )
            await tx.execute(
                "DELETE FROM agent_versions WHERE tenant_id = ? AND owner = ?", tenant_id, user_id
            )
            await tx.execute(
                "DELETE FROM directory_contacts WHERE tenant_id = ? AND agent_id IN "
                "(SELECT id FROM directory_agents WHERE tenant_id = ? AND user_id = ?) OR "
                "tenant_id = ? AND contact_id IN (SELECT id FROM directory_agents WHERE tenant_id = ? AND user_id = ?)",
                tenant_id,
                tenant_id,
                user_id,
                tenant_id,
                tenant_id,
                user_id,
            )
            return await tx.execute(
                "DELETE FROM directory_agents WHERE tenant_id = ? AND user_id = ?",
                tenant_id,
                user_id,
            )
