from __future__ import annotations

import json
import time
from dataclasses import dataclass
from typing import Any

from loamz.engine.sql import Database, Row, migrate

COMPONENT = "automation.workflows"
SCRIPTS = [
    """
    CREATE TABLE IF NOT EXISTS workflows (
        tenant_id TEXT NOT NULL,
        id TEXT NOT NULL,
        user_id TEXT NOT NULL,
        name TEXT NOT NULL,
        data_workspace TEXT,
        status TEXT NOT NULL,
        draft_json TEXT NOT NULL,
        published_version INTEGER NOT NULL DEFAULT 0,
        sealed_token TEXT NOT NULL DEFAULT '',
        created_at DOUBLE PRECISION NOT NULL,
        updated_at DOUBLE PRECISION NOT NULL,
        PRIMARY KEY (tenant_id, id)
    );
    CREATE INDEX IF NOT EXISTS workflows_owner_idx ON workflows (tenant_id, user_id);
    CREATE TABLE IF NOT EXISTS workflow_versions (
        tenant_id TEXT NOT NULL,
        workflow_id TEXT NOT NULL,
        version INTEGER NOT NULL,
        definition_json TEXT NOT NULL,
        published_by TEXT NOT NULL,
        published_at DOUBLE PRECISION NOT NULL,
        PRIMARY KEY (tenant_id, workflow_id, version)
    );
    CREATE TABLE IF NOT EXISTS workflow_runs (
        tenant_id TEXT NOT NULL,
        run_id TEXT NOT NULL,
        workflow_id TEXT NOT NULL,
        version INTEGER NOT NULL,
        started_by TEXT NOT NULL,
        cause TEXT NOT NULL,
        started_at DOUBLE PRECISION NOT NULL,
        PRIMARY KEY (tenant_id, run_id)
    );
    CREATE INDEX IF NOT EXISTS workflow_runs_wf_idx ON workflow_runs (tenant_id, workflow_id, started_at);
    """
]
_COLS = "tenant_id, id, user_id, name, data_workspace, status, draft_json, published_version, sealed_token, created_at, updated_at"
_FIELDS = frozenset(
    {"name", "status", "draft_json", "published_version", "sealed_token", "data_workspace"}
)


@dataclass(frozen=True)
class Workflow:
    tenant_id: str
    id: str
    user_id: str
    name: str
    data_workspace: str | None
    status: str
    draft: dict[str, Any]
    published_version: int
    sealed_token: str
    created_at: float
    updated_at: float


@dataclass(frozen=True)
class Run:
    run_id: str
    workflow_id: str
    version: int
    started_by: str
    cause: str
    started_at: float


def _workflow(r: Row) -> Workflow:
    return Workflow(
        tenant_id=r["tenant_id"], id=r["id"], user_id=r["user_id"], name=r["name"], data_workspace=r["data_workspace"], status=r["status"],
        draft=json.loads(r["draft_json"]), published_version=r["published_version"], sealed_token=r["sealed_token"],
        created_at=r["created_at"], updated_at=r["updated_at"],
    )  # fmt: skip


