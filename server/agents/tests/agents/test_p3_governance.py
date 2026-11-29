from loamz.server.agents.features.directory.agents.model import AgentLimits, AgentProfile
from loamz.server.agents.features.directory.agents.store import AgentsStore


async def test_published_versions_are_immutable_and_rollback_is_new(db):
    store = AgentsStore(db)
    profile = AgentProfile(
        id="a", tenant_id="tenant", user_id="alice", name="first", data_workspace="workspace"
    )
    await store.insert(profile)
    assert await store.published("tenant", "alice", "a") is None
    assert await store.publish("tenant", "alice", "a") == 1
    await store.update(profile.model_copy(update={"name": "changed"}))
    assert (await store.published("tenant", "alice", "a")).name == "first"
    assert await store.publish("tenant", "alice", "a") == 2
    assert (await store.published("tenant", "alice", "a")).name == "changed"
    assert await store.publish("tenant", "alice", "a", 1) == 3
    assert (await store.published("tenant", "alice", "a")).name == "first"
    assert await store.published("other", "alice", "a") is None
    assert await store.retire("tenant", "alice", "a")
    assert await store.published("tenant", "alice", "a") is None


async def test_governance_rows_are_scoped_audited_and_erased(db):
    store = AgentsStore(db)
    await store.insert(
        AgentProfile(
            id="a", tenant_id="tenant", user_id="alice", name="a", data_workspace="workspace"
        )
    )
    await store.publish("tenant", "alice", "a")
    await store.put_workspace_limits("tenant", "workspace", "admin", AgentLimits(max_steps=3))
    await store.audit_denial("tenant", "workspace", "alice", "a", "run")
    rows = await store.audit_page("tenant", "workspace", None, None, None, None, None, None, 100, 0)
    assert {row["what"] for row in rows} == {
        "agent.create",
        "agent.publish",
        "agent.limits.update",
        "agent.tool.denied",
    }
    assert not await store.audit_page(
        "other", "workspace", None, None, None, None, None, None, 100, 0
    )
    await store.erase("tenant", "alice")
    async with db.transaction() as tx:
        for table in ("directory_agents", "agent_versions"):
            assert not await tx.fetchall(f"SELECT * FROM {table} WHERE tenant_id = ?", "tenant")
        assert not await tx.fetchall(
            "SELECT * FROM agent_audit WHERE tenant_id = ? AND actor = ?", "tenant", "alice"
        )
    await store.erase("tenant")
    async with db.transaction() as tx:
        for table in ("agent_audit", "agent_workspace_limits"):
            assert not await tx.fetchall(f"SELECT * FROM {table} WHERE tenant_id = ?", "tenant")


async def test_the_audit_log_is_not_found_unless_data_says_the_caller_administers_the_workspace(db):
    from types import SimpleNamespace

    import pytest

    from loamz.engine.errors import NotFoundError
    from loamz.runtime.kernel.caller import Caller
    from loamz.server.agents.features.governance.audit.service import AuditService

    for url, broker in (("", None), ("http://data.invalid", None)):
        container = SimpleNamespace(
            database=db,
            settings=SimpleNamespace(data=SimpleNamespace(url=url)),
            exchange_broker=broker,
        )
        service = AuditService(container)  # type: ignore[arg-type]
        caller = Caller(tenant_id="tenant", user_id="alice", kind="user", token="t")
        with pytest.raises(NotFoundError):
            await service.require_admin(caller, "0123456789ab")
        with pytest.raises(NotFoundError):  # not a workspace id at all
            await service.require_admin(caller, "../x")


async def test_spend_reservations_serialize_across_a_run_tree(db):
    import asyncio

    from loamz.runtime.kernel.runtime.persistence.store import RuntimeStore
    from loamz.runtime.kernel.runtime.store import NewEntry, RunSpec, Spend
    from loamz.runtime.kernel.types.identity import Actor
    from loamz.runtime.kernel.types.supervision import Supervision

    store = RuntimeStore(db)
    await store.start()
    root = await store.create_run(RunSpec(agent=Actor("agent", "root")))
    child = await store.create_run(
        RunSpec(
            agent=Actor("agent", "child"),
            parent_run_id=root.run_id,
            supervision=Supervision(
                run_id=str(root.run_id), session_id="session", root_id=root.agent
            ),
        )
    )
    admitted = await asyncio.gather(
        store.reserve_spend(root.run_id, "first", 75, 100),
        store.reserve_spend(child.run_id, "second", 75, 100),
    )
    assert admitted.count(True) == 1
    assert not await store.reserve_spend(root.run_id, "third", 26, 100)
    assert await store.reserve_spend(root.run_id, "fits", 25, 100)
    owner, effect = (root, "first") if admitted[0] else (child, "second")
    await store.annotate(
        owner.run_id,
        [NewEntry(kind="llm.call", spend_reservation=effect, spend=Spend(cost_usd=0.000020))],
    )
    assert await store.reserve_spend(root.run_id, "after-settlement", 55, 100)
