# Disaster recovery

What can be lost, how to bring it back, and how we prove it works.

## Objectives (design targets, not a contract)
| | Target | How |
| --- | --- | --- |
| Recovery point (data loss) | 5 minutes for the database; versions for files | Point-in-time recovery on the managed database; object-store versioning |
| Recovery time, one database | Minutes (measured weekly, see below) | Restore from snapshot or backup |
| Recovery time, a whole cell | Hours | Terraform recreates the infrastructure, then restore in the order below |
| Controller or API replica failure | Seconds | Replicas, disruption budgets and the elected controller (`operations.md`) |

## What to protect
| State | Where | Protection |
| --- | --- | --- |
| Catalog, grants, audit chain, access tokens, legal holds | PostgreSQL `loamz_data` | Managed backups and point-in-time recovery (14 days in the Terraform modules); multi-AZ option |
| Agent threads, runs, scheduled work | PostgreSQL `agentdb` | Same |
| Document and memory index | PostgreSQL `data_retrieval` | Same; can also be rebuilt from the stored documents (`reindex`) |
| Compute queue | PostgreSQL `loamz_compute` (HA) or a volume | Same; the queue is transient: jobs that were running are retried after a restore |
| Identity | PostgreSQL `keycloak` | Same; export the realm for a second copy |
| Table and file data | Object storage | Bucket versioning (volumes), cross-region replication if your recovery point needs it, optional customer-managed keys |
| Secrets and keys | Kubernetes secret, key service | Your secret manager; losing a customer-managed key makes the data unreadable by design |

## Restoring a cell, in order
1. **Infrastructure.** Re-apply the Terraform module (network, cluster, database, buckets) in the recovery region.
2. **Object storage.** Restore the buckets from replication or versions; no application step is needed.
3. **PostgreSQL.** Restore to the chosen point in time (RDS point-in-time restore, Cloud SQL clone or restore, Azure flexible
   server restore), one database at a time or the whole instance. Create the databases that are missing
   (`agentdb`, `keycloak`, `loamz_data`, `data_retrieval`, `loamz_compute`).
4. **Secrets.** Recreate the cell secret (or `existingSecret`), including the ticket keys and, if used, point the cell at
   the same KMS key.
5. **Deploy** the chart at the version that wrote the data. The services run their schema upgrades on start.
6. **Verify.** `GET /api/v1/audit-events:verify` returns `ok: true`; list a catalog and read a file; run the end-to-end
   script against the cell.

Changes made between the recovery point and the failure are lost; the audit log shows where it ends.

## The drill
There is no automated restore drill for the Rust server yet. Until there is, do it by hand before an audit or a change window: `pg_dump` the database, `pg_restore` it into a scratch database of the same major version, start the server on it, and check that the agents, threads and audit log are all there.

- A full-cell exercise (steps 1 to 6 in a second region) is the operator's to schedule at least twice a year; record the
  time it took against the objectives above.
