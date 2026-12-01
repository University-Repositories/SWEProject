# SWEProject

A two player PVP game where players name songs related to each other by their artist or other details. First one to run out ideas loses.

## Repository layout

| Folder            | Contents                                                                   |
| ----------------- | -------------------------------------------------------------------------- |
| `gameEngine/`     | `game_engine` crate: game rules (link validation, credit use counting, turns and lives) |
| `dataManagement/` | `data_management` crate: database migrations, repositories, catalog import |
| `authentication/` | `authentication` crate: accounts service                                   |
| `server/`         | `server` crate: web server and API                                         |
| `frontEnd/`       | React and TypeScript client, built with Vite                               |
| `docs/`           | Demo script for the final review and the hosting guide                     |

The root `Cargo.toml` makes the four Rust folders one Cargo workspace, so every `cargo` command below runs from the repo root.

## Prerequisites

- Git
- Rust 1.85 or newer, installed with [rustup](https://rustup.rs). On Windows, let the installer add the Visual Studio C++ build tools.
- Docker Desktop, or Docker Engine with the Compose plugin
- Node.js 22 LTS, for the client

Check your versions with `rustc --version` and `node --version`.

## First-time setup

### 1. Clone the repo

```
git clone https://github.com/University-Repositories/SWEProject.git
cd SWEProject
```

### 2. Create your `.env` file

Create a file named `.env` at the repo root containing these lines. Git ignores it.

```
DATABASE_URL=postgres://beat4beat:beat4beat@localhost:5432/beat4beat
POSTGRES_USER=beat4beat
POSTGRES_PASSWORD=beat4beat
POSTGRES_DB=beat4beat
SESSION_TTL_SECONDS=604800
COOKIE_SECURE=false
```

`SESSION_TTL_SECONDS=604800` keeps a login for 7 days. `COOKIE_SECURE=false` lets the session cookie work over plain `http://` on your machine. The server reads `.env` when it starts, so run it from the repo root. The other settings are optional and listed under [Settings](#settings).

### 3. Start the database

```
docker compose up -d
```

The database user, password, and database name default to `beat4beat`. Check that it accepts connections:

```
docker compose exec db pg_isready -U beat4beat
```

The output should end with `accepting connections`.

### 4. Build and test everything

```
cargo build
cargo test
```

### 5. Import the song catalog

```
cargo run -p data_management --bin catalog_import
```

This loads the bundled MusicBrainz songs. The game needs them to pick opening songs. Running it again updates the same rows instead of adding copies.

### 6. Run the server

```
cargo run -p server
```

It prints `server listening on 127.0.0.1:3000`. The server runs the database migrations in `dataManagement/migrations/` every time it starts, so you do not need `sqlx-cli`. Leave it running.

### 7. Run the client

In a second terminal:

```
cd frontEnd
npm ci
npm run dev
```

`npm ci` installs the exact versions in `package-lock.json` without rewriting it. Open the URL Vite prints, usually `http://localhost:5173`, to reach the login page. Vite sends every `/api` request to the server at `127.0.0.1:3000`, so the browser only ever talks to Vite and the session cookie stays on one site.

## Settings

The server reads these from `.env` or the environment.

| Name                  | Required | Default          | What it does                                           |
| --------------------- | -------- | ---------------- | ------------------------------------------------------ |
| `DATABASE_URL`        | Yes      |                  | PostgreSQL connection string                           |
| `SESSION_TTL_SECONDS` | Yes      |                  | How long a login lasts, in seconds                     |
| `COOKIE_SECURE`       | Yes      |                  | `true` only when the site is served over HTTPS         |
| `BIND_ADDRESS`        | No       | `127.0.0.1:3000` | Address and port the server listens on                 |
| `PORT`                | No       |                  | Used by hosts like Cloud Run. When `BIND_ADDRESS` is unset, the server listens on `0.0.0.0:PORT` |
| `TURN_SECONDS`        | No       | `45`             | Seconds a player has to answer in a match, 1 to 3600   |
| `STATIC_DIR`          | No       |                  | Folder with the built client (`frontEnd/dist`). When set, the server serves the site as well as `/api` |

## Everyday commands

| Task                           | Command                                         |
| ------------------------------ | ----------------------------------------------- |
| Start the database             | `docker compose up -d`                          |
| Stop the database (keeps data) | `docker compose down`                           |
| Stop and delete all data       | `docker compose down -v`                        |
| Run the server                 | `cargo run -p server`                           |
| Run the client                 | `npm run dev` inside `frontEnd`                 |
| Build                          | `cargo build`                                   |
| Run all tests                  | `cargo test`                                    |
| Run database tests             | `cargo test -p data_management --test game_db_test` |
| Run route tests                | `cargo test -p authentication -p server --test accounts --test catalog --test games --test matches -- --ignored` |
| Run catalog import             | `cargo run -p data_management --bin catalog_import` |
| Format code                    | `cargo fmt --all`                               |
| Lint                           | `cargo clippy --all-targets -- -D warnings`     |
| Lint and build the client      | `npm run lint` and `npm run build` inside `frontEnd` |

The route tests need `ACCOUNT_TEST_DATABASE_URL` set to a database they can use, for example the same value as `DATABASE_URL`. Each test makes its own schema and drops it at the end. Run the format and lint commands before you push.

## Running the demo on two machines

One laptop runs everything and the second laptop only needs a browser.

1. On the host laptop, start the database and import the catalog as in setup steps 3 and 5.
2. Run the server in release mode. Password hashing is slow in debug builds, so logins lag without it.

   ```
   cargo run --release -p server
   ```

3. Run Vite so other machines can reach it:

   ```
   cd frontEnd
   npm run dev -- --host
   ```

   Vite prints a `Network:` address such as `http://192.168.1.20:5173`.

4. On the second laptop, open that `Network:` address. Requests go to Vite on the host, and Vite sends `/api` on to the host's server, so the server can keep listening on `127.0.0.1`.
5. If the page does not load, allow port 5173 through the host's firewall. Windows asks the first time Vite runs, so choose private networks. Campus Wi-Fi often blocks laptops from reaching each other, so if it still fails, connect both laptops to a phone hotspot and use the new `Network:` address.

To play a match, one player creates it and reads out the 6 character invite code, and the other joins with that code. Set `TURN_SECONDS` lower in `.env` for a faster demo. The full run-through for the final review is in [docs/demo-script.md](docs/demo-script.md).

## Hosted site

The same code runs on the internet with one Cloud Run service and a Neon database, so players only need a link and nobody has to share a network. The `Dockerfile` builds the client and the server into one image, and the server serves both from the same address. Setup, redeploys and troubleshooting are in [docs/deploy.md](docs/deploy.md).

## Workflow

- Branch from `main` and open a pull request. Nobody pushes to `main` directly.
- Every pull request needs one approving review and passing CI before it merges.
- Never commit `.env`.

## Troubleshooting

- Port 5432 already in use: another PostgreSQL is running on your machine. Stop it, then run `docker compose up -d` again.
- Windows build error mentioning `link.exe` or `link: extra operand`: the Visual Studio C++ build tools are missing. Add the "Desktop development with C++" workload in the Visual Studio Installer.
- The server stops with `DATABASE_URL is required` or a similar message: `.env` is missing a line from step 2, or the server was started outside the repo root.
- The client loads but every action fails: the server is not running, or it is not on `127.0.0.1:3000`.

### Grant a moderator role

Register the account first, then run this with the same `DATABASE_URL` as the server.

```sh
cargo run -p server --bin grant_moderator -- <username>
```

### Game and report API

These routes require a session cookie. Send JSON on game start, move submission,
report creation, and report resolution.

| Method and path | Response |
| --- | --- |
| `POST /api/games` | `201 GameState`. Send `{}` to get a random opening. |
| `GET /api/games/{id}` | `200 GameState` for the game's owner. |
| `POST /api/games/{id}/moves` | `200 MoveResult`, including moves the game rules reject. |
| `POST /api/games/{id}/end` | `200 GameState` on the first end and `409 GAME_ENDED` on repeats. |
| `POST /api/reports` | `201 Report`. Send a move ID or credit ID and an explanation. |
| `GET /api/reports` | `200` with your own reports, newest first. |
| `GET /api/reports/{id}` | `200 Report` for the reporter. |
| `GET /api/moderation/reports?status=open` | `200` with open reports, oldest first. Moderator only. |
| `POST /api/moderation/reports/{id}/resolve` | `200 Report`. Send `decision` (`upheld` or `dismissed`) and `reason`. Moderator only. |
