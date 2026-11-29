"""The definition of a workflow, as data and independent of the engine that runs it: a trigger-less graph of steps with parameters.

A definition is validated when it is saved (`Workflow.model_validate`) and again when a run starts. It carries no code: conditions and templates use the safe
expression language (`workflow_expr`). The same definition can be run by the durable interpreter (`WorkflowAgent`) or, if a load test ever says so, by another
engine: nothing here depends on the runtime.
"""

from __future__ import annotations

import re
from typing import Any, Literal

from pydantic import BaseModel, Field, JsonValue, model_validator

from loamz.runtime.kernel.agents.workflow_expr import ExpressionError, validate

MAX_STEPS = 50
MAX_EDGES = 200
MAX_PARAMS = 20
_ID = re.compile(r"^[a-z][a-z0-9_-]{0,39}$")
StepKind = Literal["agent", "approval", "branch", "wait", "set", "pipeline"]
"""Kinds the interpreter runs today. `tool`, `foreach` and `notify` come with the product wiring (W2 to W4)."""


class Retry(BaseModel):
    max: int = Field(default=0, ge=0, le=5)
    backoff_s: float = Field(default=1.0, ge=0, le=3600)


class Step(BaseModel):
    id: str
    kind: StepKind
    needs: list[str] = Field(default_factory=list, max_length=20)
    run_if: Literal["all_success", "all_done", "any_failed"] = "all_success"
    retry: Retry = Field(default_factory=Retry)
    timeout_s: float = Field(default=300.0, ge=1, le=604_800)
    run_as: str = Field(default="owner", max_length=80)
    """Whose authority the step has: the workflow's owner, or a named service principal."""
    # agent
    agent: str = Field(default="", max_length=120)
    prompt: str = Field(default="", max_length=4000)
    # pipeline
    pipeline: str = Field(default="", pattern=r"^[a-zA-Z0-9_-]{0,120}$")
    params: dict[str, JsonValue] = Field(default_factory=dict, max_length=MAX_PARAMS)
    # approval
    approvers: list[str] = Field(default_factory=list, max_length=20)
    # wait
    seconds: float = Field(default=0.0, ge=0, le=31_536_000)
    # branch: `when` chooses between the steps listed in `then` and `otherwise` (each must need this step)
    when: Any = None
    then: list[str] = Field(default_factory=list, max_length=50)
    otherwise: list[str] = Field(default_factory=list, max_length=50)
    # set: a named value for later steps (`steps.<id>.result`), an expression
    value: Any = None

    @model_validator(mode="after")
    def _fields_fit_the_kind(self) -> Step:
        if not _ID.fullmatch(self.id):
            raise ValueError(
                "a step id is lowercase letters, digits, - and _, starting with a letter (40 at most)"
            )
        if self.kind == "agent" and not self.agent:
            raise ValueError(f"step {self.id}: an agent step names its agent")
        if self.kind == "pipeline" and not self.pipeline:
            raise ValueError(f"step {self.id}: a pipeline step names its pipeline")
        if self.kind == "approval" and not self.approvers:
            raise ValueError(f"step {self.id}: an approval step names who may approve")
        if self.kind == "branch":
            if self.when is None:
                raise ValueError(f"step {self.id}: a branch has a condition (when)")
            if not (self.then or self.otherwise):
                raise ValueError(f"step {self.id}: a branch names the steps it chooses between")
        for expr in (self.when, self.value):
            try:
                validate(expr)
            except ExpressionError as error:
                raise ValueError(f"step {self.id}: {error}") from None
        return self


class Workflow(BaseModel):
    name: str = Field(min_length=1, max_length=80)
    params: dict[str, Any] = Field(default_factory=dict, max_length=MAX_PARAMS)
    """Parameter names and their defaults; a run may override them."""
    steps: list[Step] = Field(min_length=1, max_length=MAX_STEPS)

    @model_validator(mode="after")
    def _graph_is_sound(self) -> Workflow:
        ids = [s.id for s in self.steps]
        if len(set(ids)) != len(ids):
            raise ValueError("step ids are unique")
        known = set(ids)
        edges = 0
        for s in self.steps:
            for dep in s.needs:
                if dep not in known or dep == s.id:
                    raise ValueError(f"step {s.id} needs {dep!r}, which is not another step")
                edges += 1
            for target in (*s.then, *s.otherwise):
                if target not in known:
                    raise ValueError(f"step {s.id} chooses {target!r}, which is not a step")
                chosen = next(t for t in self.steps if t.id == target)
                if s.id not in chosen.needs:
                    raise ValueError(f"step {target} is chosen by {s.id}, so it must need {s.id}")
            if set(s.then) & set(s.otherwise):
                raise ValueError(f"step {s.id} puts a step on both sides")
        if edges > MAX_EDGES:
            raise ValueError(f"a workflow has at most {MAX_EDGES} dependencies")
        self.levels()  # a cycle is refused here
        return self

    def levels(self) -> list[list[Step]]:
        """The steps in order, grouped so that every step comes after all it needs (steps of a level are independent). Raises on a cycle."""
        remaining = {s.id: s for s in self.steps}
        done: set[str] = set()
        out: list[list[Step]] = []
        while remaining:
            ready = sorted(
                (s for s in remaining.values() if set(s.needs) <= done), key=lambda s: s.id
            )
            if not ready:
                raise ValueError("the steps depend on each other in a circle")
            out.append(ready)
            for s in ready:
                done.add(s.id)
                del remaining[s.id]
        return out

    def with_params(self, given: dict[str, Any] | None) -> dict[str, Any]:
        """The parameters of a run: the defaults, overridden by what was given (only names the definition declares)."""
        merged = dict(self.params)
        for key, value in (given or {}).items():
            if key in self.params:
                merged[key] = value
        return merged
