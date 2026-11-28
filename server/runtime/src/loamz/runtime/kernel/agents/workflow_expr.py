"""The small, safe expression language of workflows: conditions and templates over a run's parameters and step results. It is data, never code: no calls, no
attribute access beyond a dotted path, and hard limits on depth and size, so a definition a person wrote can never run anything.

An expression is a JSON value: a scalar (a literal), ``{"ref": "steps.check.result.rows"}`` (a path into the scope; a missing path is ``None``), or
``{"op": "eq", "args": [a, b]}`` with ``eq ne gt gte lt lte in contains and or not exists``. The scope is ``{"params": {...}, "steps": {id: {"status", "result"}}}``.
"""

from __future__ import annotations

import json
import re
from typing import Any

MAX_DEPTH = 8
MAX_NODES = 64
MAX_RENDERED = 4000
_BINARY = {"eq", "ne", "gt", "gte", "lt", "lte", "in", "contains"}
_NARY = {"and", "or"}
_UNARY = {"not", "exists"}
OPS = frozenset(_BINARY | _NARY | _UNARY)
_PATH = re.compile(r"^[A-Za-z_][A-Za-z0-9_-]{0,63}(\.[A-Za-z0-9_-]{1,64}){0,7}$")
_TEMPLATE = re.compile(r"\{\{\s*([A-Za-z_][A-Za-z0-9_.-]{0,200})\s*\}\}")


class ExpressionError(ValueError):
    """The expression is not one this language allows."""


def validate(expr: Any, *, _depth: int = 0, _count: list[int] | None = None) -> None:
    """Raise ExpressionError unless `expr` is allowed. Pure and cheap: run it when a definition is saved."""
    count = _count if _count is not None else [0]
    count[0] += 1
    if count[0] > MAX_NODES:
        raise ExpressionError(f"an expression has at most {MAX_NODES} parts")
    if _depth > MAX_DEPTH:
        raise ExpressionError(f"an expression nests at most {MAX_DEPTH} deep")
    if expr is None or isinstance(expr, (bool, int, float, str)):
        return
    if not isinstance(expr, dict):
        raise ExpressionError("an expression is a value, a ref or an op")
    if set(expr) == {"ref"}:
        path = expr["ref"]
        if (
            not isinstance(path, str)
            or not _PATH.fullmatch(path)
            or path.split(".")[0] not in {"params", "steps"}
        ):
            raise ExpressionError("a ref is a dotted path starting with params or steps")
        return
    if set(expr) == {"op", "args"} and isinstance(expr["args"], list):
        op, args = expr["op"], expr["args"]
        if op not in OPS:
            raise ExpressionError(f"unknown operator {op!r}")
        if (
            (op in _BINARY and len(args) != 2)
            or (op in _UNARY and len(args) != 1)
            or (op in _NARY and not 2 <= len(args) <= 8)
        ):
            raise ExpressionError(f"{op} has the wrong number of arguments")
        for a in args:
            validate(a, _depth=_depth + 1, _count=count)
        return
    raise ExpressionError("an expression is a value, a ref or an op")


def lookup(scope: dict[str, Any], path: str) -> Any:
    """The value at a dotted path, or None when any part of it is missing."""
    cur: Any = scope
    for part in path.split("."):
        if isinstance(cur, dict) and part in cur:
            cur = cur[part]
        else:
            return None
    return cur


def _num(v: Any) -> bool:
    return isinstance(v, (int, float)) and not isinstance(v, bool)


def _compare(op: str, a: Any, b: Any) -> bool:
    if op == "eq":
        return bool(a == b)
    if op == "ne":
        return bool(a != b)
    if not ((_num(a) and _num(b)) or (isinstance(a, str) and isinstance(b, str))):
        return False  # mixed or missing kinds never order: a branch on missing data is false, not an error
    return {"gt": a > b, "gte": a >= b, "lt": a < b, "lte": a <= b}[op]  # type: ignore[operator]


def evaluate(expr: Any, scope: dict[str, Any]) -> Any:
    """The value of a validated expression in `scope`."""
    if not isinstance(expr, dict):
        return expr
    if "ref" in expr:
        return lookup(scope, expr["ref"])
    op, args = expr["op"], expr["args"]
    if op == "and":
        return all(bool(evaluate(a, scope)) for a in args)
    if op == "or":
        return any(bool(evaluate(a, scope)) for a in args)
    if op == "not":
        return not bool(evaluate(args[0], scope))
    if op == "exists":
        return evaluate(args[0], scope) is not None
    a, b = evaluate(args[0], scope), evaluate(args[1], scope)
    if op == "in":
        return isinstance(b, (list, str, dict)) and a is not None and a in b
    if op == "contains":
        return isinstance(a, (list, str, dict)) and b is not None and b in a
    return _compare(op, a, b)


def truthy(expr: Any, scope: dict[str, Any]) -> bool:
    return bool(evaluate(expr, scope))


def render(template: str, scope: dict[str, Any]) -> str:
    """Fill ``{{params.x}}`` and ``{{steps.id.result.path}}`` into a text. Only paths into the scope; a missing one is empty; each value is cut at a limit."""

    def fill(match: re.Match[str]) -> str:
        path = match.group(1)
        if path.split(".")[0] not in {"params", "steps"}:
            return ""
        value = lookup(scope, path)
        if value is None:
            return ""
        text = value if isinstance(value, str) else json.dumps(value, default=str)
        return text[:MAX_RENDERED]

    return _TEMPLATE.sub(fill, template)
