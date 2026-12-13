# Deployment

Run it with Docker Compose: `deploy/compose/standalone` (server, PostgreSQL, Keycloak, document reader; optional HTTPS with Caddy). See its README.

The server image is built from the repository root: `docker build -f rs/Dockerfile .`. `.github/workflows/release-images.yml` publishes it on a `cell-vX.Y.Z` tag. Keycloak's realm for it is `compose/standalone/realm-loamz.json`. The sign-in page's look is `sign-in-theme/loamz`.
