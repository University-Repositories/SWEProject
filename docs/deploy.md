# Hosting the site

The hosted version is one Cloud Run service and one Neon database. The Rust server serves the built React app and the API from the same address, so the login cookie works without any extra setup, and players only need the link. Matches still run through the server exactly like they do locally.

What you end up with is an address like `https://beat4beat-abc123xyz-uk.a.run.app`.

## What you need

- A Google Cloud project with billing turned on (the free trial works) and the [gcloud CLI](https://cloud.google.com/sdk/docs/install). Log in once with `gcloud auth login` and pick the project with `gcloud config set project <project-id>`.
- A [Neon](https://neon.com) account. The free plan is enough.
- The repo checked out at the commit you want live, with Rust installed as in the README.

Cloud Run and Neon both have free usage tiers that a class demo stays inside. Setting a budget alert under Billing is a cheap safety net.

## 1. Create the database

1. In Neon, create a project with Postgres 17 (what CI uses) in **AWS US East 1 (N. Virginia)**. Every request runs several queries, so the database and the server should be in the same area. Step 3 puts the server in `us-east4`, which is also in Virginia. If you pick another Neon region, pick the Cloud Run region closest to it.
2. Open **Connect**, turn **Connection pooling off**, and copy the connection string. It looks like:

   ```
   postgresql://neondb_owner:npg_xxxxxxxx@ep-cool-name-a1b2c3d4.us-east-1.aws.neon.tech/neondb?sslmode=require&channel_binding=require
   ```

   The host must not contain `-pooler`. The server runs its migrations when it starts, and migrations need a direct connection.

3. Change `sslmode=require` to `sslmode=verify-full`. With `require` the connection is encrypted, but the server never checks that it is really talking to Neon. `verify-full` checks Neon's certificate, which is signed by Let's Encrypt and already trusted by the server. The server ignores `channel_binding`, so that part can stay.

This string is the `DATABASE_URL` everywhere below. It contains the password, so keep it out of the repo and out of chat.

## 2. Load the songs

From the repo root on your laptop:

```
# macOS, Linux, Git Bash
DATABASE_URL='<connection string>' cargo run --release -p data_management --bin catalog_import

# Windows PowerShell
$env:DATABASE_URL='<connection string>'; cargo run --release -p data_management --bin catalog_import; Remove-Item Env:DATABASE_URL
```

It creates the tables, loads the bundled catalog (`dataManagement/data/musicbrainz_subset.json`), and prints a coverage report. Running it again updates rows instead of adding copies. It prints the connection string when it starts, so don't paste its output anywhere.

Every row is a separate round trip, so with the big catalog this can take 10 to 20 minutes over home internet and it prints nothing until the end. If that is too slow, or your network blocks port 5432, run it next to the database instead, after step 3:

```
gcloud run services describe beat4beat --region us-east4 --format "value(spec.template.spec.containers[0].image)"
gcloud run jobs deploy beat4beat-import --region us-east4 --image <image printed above> --command catalog_import --set-env-vars "DATABASE_URL=<connection string>" --max-retries 0 --task-timeout 30m --wait
```

The image already contains `catalog_import` with the catalog compiled in. After a redeploy with a new song file, run both commands again so the job uses the new image.

## 3. Deploy the site

From the repo root:

```
gcloud services enable run.googleapis.com cloudbuild.googleapis.com artifactregistry.googleapis.com compute.googleapis.com
gcloud projects describe <project-id> --format "value(projectNumber)"
gcloud projects add-iam-policy-binding <project-id> --member serviceAccount:<project-number>-compute@developer.gserviceaccount.com --role roles/run.builder
gcloud run deploy beat4beat --source . --region us-east4 --allow-unauthenticated --max-instances 3 --concurrency 20 --set-env-vars "DATABASE_URL=<connection string>,SESSION_TTL_SECONDS=604800,COOKIE_SECURE=true,TURN_SECONDS=45"
```

- The build runs as the project's Compute Engine default service account, which needs the Cloud Run Builder role. The second and third commands give it that role using the project number the second one prints. The role takes a couple of minutes to apply, so wait a bit before the first deploy.
- The first time, it asks to create an Artifact Registry repository. Say yes.
- Cloud Build runs the `Dockerfile`: it builds the client, builds the server in release mode, and copies both into a small image. A build takes around 10 minutes, most of it compiling Rust.
- At the end it prints a `Service URL`. That is the site.
- Leave `BIND_ADDRESS` unset. Cloud Run tells the server which port to use through `PORT`, and the image sets `STATIC_DIR` to the built client.
- `COOKIE_SECURE=true` is required because the site is HTTPS.
- Every login hashes the password with about 19 MB of memory. `--concurrency 20` caps how many requests one server handles at once, so a burst of logins can't run it out of memory. Polling requests are quick, so 20 is plenty for a demo.

Check it with `<Service URL>/api/health`, which should answer `{"status":"ok"}`.

## 4. Make a moderator

Register the account on the live site first, then from the repo root:

```
# macOS, Linux, Git Bash
DATABASE_URL='<connection string>' cargo run --release -p server --bin grant_moderator -- <username>

# Windows PowerShell
$env:DATABASE_URL='<connection string>'; cargo run --release -p server --bin grant_moderator -- <username>; Remove-Item Env:DATABASE_URL
```

Refresh the page and the Moderator link shows up in the header.

## 5. Try it

Open the Service URL in a normal window and a private window, register two accounts, and run through `docs/demo-script.md`.

## Updating the site

After new work merges to `main`:

```
git pull
gcloud run deploy beat4beat --source . --region us-east4
```

The environment variables from the first deploy stay. New migrations run when the new version starts. If the song file changed, run step 2 again.

## Before the demo

Neon pauses the database after 5 idle minutes and Cloud Run stops the server when nobody is using it, so the first click after a quiet spell takes a few seconds. Open the site a minute before presenting, or keep one server running during the review and turn it back off after:

```
gcloud run services update beat4beat --region us-east4 --min-instances 1
gcloud run services update beat4beat --region us-east4 --min-instances 0
```

## When something is wrong

- Logs: `gcloud run services logs read beat4beat --region us-east4 --limit 50`
- The deploy says the container failed to start: the logs show `database connection failed` or `database migration failed`. Check the password in `DATABASE_URL`, that it ends with `sslmode=verify-full`, and that the host has no `-pooler`. A certificate error means the host was not copied exactly from Neon. Fix it with `gcloud run services update beat4beat --region us-east4 --update-env-vars "DATABASE_URL=<connection string>"`.
- Signing in works but the next page acts signed out: `COOKIE_SECURE` has to be `true` on the HTTPS address and `false` on `http://localhost`.
- Don't put Firebase Hosting in front of the service for a nicer address. Firebase only forwards a cookie named `__session`, so the `b4b_session` login cookie would never reach the server.
- The build fails with a message about `Cargo.lock`: a `Cargo.toml` change was merged without its `Cargo.lock` change. Run `cargo build` locally and commit `Cargo.lock`.

## Running the image anywhere else

Any host that builds a Dockerfile and sets `PORT` works the same way, for example Render, Fly.io or Railway. Give it the same four environment variables.

To try the production setup on your machine without Docker:

```
cd frontEnd
npm ci
npm run build
cd ..
STATIC_DIR=frontEnd/dist cargo run --release -p server
```

Then open `http://127.0.0.1:3000`. The server serves the client and the API together, the same way it does on Cloud Run.
