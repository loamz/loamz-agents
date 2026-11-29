"""create_app: one FastAPI app over a container, serving the features its roles select."""

from __future__ import annotations

from collections.abc import AsyncIterator, Sequence
from contextlib import asynccontextmanager

from fastapi import FastAPI
from fastapi.middleware.cors import CORSMiddleware

from loamz.server.agents import metrics, securitytxt
from loamz.server.agents.auth import PrimaryIssuer, TokenVerifier
from loamz.server.agents.bootstrap.container import Container
from loamz.server.agents.features import FEATURES, Feature
from loamz.server.agents.http import problems


def _verifier(container: Container) -> TokenVerifier | None:
    oidc = container.settings.oidc
    if not oidc.issuer:
        return None
    return TokenVerifier(
        PrimaryIssuer(issuer=oidc.issuer, audience=oidc.audience),
        insecure_http=oidc.insecure_http,
        require_organization=not oidc.personal_tenant,
    )


def create_app(
    container: Container,
    *,
    roles: set[str] | None = None,
    features: Sequence[Feature] = FEATURES,
) -> FastAPI:
    """`roles` defaults to the settings' roles; `{"all"}` mounts every feature. `features` is the catalog served."""
    wanted = roles or set(container.settings.roles)

    @asynccontextmanager
    async def lifespan(app: FastAPI) -> AsyncIterator[None]:
        from loamz.server.agents.features.messaging.chats.member import register_members
        from loamz.server.agents.features.messaging.feed.service import feed
        from loamz.server.agents.features.messaging.push.service import push

        register_members(container)
        from loamz.server.agents.features.automation.workflows.executor import register_workflows

        register_workflows(container)
        await container.start(wanted)
        from loamz.server.agents.features.automation.schedules.service import schedules

        container.get(schedules)  # built now so that deleting an agent also deletes its schedules
        if wanted & container.WORKER_ROLES:
            from loamz.server.agents.features.automation.schedules.runner import start_runner

            container.on_close(start_runner(container))
            from loamz.server.agents.features.automation.automations.runner import (
                start_runner as start_automations,
            )

            container.on_close(start_automations(container))
        if wanted & container.WORKER_ROLES and container.settings.context.idle_minutes > 0:
            from loamz.server.agents.features.conversations.memory.sweeper import start_sweeper

            # Long conversations left idle are summarized in the background, so the next message is not a huge uncached prompt.
            container.on_close(start_sweeper(container))
        await container.get(feed).start()
        await container.get(push).start()
        try:
            yield
        finally:
            await container.aclose()

    app = FastAPI(title="Loamz Agents", version="v1", lifespan=lifespan)
    app.state.container = container
    app.state.verifier = _verifier(container)
    problems.install(app)
    metrics.install(app, service="agents")
    securitytxt.install(app)
    if container.settings.http.cors_origins:
        app.add_middleware(
            CORSMiddleware,
            allow_origins=container.settings.http.cors_origins,
            allow_credentials=True,
            allow_methods=["*"],
            allow_headers=["*"],
        )

    @app.get("/health", include_in_schema=False)
    async def health() -> dict[str, str]:
        return {"status": "ok"}

    for feature in features:
        if "all" in wanted or feature.roles & wanted:
            app.include_router(feature.router())
    return app
