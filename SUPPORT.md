# Support

## Open source
Use GitHub: **Discussions** for questions, **Issues** for reproducible bugs and feature requests. Maintainers answer on a
best-effort basis. Never post secrets, tokens or customer data; for a vulnerability follow [SECURITY.md](SECURITY.md).

A good issue includes the version (`loamz-agents --version`, image tag), topology, what was expected and what happened,
the `X-Request-Id` response header if applicable, and relevant logs with secrets removed.

## Status
A cell reports its own health at `/health`, `/readyz` and `/metrics`. An operator offering a managed service should
publish a status page and link it from its trust page.
