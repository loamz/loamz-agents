from __future__ import annotations

import json
import time
from dataclasses import dataclass

from loamz.engine.sql import Database, Row, migrate

COMPONENT = "automation.automations"
SCRIPTS = [
    """
    CREATE TABLE IF NOT EXISTS automations (
        tenant_id TEXT NOT NULL,
        id TEXT NOT NULL,
        user_id TEXT NOT NULL,
        name TEXT NOT NULL,
        agent_id TEXT NOT NULL,
        prompt TEXT NOT NULL,
        when_json TEXT NOT NULL,
        status TEXT NOT NULL,
        max_runs_per_day INTEGER NOT NULL,
        failures INTEGER NOT NULL DEFAULT 0,
        last_error TEXT NOT NULL DEFAULT '',
        sealed_token TEXT NOT NULL,
        webhook_sha TEXT NOT NULL DEFAULT '',
        cursor TEXT NOT NULL DEFAULT '',
        thread_id TEXT,
        next_run_at DOUBLE PRECISION,
        last_fired_at DOUBLE PRECISION,
        created_at DOUBLE PRECISION NOT NULL,
        updated_at DOUBLE PRECISION NOT NULL,
        PRIMARY KEY (tenant_id, id)
    );
    CREATE INDEX IF NOT EXISTS automations_owner_idx ON automations (tenant_id, user_id);
    CREATE INDEX IF NOT EXISTS automations_due_idx ON automations (status, next_run_at);
    CREATE TABLE IF NOT EXISTS automation_firings (
        tenant_id TEXT NOT NULL,
        id TEXT NOT NULL,
        automation_id TEXT NOT NULL,
        key TEXT NOT NULL,
        cause TEXT NOT NULL,
        status TEXT NOT NULL,
        started_at DOUBLE PRECISION NOT NULL,
        finished_at DOUBLE PRECISION,
        summary TEXT NOT NULL DEFAULT '',
        error TEXT,
        PRIMARY KEY (tenant_id, id),
        UNIQUE (tenant_id, automation_id, key)
    );
    CREATE INDEX IF NOT EXISTS automation_firings_idx ON automation_firings (tenant_id, automation_id, started_at);
    """
]

_COLS = (
    "tenant_id, id, user_id, name, agent_id, prompt, when_json, status, max_runs_per_day, failures, last_error, sealed_token, webhook_sha, "
    "cursor, thread_id, next_run_at, last_fired_at, created_at, updated_at"
)
_FIELDS = frozenset(
    {
        "name", "prompt", "when_json", "status", "max_runs_per_day", "failures", "last_error", "sealed_token", "webhook_sha", "cursor",
        "thread_id", "next_run_at", "last_fired_at",
    }
)  # fmt: skip


@dataclass(frozen=True)
class Automation:
    tenant_id: str
    id: str
    user_id: str
    name: str
    agent_id: str
    prompt: str
    when: dict[str, object]
    status: str
    max_runs_per_day: int
    failures: int
    last_error: str
    sealed_token: str
    webhook_sha: str
    cursor: str
    thread_id: str | None
    next_run_at: float | None
    last_fired_at: float | None
    created_at: float
    updated_at: float


@dataclass(frozen=True)
class Firing:
    id: str
    automation_id: str
    cause: str
    status: str
    started_at: float
    finished_at: float | None
    summary: str
    error: str | None


def _automation(r: Row) -> Automation:
    return Automation(
        tenant_id=r["tenant_id"], id=r["id"], user_id=r["user_id"], name=r["name"], agent_id=r["agent_id"], prompt=r["prompt"],
        when=json.loads(r["when_json"]), status=r["status"], max_runs_per_day=r["max_runs_per_day"], failures=r["failures"],
        last_error=r["last_error"], sealed_token=r["sealed_token"], webhook_sha=r["webhook_sha"], cursor=r["cursor"],
        thread_id=r["thread_id"], next_run_at=r["next_run_at"], last_fired_at=r["last_fired_at"], created_at=r["created_at"],
        updated_at=r["updated_at"],
    )  # fmt: skip


def _firing(r: Row) -> Firing:
    return Firing(
        id=r["id"], automation_id=r["automation_id"], cause=r["cause"], status=r["status"], started_at=r["started_at"],
        finished_at=r["finished_at"], summary=r["summary"], error=r["error"],
    )  # fmt: skip


