# How the client talks to the server

Every screen reads and writes through the Rust API under `/api`. The browser only ever talks to one origin: Vite forwards `/api` to the server during development, and in production the server serves the built client itself (see `docs/deploy.md`). Logging in sets an HTTP-only `b4b_session` cookie, and because everything is on one origin the browser sends it with every `fetch` without extra options.

## Screens

| Route | File | What it does | API calls |
| --- | --- | --- | --- |
| `/` | `Home.tsx` | Sign in and sign up, start a solo run, create a match, join one by code, resume a match in progress, your record | `auth`, `startGame`, `createMatch`, `joinMatch`, `getCurrentMatch`, `getProfile` |
| `/solo/:id` | `SoloGamePage.tsx` | Solo run: pick the next song and credit, the chain, credit uses, end the run, report a credit | `getGame`, `submitMove`, `endGame`, `startGame`, `listMyReports`, `createReport` |
| `/match/:id` | `MatchPage.tsx` | Private match: invite code while waiting, lives, whose turn, countdown, moves, the winner | `getMatch` every second, `submitMatchMove`, `cancelMatch`, `createMatch`, `listMyReports`, `createReport` |
| `/profile/:username` | `ProfilePage.tsx` | Display name, bio and record. History with Load more. Your own profile adds the edit form and your reports | `getProfile`, `updateProfile`, `getHistory`, `listMyReports` |
| `/search` | `SearchPage.tsx` | Catalog search and song details | `searchSongs`, `getRecording` |
| `/moderation` | `ModerationPage.tsx` | Open reports for moderators, resolve with a decision and reason | `listOpenReports`, `resolveReport` |
| anything else | `main.tsx` | Sends you to `/` | |

A signed-out visit to a game, match or profile page goes back to `/` and opens the sign-in box (`lib/useSession.ts`).

## API modules

All of them use `request` from `api/auth.ts`, which throws `ApiRequestError` with the status and the server's error body for any non-2xx answer.

| File | Routes |
| --- | --- |
| `api/auth.ts` | `POST /api/auth/register`, `POST /api/auth/login`, `GET /api/auth/me`, `POST /api/auth/logout` |
| `api/catalog.ts` | `GET /api/catalog/search?q=&limit=`, `GET /api/catalog/recordings/{id}` |
| `api/games.ts` | `POST /api/games`, `GET /api/games/{id}`, `POST /api/games/{id}/moves`, `POST /api/games/{id}/end` |
| `api/matches.ts` | `POST /api/matches`, `POST /api/matches/join`, `GET /api/matches/current`, `GET /api/matches/{id}`, `POST /api/matches/{id}/moves`, `POST /api/matches/{id}/cancel` |
| `api/profiles.ts` | `GET /api/users/{username}`, `PATCH /api/users/me`, `GET /api/users/{username}/games?limit=&before=` |
| `api/reports.ts` | `POST /api/reports`, `GET /api/reports` |
| `api/moderation.ts` | `GET /api/moderation/reports`, `POST /api/moderation/reports/{id}/resolve` |

Request and response types come from `api/generated/`, which `cargo test` writes from the Rust types with ts-rs. Don't edit those files by hand. CI fails if they are out of date.

## Shared pieces

- `components/MovePicker.tsx`: the two steps of a move. Search for a song by title (`SongSearch`), then pick one of the credits it shares with the previous song (`CreditList`). Its other credits are shown but can't be picked, and neither can shared credits that are used up. When nothing can be picked, the picker says why and focus goes to Change song. Otherwise focus moves to the first credit after a pick and to the Link button after a credit, so a whole move works from the keyboard.
- `components/ChainView.tsx`: the chain newest first, who linked each pair and with which credit, the credit uses panel, and the report form. A report sends the credit id, with the song and credit written in front of the note so the moderator knows which link it is about.
- `components/AppHeader.tsx`: the header on every page except home and moderation.
- `lib/messages.ts`: turns move rejections and API error codes into sentences.
- `lib/reports.ts`: the newest report status for each credit, for the "Waiting for review" and "Reviewed" labels.

## Matches and time

The match page asks for the match every second and keeps whichever answer has the higher `version`, so a slow poll can't undo a move. The countdown uses `turnEndsAt` and `serverTime` from the server, so a wrong clock on the laptop doesn't change it. Turn timeouts are applied by the server whenever someone asks for the match, so nothing has to run in the background.
