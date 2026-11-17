# Data Management (`data_management`)

This crate manages the PostgreSQL database schema migrations, repositories (`UserRepo`, `SessionRepo`, `CatalogRepo`), dev fixtures, and catalog imports for Beat4Beat.

---

## Quick Reference Commands

All commands below are run from the **repository root**:

| Action | Command |
| :--- | :--- |
| **Start Database** | `docker compose up -d` |
| **Run Migrations** | `sqlx migrate run --source dataManagement/migrations` |
| **Seed Dev Fixture (CLI)** | `cargo run -p data_management --bin catalog_import -- --fixture` |
| **Seed Dev Fixture (Docker SQL)** | `docker compose exec -T db psql -U beat4beat -d beat4beat < dataManagement/fixtures/dev_fixture.sql` |
| **Run Catalog Import (100+ Songs)** | `cargo run -p data_management --bin catalog_import` |
| **Run Integration Tests** | `cargo test -p data_management --test game_db_test` |
| **Format Check** | `cargo fmt --all -- --check` |
| **Lint Check** | `cargo clippy --all-targets -- -D warnings` |

---

## 1. Migrations

Migrations are located in `migrations/`:
* `0001_users_and_sessions.sql`: Creates `users` and `sessions` tables with indexes and constraints.
* `0002_catalog.sql`: Enables `pg_trgm` extension and creates `recordings`, `credit_entities`, and `recording_credits` tables with trigram GIN indexes.
* `0003_games.sql`: Creates `games`, `game_players`, `moves`, and `reports` tables with relational constraints and indexes.
* `0004_matches_roles_profiles.sql`: Adds `bio` to `users`; adds `invite_code`, `turn_user_id`, `turn_number`, `turn_deadline`, `version` to `games` and supports `'waiting'` status; adds `decision` to `reports`; creates `match_queue` table.

To apply migrations manually:
```bash
# From repo root:
sqlx migrate run --source dataManagement/migrations

# Or from inside dataManagement/:
sqlx migrate run --source migrations
```

---

## 2. Dev Fixture

A seed script with 12 interconnected songs, shared credits, and same-title edge cases (`"Hold On"` by different artists) to unblock service and UI development.

* **Via CLI:**
  ```bash
  cargo run -p data_management --bin catalog_import -- --fixture
  ```
* **Programmatically in Rust (inside services or tests):**
  ```rust
  data_management::seed_dev_fixture(&pool).await?;
  ```
* **Via Docker SQL:**
  ```bash
  docker compose exec -T db psql -U beat4beat -d beat4beat < dataManagement/fixtures/dev_fixture.sql
  ```

---

## 3. Catalog Import & Coverage Report

The `catalog_import` binary loads MusicBrainz recordings, validates credits, filters songs with $< 2$ distinct credit entities, and prints a coverage report.

* **Run with bundled offline dataset (100+ songs):**
  ```bash
  cargo run -p data_management --bin catalog_import
  ```
* **Run with a custom JSON dataset:**
  ```bash
  cargo run -p data_management --bin catalog_import -- path/to/dataset.json
  ```
* **Override minimum credit threshold:**
  ```bash
  MIN_CREDIT_COUNT=3 cargo run -p data_management --bin catalog_import
  ```

---

## 4. Repositories

* **`UserRepo`**:
  * `create(username, password_hash) -> Result<UserRow, RepoError>` (Returns `Conflict` on case-insensitive duplicate username)
  * `find_by_username(username) -> Result<Option<UserRow>, RepoError>` (Matches ignoring case)
  * `find_by_id(id) -> Result<Option<UserRow>, RepoError>`
  * `get_role(user_id) -> Result<Option<String>, RepoError>`
  * `set_role(user_id, role) -> Result<bool, RepoError>`
  * `update_profile(user_id, display_name, bio) -> Result<bool, RepoError>` (alias: `update_display_name_and_bio`)
