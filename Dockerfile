# One image for the whole site: the Rust server serves the built React app and the API
# from the same origin, so the session cookie works without CORS.
# How to deploy it to Cloud Run is in docs/deploy.md.

# 1. Build the client
FROM node:22-bookworm-slim AS web
WORKDIR /web
COPY frontEnd/package.json frontEnd/package-lock.json ./
RUN npm ci
COPY frontEnd/ ./
# the .gz copies let the server send a third of the bytes to browsers that accept gzip
RUN npm run build && find dist/assets -type f \( -name '*.js' -o -name '*.css' \) -exec gzip -k -9 {} +

# 2. Build the server and the two admin tools
FROM rust:1-bookworm AS server
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p server --bin server --bin grant_moderator \
    && cargo build --release --locked -p data_management --bin catalog_import

# 3. Small runtime image
FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --no-create-home beat4beat
COPY --from=server /src/target/release/server /src/target/release/grant_moderator /src/target/release/catalog_import /usr/local/bin/
COPY --from=web /web/dist /srv/web
# Cloud Run sets PORT itself. The default here is for docker run.
ENV STATIC_DIR=/srv/web \
    PORT=8080
USER beat4beat
EXPOSE 8080
CMD ["server"]
