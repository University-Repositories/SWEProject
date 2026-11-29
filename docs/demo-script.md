# Final review demo script

Two laptops play against one server. Laptop A runs everything, and laptop B only needs a browser. Each step names the issue that has to be merged for it to work.

## Before the review

1. On laptop A, follow the README from a fresh clone: `.env`, the database, the catalog import, then the server in release mode and Vite with `--host`. See "Running the demo on two machines" in the README.
2. Open the app on laptop A and on laptop B at Vite's `Network:` address.
3. Register three accounts: `alice` on laptop A, `bob` on laptop B, and `mod`.
4. Make `mod` a moderator from the repo root on laptop A (#40):

   ```
   cargo run --release -p server --bin grant_moderator -- mod
   ```

5. Leave `TURN_SECONDS` at 45, or set it to 20 in `.env` and restart the server for a shorter match.

## The run-through

1. **Accounts:** log out and log back in as `alice` to show the login works.
2. **Solo game** (#25, #26, #27, #28, #29): as `alice`, start a solo game, play three links, then try a credit that is not on the previous song to show the rejection. Point out the credit use counts, then end the game.
3. **Two-player match** (#36, #37, #47):
   - `alice` creates a match on laptop A and reads out the invite code.
   - `bob` joins with the code on laptop B. Both screens show the same opening song, lives, and timer.
   - Play a few turns. Show that `bob` cannot move on `alice`'s turn.
   - Let one turn run out to show it costs a life, then refresh one laptop to show the match comes back as it was.
   - Keep going until someone reaches zero lives and both laptops show the winner.
4. **Report a link** (#24, #45): as `alice`, report one link from the match with a short explanation.
5. **Moderator** (#40, #41, #45): log in as `mod`, open the moderator page, and resolve the report.
6. **Profiles** (#34, #42, #46): open the profiles for `alice` and `bob` and show both games in their history.

## Code freeze, Mon Nov 30

1. Clone the repo into a new folder and run the whole script above from it.
2. Write down anything that fails, fix only those blockers, and run the script again.
3. Tick both boxes on #38 once the script runs from the fresh clone.
