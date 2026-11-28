"""The automation context."""

from __future__ import annotations

from loamz.server.agents.features.feature import Feature, feature

FEATURES: tuple[Feature, ...] = (feature("automation.schedules", "gateway"),)