class AutomationsStore:
    """Every statement is keyed by the tenant; a person's reads by the user too. The webhook lookup is the one by id alone (the id is a secret-length random)."""

    def __init__(self, database: Database) -> None:
        self._db = database
        self._ready = False

    async def _tx(self):  # noqa: ANN202
        if not self._ready:
            await migrate(self._db, COMPONENT, SCRIPTS)
            self._ready = True
        return self._db.transaction()

    async def insert(self, a: Automation) -> None:
        async with await self._tx() as tx:
            await tx.execute(
                f"INSERT INTO automations ({_COLS}) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                a.tenant_id, a.id, a.user_id, a.name, a.agent_id, a.prompt, json.dumps(a.when), a.status, a.max_runs_per_day, a.failures,
                a.last_error, a.sealed_token, a.webhook_sha, a.cursor, a.thread_id, a.next_run_at, a.last_fired_at, a.created_at, a.updated_at,
            )  # fmt: skip

    async def get(self, tenant: str, user: str, automation_id: str) -> Automation | None:
        async with await self._tx() as tx:
            row = await tx.fetchone(
                f"SELECT {_COLS} FROM automations WHERE tenant_id = ? AND user_id = ? AND id = ?",
                tenant,
                user,
                automation_id,
            )
        return _automation(row) if row else None

    async def by_id(self, tenant: str, automation_id: str) -> Automation | None:
        async with await self._tx() as tx:
            row = await tx.fetchone(
                f"SELECT {_COLS} FROM automations WHERE tenant_id = ? AND id = ?",
                tenant,
                automation_id,
            )
        return _automation(row) if row else None

    async def by_id_only(self, automation_id: str) -> Automation | None:
        async with await self._tx() as tx:
            row = await tx.fetchone(f"SELECT {_COLS} FROM automations WHERE id = ?", automation_id)
        return _automation(row) if row else None

    async def list(self, tenant: str, user: str) -> list[Automation]:
        async with await self._tx() as tx:
            rows = await tx.fetchall(
                f"SELECT {_COLS} FROM automations WHERE tenant_id = ? AND user_id = ? ORDER BY created_at",
                tenant,
                user,
            )
        return [_automation(r) for r in rows]

    async def active(self) -> list[Automation]:
        async with await self._tx() as tx:
            rows = await tx.fetchall(f"SELECT {_COLS} FROM automations WHERE status = 'active'")
        return [_automation(r) for r in rows]

    async def change(self, tenant: str, automation_id: str, **fields: object) -> None:
        if not fields or not set(fields) <= _FIELDS:
            raise ValueError("unknown automation field")
        sets = ", ".join(f"{k} = ?" for k in fields)
        async with await self._tx() as tx:
            await tx.execute(
                f"UPDATE automations SET {sets}, updated_at = ? WHERE tenant_id = ? AND id = ?",
                *fields.values(), time.time(), tenant, automation_id,
            )  # fmt: skip

    async def delete(self, tenant: str, user: str, automation_id: str) -> bool:
        async with await self._tx() as tx:
            gone = await tx.execute(
                "DELETE FROM automations WHERE tenant_id = ? AND user_id = ? AND id = ?",
                tenant,
                user,
                automation_id,
            )
            if gone:
                await tx.execute(
                    "DELETE FROM automation_firings WHERE tenant_id = ? AND automation_id = ?",
                    tenant,
                    automation_id,
                )
        return bool(gone)

    async def erase(self, tenant: str, user: str | None, agent: str | None = None) -> int:
        async with await self._tx() as tx:
            where, args = (
                ("tenant_id = ?", [tenant])
                if user is None
                else ("tenant_id = ? AND user_id = ?", [tenant, user])
            )
            if agent is not None:
                where += " AND agent_id = ?"
                args.append(agent)
            ids = [
                r["id"]
                for r in await tx.fetchall(f"SELECT id FROM automations WHERE {where}", *args)
            ]
            for automation_id in ids:
                await tx.execute(
                    "DELETE FROM automation_firings WHERE tenant_id = ? AND automation_id = ?",
                    tenant,
                    automation_id,
                )
            await tx.execute(f"DELETE FROM automations WHERE {where}", *args)
        return len(ids)

    # ── firings ─────────────────────────────────────────────────────────────
    async def begin_firing(self, a: Automation, firing_id: str, key: str, cause: str) -> bool:
        """Record that this firing started. False when the same key was already recorded: the same event or webhook call is never run twice."""
        async with await self._tx() as tx:
            seen = await tx.fetchone(
                "SELECT id FROM automation_firings WHERE tenant_id = ? AND automation_id = ? AND key = ?",
                a.tenant_id,
                a.id,
                key,
            )
            if seen:
                return False
            await tx.execute(
                "INSERT INTO automation_firings (tenant_id, id, automation_id, key, cause, status, started_at) VALUES (?, ?, ?, ?, ?, 'running', ?)",
                a.tenant_id, firing_id, a.id, key, cause[:300], time.time(),
            )  # fmt: skip
        return True

    async def finish_firing(
        self, tenant: str, firing_id: str, status: str, summary: str = "", error: str | None = None
    ) -> None:
        async with await self._tx() as tx:
            await tx.execute(
                "UPDATE automation_firings SET status = ?, finished_at = ?, summary = ?, error = ? WHERE tenant_id = ? AND id = ?",
                status, time.time(), summary[:2000], error, tenant, firing_id,
            )  # fmt: skip

    async def started_since(self, tenant: str, automation_id: str, since: float) -> int:
        async with await self._tx() as tx:
            row = await tx.fetchone(
                "SELECT COUNT(*) AS n FROM automation_firings WHERE tenant_id = ? AND automation_id = ? AND started_at >= ? "
                "AND status NOT IN ('skipped')",
                tenant, automation_id, since,
            )  # fmt: skip
        return int(row["n"]) if row else 0

    async def firings(self, tenant: str, automation_id: str, limit: int = 50) -> list[Firing]:
        async with await self._tx() as tx:
            rows = await tx.fetchall(
                "SELECT id, automation_id, cause, status, started_at, finished_at, summary, error FROM automation_firings "
                "WHERE tenant_id = ? AND automation_id = ? ORDER BY started_at DESC LIMIT ?",
                tenant, automation_id, limit,
            )  # fmt: skip
        return [_firing(r) for r in rows]