* **`SessionRepo`**:
  * `create(user_id, token_hash, expires_at) -> Result<(), RepoError>`
  * `find_valid(token_hash, now) -> Result<Option<SessionRow>, RepoError>` (Expired sessions return `None`)
  * `delete(token_hash) -> Result<(), RepoError>` (Safe no-op if session is missing)
* **`CatalogRepo`**:
  * `search(query, limit) -> Result<Vec<RecordingSummaryRow>, RepoError>` (Filtered by title or artist matching query with pg_trgm % operator, ranked by trigram similarity, breaks ties by `year ASC`, then `id`)
  * `get_recording(id) -> Result<Option<RecordingDetailRow>, RepoError>` (Credits ordered by `role`, then `name`)
  * `get_credit_ids(id) -> Result<Vec<Uuid>, RepoError>` (Deduplicated credit entity IDs)
  * `random_playable_recording() -> Result<Option<Uuid>, RepoError>` (Random recording sharing at least one credit with another recording)
* **`GameRepo`**:
  * `create_solo(user_id, opening_recording_id) -> Result<GameRow, RepoError>` (Creates game and player row in one transaction)
  * `create_match(player_one_id, player_two_id, opening_recording_id) -> Result<GameRow, RepoError>` (Creates live match with two players)
  * `get(id) -> Result<Option<GameRow>, RepoError>`
  * `get_players(game_id) -> Result<Vec<GamePlayerRow>, RepoError>`
  * `list_moves(game_id) -> Result<Vec<MoveRow>, RepoError>` (Ordered by `turn_number ASC`)
  * `add_move(game_id, user_id, turn_number, recording_id, credit_id) -> Result<MoveRow, RepoError>` (Returns `Conflict` on duplicate turn)
  * `end(game_id, accepted_links) -> Result<bool, RepoError>` (Updates only active games; returns whether updated)
  * `end_with_winner(game_id, accepted_links, winner_user_id) -> Result<bool, RepoError>`
  * `list_user_games(user_id, limit, before) -> Result<Vec<UserGameRow>, RepoError>` (Lists user's ended games, newest first, with mode, accepted links, opponent username for matches, won or lost, and end time; paged with limit and before time)
  * `get_user_record(user_id) -> Result<UserRecord, RepoError>` (Computes user record: best solo chain, matches won, matches lost; excludes active games)
  * Match convenience delegates: `create_waiting_match`, `find_match_by_invite_code`, `add_second_player`, `load_match`, `save_match`, `find_user_waiting_or_active_match`
* **`MatchRepo`**:
  * `create_waiting_match(creator_user_id, opening_recording_id, invite_code) -> Result<GameRow, RepoError>` (Creates waiting match with invite code and creator as player 1)
  * `find_by_invite_code(invite_code) -> Result<Option<GameRow>, RepoError>`
  * `add_second_player(game_id, second_player_user_id) -> Result<bool, RepoError>` (Adds player 2, transitions status to `'active'`, turn 1, increments version)
  * `load_match(game_id) -> Result<Option<MatchDetails>, RepoError>` (Loads game, player list, and ordered move list)
  * `save_match(game_id, expected_version, status, turn_user_id, turn_number, turn_deadline, accepted_links, winner_user_id) -> Result<bool, RepoError>` (Optimistic locking: succeeds only if current version matches expected version)
  * `find_user_waiting_or_active_match(user_id) -> Result<Option<GameRow>, RepoError>`
* **`ReportRepo`**:
  * `create(reporter_id, move_id, credit_id, explanation) -> Result<ReportRow, RepoError>`
  * `get(id) -> Result<Option<ReportRow>, RepoError>`

All repository methods also offer an `_with_executor` variant for use inside database transactions.

---

## 5. Running Tests

```bash
# Run all dataManagement tests:
cargo test -p data_management

# Run integration tests with console output:
cargo test -p data_management --test game_db_test -- --nocapture
```
