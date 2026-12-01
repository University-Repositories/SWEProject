# Final review demo script

Two laptops play against one server. The easy way is the hosted site from [deploy.md](deploy.md): both laptops open the same link and nothing else has to run. The fallback is the local setup, where laptop A runs everything and laptop B only needs a browser. Each step names the issues it shows.

## Before the review

1. Hosted: deploy the commit you want to show (deploy.md step 3) and open the Service URL on both laptops. Local: follow "Running the demo on two machines" in the README and open Vite's `Network:` address on both laptops.
2. Register three accounts: `alice` on laptop A, `bob` on laptop B, and `mod`.
3. Make `mod` a moderator (#40). Hosted: deploy.md step 4. Local, from the repo root on laptop A:

   ```
   cargo run --release -p server --bin grant_moderator -- mod
   ```

4. Matches give 45 seconds a turn. For a shorter demo set `TURN_SECONDS` to 20, either in `.env` before starting the server or with `gcloud run services update beat4beat --region us-east4 --update-env-vars TURN_SECONDS=20`.
5. Hosted: open the site a minute before presenting so the database and server are awake (see "Before the demo" in deploy.md).

## The run-through

1. **Accounts:** log out and back in as `alice` to show the login works. Signed out, every play button opens the sign-in box first.
2. **Solo run** (#25, #26, #27, #28, #29, #30): as `alice`, press Solo run.
   - Search for a song that shares a credit with the opening song, pick it, then pick the shared credit (marked SHARED) and press "Link with ...". Do this three times and point out the score, the chain (newest first, with who linked each pair), and the credit uses, where each credit has 3 uses.
   - Pick a song with no shared credit to show the warning, then submit a credit anyway to show the rejection message.
   - Do one move with only the keyboard: type, arrow keys and Enter to pick the song, arrow keys and Enter to pick the credit, Enter to link.
   - Press End run. Refresh to show the run stays over.
3. **Search** (#18, #22): open Catalog and look up a song to show its credits.
4. **Two-player match** (#36, #37, #47):
   - `alice` presses Create match and reads out the 6 character invite code.
   - `bob` types the code under Join match. Both screens show the same opening song, three hearts each, whose turn it is, and the countdown.
   - Play a few turns. Point out that only the player whose turn it is gets the search box.
   - Let one turn run out to show it costs that player a heart on both screens, then refresh one laptop to show the match comes back as it was.
   - Keep going until someone has no hearts left. One laptop shows "You won!" and the other shows who won.
5. **Report a link** (#24, #45): as `alice`, press "Report this credit" under one link from the solo run or the match and write a short reason. The link now says "Waiting for review".
6. **Moderator** (#40, #41, #45): log in as `mod`, open Moderator in the header, and resolve the report with a decision and a reason. Back as `alice`, the link and the "Your reports" list on her profile now say "Reviewed".
7. **Profiles** (#42, #46): open Profile as `alice`, change the display name and bio, and refresh to show they stay. Show the record and the history with the solo run and the match. Open `bob`'s profile from the match history to show other players see it without the edit form.

## Dry run

1. Run the whole script above against the hosted site, or against a fresh clone for the local setup.
2. Write down anything that fails, fix only those blockers, and run the script again.
3. Tick both boxes on #38 once the script runs start to finish.
