"""How a call proves who it acts for. Never persisted: a credential lives only as long as the host process that was given it."""

from __future__ import annotations

from dataclasses import dataclass, field


@dataclass(frozen=True, slots=True)
class AsUser:
    """Act as the person: their access token, from the application's sign-in. Never printed."""

    token: str = field(repr=False)


@dataclass(frozen=True, slots=True)
class AsServicePrincipal:
    """Act as the deployment itself (its service account), for data no single person owns."""


@dataclass(frozen=True, slots=True)
class AsPrincipalToken:
    """Act as a service principal that one product issued (not a person, not the deployment): its own token, good for that product's `audience` only.

    A background run (an automation) acts with this and nothing else: it is never exchanged for another audience and never sent anywhere else.
    """

    token: str = field(repr=False)
    audience: str


type Auth = AsUser | AsServicePrincipal | AsPrincipalToken

__all__ = ["AsPrincipalToken", "AsServicePrincipal", "AsUser", "Auth"]
