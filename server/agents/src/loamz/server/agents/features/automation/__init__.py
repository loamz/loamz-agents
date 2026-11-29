"""The automation context."""

from __future__ import annotations

from loamz.server.agents.features.feature import Feature, feature

FEATURES: tuple[Feature, ...] = (
    feature("automation.automations", "gateway"),
    feature("automation.schedules", "gateway"),
    feature("automation.workflows", "gateway"),
)
