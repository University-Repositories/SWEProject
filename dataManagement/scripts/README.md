# Growing the song catalog

`expand_catalog.py` looks up every `title | artist` line in `seed_songs.txt` on MusicBrainz and adds the songs to `../data/musicbrainz_subset.json`, the file `catalog_import` loads. For each song it keeps the artists, features, the original album, up to 3 producers and up to 4 writers. A credit that already exists keeps its id, so new songs link to the old ones, and a new song that shares no credit with any other song is dropped because nobody could link to it.

The first part of `seed_songs.txt` is a hand-picked list. The rest is every Billboard Hot 100 top 10 hit that wasn't already listed, taken from the chart history in [utdata/rwd-billboard-data](https://github.com/utdata/rwd-billboard-data), most popular first in each decade.

MusicBrainz allows one request a second, so each new song takes about 6 seconds and the whole list takes longer than one Actions run allows. Every answer is cached, so a second run skips what the first one already fetched and carries on from there.

## Option 1: GitHub Actions (no laptop needed)

The workflow file has to be on `main` before it shows up.

1. Actions tab, "Expand song catalog", Run workflow. The defaults look up every seed and stop after 320 minutes.
2. When it finishes, the run page shows how many songs were added and the import check. Download the `musicbrainz_subset` artifact at the bottom of the page.
3. Unzip it over `dataManagement/data/musicbrainz_subset.json`, commit on a branch, and open a pull request.

If it stopped because the time ran out, run it again on the branch with the new file. The cached answers make the second run start where the first stopped.

## Option 2: on your laptop

Python 3.9 or newer, nothing to install.

```
python3 dataManagement/scripts/expand_catalog.py --limit 5 --dry-run
python3 dataManagement/scripts/expand_catalog.py
```

The first command checks 5 seeds and saves nothing. The second does all of them and saves the file. Ctrl+C or `--minutes N` stops early and still saves what it found.

## After the new file is merged

```
cargo run --release -p data_management --bin catalog_import
```

Run that against every database that should get the new songs, including the hosted one (see `docs/deploy.md`). It updates existing rows instead of adding copies, so running it twice is safe.

To add songs later, add lines to `seed_songs.txt`. Lines starting with `#` start a new section, and the script takes one seed from each section in turn, so a run that stops early still covers every section.
