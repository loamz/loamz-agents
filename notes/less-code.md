# Less code of our own

The rule: most lines come from maintained libraries and tools; we write only what is ours (the seam: sign-in, authorization,
audit, the product's own screens). Before writing anything, name the library that does it. Before keeping anything, ask the same.
Each item below is a **candidate**, not a decision: read the code and write a half-page note (what it does, the library, what we lose)
before deleting. Measured 2026-12-06 (source lines, generated code excluded).

| Where | Lines | Candidate | Why it may go |
|---|---|---|---|
| Data `compute/knowledge`, `ai/gateway` | ~8k | One owner for document search and model calls: Agents (it has both). Data keeps governance and tables. | Two products maintain RAG and an LLM gateway. |
| Data `ai/mlflow`, `compute/pipelines`, `compute/features` | ~15k | Cut back to the seam around MLflow, Airflow and Feast. | The rule is to embed the tool's own screens and write only sign-in, authorization and audit. |
| Data `storage/tables` (Iceberg catalog) | ~3k | Evaluate an existing Iceberg REST catalog (for example Lakekeeper, Rust, Apache-2.0) with our authorization in front. | We hand-write a catalog server. Our governance has to stay in the path, so this needs a real look. |
| Data `server/lake/src/grants/sigv4.rs` | 141 | The AWS SDK's signing crate. | Hand-written request signing. |
| Data `specs/data/v1/openapi.yaml` | hand-kept | Generate it from the code (utoipa), as Agents does. | A hand-kept spec drifts; the Agents server already proves the way. |
| Data `compute/service.rs` | 3.8k, one file | Split by use case: submit, lease, report, targets. | Not fewer lines, but the file every change touches. |
| Data server tests | 28k | Split the three biggest files by subject; drop duplicated cases; no fixed sleeps. | Slow and hard to read. |
| Compute choices | | Ray and AWS first; Kubernetes and serverless later. The folder store (tests only) goes if nothing needs it. | Every option multiplies tests and docs. |
| Data web | 24k, 17 screens | Compare screens that do one job (SQL lab, notebooks, dashboards). | Superset and the editor already do some of them. |
| Chat | 46k | Audit: how much agents UI of its own is left. | Chat frames the Agents console. |
| Both servers: sign-in token check, problem+json, database layer | | One shared crate, or a library (`jsonwebtoken`, `openidconnect`). | Written twice (Agents and Data). |

Done already: Python deleted from Agents; Modal removed; DuckDB being replaced by Polars (task/data-nanook, task/data-polars-jobs,
task/cx-polars-only, task/ag-polars-only); SDK calls generated (progenitor, openapi-python-client).

Order: Data's duplicate AI features first (largest, and it decides what Data is), then the hand-kept spec and `sigv4.rs` (small, safe),
then the rest one at a time. Each one gets its own brief in `tasks/`.