class WorkflowsStore:
    """Every statement is keyed by the tenant; a person's reads by the user too. A published version is never updated."""

    def __init__(self, database: Database) -> None:
        self._db = database
        self._ready = False

    async def _tx(self):  # noqa: ANN202
        if not self._ready:
            await migrate(self._db, COMPONENT, SCRIPTS)
            self._ready = True
        return self._db.transaction()

    async def insert(self, w: Workflow) -> None:
        async with await self._tx() as tx:
            await tx.execute(
                f"INSERT INTO workflows ({_COLS}) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                w.tenant_id, w.id, w.user_id, w.name, w.data_workspace, w.status, json.dumps(w.draft), w.published_version, w.sealed_token,
                w.created_at, w.updated_at,
            )  # fmt: skip

    async def get(self, tenant: str, user: str, workflow_id: str) -> Workflow | None:
        async with await self._tx() as tx:
            row = await tx.fetchone(
                f"SELECT {_COLS} FROM workflows WHERE tenant_id = ? AND user_id = ? AND id = ?",
                tenant,
                user,
                workflow_id,
            )
        return _workflow(row) if row else None

    async def by_id(self, tenant: str, workflow_id: str) -> Workflow | None:
        async with await self._tx() as tx:
            row = await tx.fetchone(
                f"SELECT {_COLS} FROM workflows WHERE tenant_id = ? AND id = ?", tenant, workflow_id
            )
        return _workflow(row) if row else None

    async def list(self, tenant: str, user: str) -> list[Workflow]:
        async with await self._tx() as tx:
            rows = await tx.fetchall(
                f"SELECT {_COLS} FROM workflows WHERE tenant_id = ? AND user_id = ? ORDER BY created_at",
                tenant,
                user,
            )
        return [_workflow(r) for r in rows]

    async def change(self, tenant: str, workflow_id: str, **fields: Any) -> None:
        if not fields or not set(fields) <= _FIELDS:
            raise ValueError("unknown workflow field")
        if "draft_json" in fields and not isinstance(fields["draft_json"], str):
            fields["draft_json"] = json.dumps(fields["draft_json"])
        sets = ", ".join(f"{k} = ?" for k in fields)
        async with await self._tx() as tx:
            await tx.execute(
                f"UPDATE workflows SET {sets}, updated_at = ? WHERE tenant_id = ? AND id = ?",
                *fields.values(),
                time.time(),
                tenant,
                workflow_id,
            )

    async def delete(self, tenant: str, user: str, workflow_id: str) -> bool:
        async with await self._tx() as tx:
            gone = await tx.execute(
                "DELETE FROM workflows WHERE tenant_id = ? AND user_id = ? AND id = ?",
                tenant,
                user,
                workflow_id,
            )
            if gone:
                await tx.execute(
                    "DELETE FROM workflow_versions WHERE tenant_id = ? AND workflow_id = ?",
                    tenant,
                    workflow_id,
                )
                await tx.execute(
                    "DELETE FROM workflow_runs WHERE tenant_id = ? AND workflow_id = ?",
                    tenant,
                    workflow_id,
                )
        return bool(gone)

    async def owned_run_ids(self, tenant: str, user: str) -> list[str]:
        async with await self._tx() as tx:
            rows = await tx.fetchall(
                "SELECT r.run_id FROM workflow_runs r JOIN workflows w "
                "ON w.tenant_id = r.tenant_id AND w.id = r.workflow_id "
                "WHERE r.tenant_id = ? AND (w.user_id = ? OR r.started_by = ?)",
                tenant,
                user,
                user,
            )
        return [str(row["run_id"]) for row in rows]

    async def erase(self, tenant: str, user: str | None) -> int:
        async with await self._tx() as tx:
            where, args = (
                ("tenant_id = ?", [tenant])
                if user is None
                else ("tenant_id = ? AND user_id = ?", [tenant, user])
            )
            ids = [
                r["id"] for r in await tx.fetchall(f"SELECT id FROM workflows WHERE {where}", *args)
            ]
            for workflow_id in ids:
                await tx.execute(
                    "DELETE FROM workflow_versions WHERE tenant_id = ? AND workflow_id = ?",
                    tenant,
                    workflow_id,
                )
                await tx.execute(
                    "DELETE FROM workflow_runs WHERE tenant_id = ? AND workflow_id = ?",
                    tenant,
                    workflow_id,
                )
            if user is not None:
                await tx.execute(
                    "DELETE FROM workflow_runs WHERE tenant_id = ? AND started_by = ?", tenant, user
                )
            await tx.execute(f"DELETE FROM workflows WHERE {where}", *args)
        return len(ids)

    # ── versions: written once ──────────────────────────────────────────────
    async def add_version(
        self, tenant: str, workflow_id: str, version: int, definition: dict[str, Any], by: str
    ) -> None:
        async with await self._tx() as tx:
            await tx.execute(
                "INSERT INTO workflow_versions (tenant_id, workflow_id, version, definition_json, published_by, published_at) VALUES (?, ?, ?, ?, ?, ?)",
                tenant, workflow_id, version, json.dumps(definition), by, time.time(),
            )  # fmt: skip

    async def version(
        self, tenant: str, workflow_id: str, version: int
    ) -> tuple[dict[str, Any], str, float] | None:
        async with await self._tx() as tx:
            r = await tx.fetchone(
                "SELECT definition_json, published_by, published_at FROM workflow_versions WHERE tenant_id = ? AND workflow_id = ? AND version = ?",
                tenant, workflow_id, version,
            )  # fmt: skip
        return (
            (json.loads(r["definition_json"]), r["published_by"], r["published_at"]) if r else None
        )

    async def versions(
        self, tenant: str, workflow_id: str
    ) -> list[tuple[int, dict[str, Any], str, float]]:
        async with await self._tx() as tx:
            rows = await tx.fetchall(
                "SELECT version, definition_json, published_by, published_at FROM workflow_versions WHERE tenant_id = ? AND workflow_id = ? ORDER BY version DESC",
                tenant, workflow_id,
            )  # fmt: skip
        return [
            (r["version"], json.loads(r["definition_json"]), r["published_by"], r["published_at"])
            for r in rows
        ]

    # ── runs ────────────────────────────────────────────────────────────────
    async def add_run(self, tenant: str, run: Run) -> None:
        async with await self._tx() as tx:
            await tx.execute(
                "INSERT INTO workflow_runs (tenant_id, run_id, workflow_id, version, started_by, cause, started_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
                tenant, run.run_id, run.workflow_id, run.version, run.started_by, run.cause[:300], run.started_at,
            )  # fmt: skip

    async def run(self, tenant: str, run_id: str) -> Run | None:
        async with await self._tx() as tx:
            r = await tx.fetchone(
                "SELECT run_id, workflow_id, version, started_by, cause, started_at FROM workflow_runs WHERE tenant_id = ? AND run_id = ?",
                tenant,
                run_id,
            )
        return (
            Run(
                **{
                    k: r[k]
                    for k in (
                        "run_id",
                        "workflow_id",
                        "version",
                        "started_by",
                        "cause",
                        "started_at",
                    )
                }
            )
            if r
            else None
        )

    async def runs(
        self, tenant: str, workflow_id: str | None = None, *, since: float = 0.0, limit: int = 100
    ) -> list[Run]:
        where, args = ["tenant_id = ?", "started_at >= ?"], [tenant, since]
        if workflow_id is not None:
            where.append("workflow_id = ?")
            args.append(workflow_id)
        async with await self._tx() as tx:
            rows = await tx.fetchall(
                f"SELECT run_id, workflow_id, version, started_by, cause, started_at FROM workflow_runs WHERE {' AND '.join(where)} "
                "ORDER BY started_at DESC LIMIT ?",
                *args, limit,
            )  # fmt: skip
        return [
            Run(
                **{
                    k: r[k]
                    for k in (
                        "run_id",
                        "workflow_id",
                        "version",
                        "started_by",
                        "cause",
                        "started_at",
                    )
                }
            )
            for r in rows
        ]
