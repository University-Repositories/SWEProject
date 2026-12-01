#!/usr/bin/env python3
"""Adds songs from MusicBrainz to dataManagement/data/musicbrainz_subset.json.

    python3 dataManagement/scripts/expand_catalog.py --limit 5 --dry-run   # quick check
    python3 dataManagement/scripts/expand_catalog.py                       # every seed
    python3 dataManagement/scripts/expand_catalog.py --minutes 60          # stop after an hour

Seeds are "title | artist" lines in seed_songs.txt. MusicBrainz allows one request a
second, so a song takes about 3 seconds. Ctrl+C or --minutes stops early and still saves
what was found, and every response is cached in ~/.cache/beat4beat-musicbrainz so a
rerun skips straight to where the last one stopped. The "Expand song catalog" GitHub
Actions workflow runs the same thing without a laptop.
"""

import argparse
import hashlib
import json
import os
import re
import sys
import time
import unicodedata
import uuid
from collections import Counter
from pathlib import Path
from urllib.error import HTTPError
from urllib.parse import quote_plus, urlencode
from urllib.request import Request, urlopen

SCRIPTS = Path(__file__).resolve().parent
DATA = SCRIPTS.parent / "data" / "musicbrainz_subset.json"
SEEDS = SCRIPTS / "seed_songs.txt"
CACHE = Path.home() / ".cache" / "beat4beat-musicbrainz"
API = "https://musicbrainz.org/ws/2"
USER_AGENT = "Beat4Beat/0.2 ( https://github.com/University-Repositories/SWEProject )"
ALBUM_NAMESPACE = uuid.UUID("5b6f3c1e-8d2a-4f7b-9c3e-2a1d4e6f8b90")
FULL_INC = "artists+releases+release-groups+artist-rels+work-rels+work-level-rels"
BASIC_INC = "artists+releases+release-groups+artist-rels+work-rels"
MAX_PRODUCERS = 3
MAX_WRITERS = 4
HARD_SKIP = re.compile(
    r"\b(live|demo|acoustic|instrumental|karaoke|a cappella|cover|rehearsal|unplugged)\b", re.I
)
SOFT_SKIP = re.compile(
    r"\b(remix|mix|edit|version|mono|remaster|remastered|reprise|session|take|single)\b", re.I
)
FEATURE = re.compile(r"\b(feat|ft|featuring|with)\b", re.I)
WRITER_TYPES = {"composer", "lyricist", "writer"}
SIDE_PRODUCERS = {"executive", "assistant", "associate", "additional"}
PARENS = re.compile(r"\s*[\(\[][^\)\]]*[\)\]]")
QUOTES = str.maketrans(
    {
        "‘": "'",
        "’": "'",
        "“": '"',
        "”": '"',
        "‐": "-",
        "‑": "-",
        "‒": "-",
        "–": "-",
        "—": "-",
        "…": "...",
    }
)


class MusicBrainz:
    def __init__(self, cache, delay):
        self.cache = cache
        self.delay = delay
        self.last = 0.0
        self.requests = 0
        self.full_inc = True
        cache.mkdir(parents=True, exist_ok=True)

    def get(self, path, params):
        query = urlencode(sorted({**params, "fmt": "json"}.items()), safe="+", quote_via=quote_plus)
        url = f"{API}/{path}?{query}"
        cached = self.cache / (hashlib.sha1(url.encode()).hexdigest() + ".json")
        if cached.exists():
            return json.loads(cached.read_text(encoding="utf-8"))
        for attempt in range(6):
            pause = self.last + self.delay - time.monotonic()
            if pause > 0:
                time.sleep(pause)
            self.last = time.monotonic()
            self.requests += 1
            headers = {"User-Agent": USER_AGENT, "Accept": "application/json"}
            try:
                with urlopen(Request(url, headers=headers), timeout=30) as response:
                    data = json.load(response)
            except HTTPError as err:
                if err.code == 404:
                    data = None
                elif err.code in (429, 500, 502, 503, 504):
                    time.sleep(2 * (attempt + 1))
                    continue
                else:
                    raise
            except (OSError, ValueError):
                time.sleep(2 * (attempt + 1))
                continue
            with open(cached, "w", encoding="utf-8") as file:
                json.dump(data, file)
            return data
        raise RuntimeError(f"MusicBrainz kept failing for {url}")

    def recording(self, recording_id):
        if self.full_inc:
            try:
                return self.get(f"recording/{recording_id}", {"inc": FULL_INC})
            except HTTPError as err:
                if err.code != 400:
                    raise
                self.full_inc = False
        return self.get(f"recording/{recording_id}", {"inc": BASIC_INC})


class CreditIds:
    def __init__(self, songs):
        self.people = {}
        self.albums = {}
        for song in songs:
            lead = lead_artist(song)
            for credit in song["credits"]:
                if credit["kind"] == "album":
                    self.albums.setdefault((key(credit["name"]), key(lead)), credit["id"])
                else:
                    self.people.setdefault(key(credit["name"]), credit["id"])

    def person(self, artist):
        return self.people.get(key(artist["name"])) or artist["id"]

    def album(self, group, lead):
        return self.albums.get((key(group["title"]), key(lead))) or group["id"]


def clean(text):
    return " ".join((text or "").translate(QUOTES).split())


def key(text):
    spaced = clean(text).replace("&", " and ")
    folded = unicodedata.normalize("NFKD", spaced).encode("ascii", "ignore").decode()
    return re.sub(r"[^a-z0-9]+", "", folded.lower())


def title_keys(text):
    return {key(text), key(PARENS.sub("", text))} - {""}


def lucene(text):
    return text.replace("\\", "\\\\").replace('"', '\\"')


def lead_artist(song):
    for credit in song["credits"]:
        if credit["role"] == "artist":
            return credit["name"]
    return song["artist_name"]


def credited_as(artist_credit):
    return "".join(part.get("name", "") + part.get("joinphrase", "") for part in artist_credit)


def artist_matches(seed_artist, artist_credit):
    want = key(seed_artist)
    names = [credited_as(artist_credit)]
    names += [part.get("name", "") for part in artist_credit]
    names += [part.get("artist", {}).get("name", "") for part in artist_credit]
    for name in filter(None, map(key, names)):
        if name == want:
            return True
        if min(len(name), len(want)) >= 4 and (want in name or name in want):
            return True
    return False


def extras(recording, seed_title):
    seed = key(seed_title)
    parts = [recording.get("disambiguation", "")]
    parts += [part for part in PARENS.findall(recording.get("title", "")) if key(part) not in seed]
    return " ".join(parts)


def pick_recording(found, title, artist):
    matches = [
        recording
        for recording in found
        if not recording.get("video")
        and title_keys(recording.get("title", "")) & title_keys(title)
        and artist_matches(artist, recording.get("artist-credit", []))
        and not HARD_SKIP.search(extras(recording, title))
    ]
    best = [r for r in matches if not SOFT_SKIP.search(extras(r, title))] or matches
    if not best:
        return None
    return min(best, key=lambda r: (r.get("first-release-date") or "9999", -int(r.get("score") or 0)))


def search(mb, title, artist):
    query = f'recording:"{lucene(title)}" AND artist:"{lucene(artist)}"'
    found = mb.get("recording", {"query": query, "limit": 50}) or {}
    chosen = pick_recording(found.get("recordings", []), title, artist)
    if chosen is None:
        found = mb.get("recording", {"query": f'recording:"{lucene(title)}"', "limit": 100}) or {}
        chosen = pick_recording(found.get("recordings", []), title, artist)
    return chosen


def pick_release(releases):
    def date(release):
        return release.get("date") or "9999"

    official = [r for r in releases if r.get("status") == "Official"] or releases
    if not official:
        return None, None
    albums = [
        r
        for r in official
        if (r.get("release-group") or {}).get("primary-type") == "Album"
        and not (r.get("release-group") or {}).get("secondary-types")
    ]
    return (min(albums, key=date) if albums else None), min(official, key=date)


def real_artist(artist):
    name = artist.get("name", "")
    return bool(name) and not name.startswith("[") and name != "Various Artists"


def unique(artists):
    seen = set()
    kept = []
    for artist in artists:
        if real_artist(artist) and artist["id"] not in seen:
            seen.add(artist["id"])
            kept.append(artist)
    return kept


def producers_from(relations):
    return [
        rel["artist"]
        for rel in relations
        if rel.get("type") == "producer"
        and rel.get("target-type") == "artist"
        and not SIDE_PRODUCERS & set(rel.get("attributes", []))
    ]


def writers_from(mb, relations):
    found = []
    for rel in relations:
        if rel.get("target-type") != "work" or "work" not in rel:
            continue
        work = rel["work"]
        work_relations = work.get("relations")
        if work_relations is None:
            work_relations = (mb.get(f"work/{work['id']}", {"inc": "artist-rels"}) or {}).get("relations", [])
        found += [
            wrel["artist"]
            for wrel in work_relations
            if wrel.get("type") in WRITER_TYPES and wrel.get("target-type") == "artist"
        ]
    return found


def fetch(mb, recording_id):
    recording = mb.recording(recording_id)
    if not recording or not recording.get("artist-credit"):
        return None
    album, first = pick_release(recording.get("releases", []))
    if first is None:
        return None
    year = (recording.get("first-release-date") or first.get("date") or "")[:4]
    if not year.isdigit():
        return None
    relations = recording.get("relations", [])
    producers = producers_from(relations)
    if not producers and album:
        producers = producers_from((mb.get(f"release/{album['id']}", {"inc": "artist-rels"}) or {}).get("relations", []))
    return {
        "recording": recording,
        "album": album,
        "release_id": (album or first)["id"],
        "year": int(year),
        "producers": unique(producers),
        "writers": unique(writers_from(mb, relations)),
    }


def assemble(raw, ids, uses):
    recording = raw["recording"]
    artist_credit = recording["artist-credit"]
    lead = artist_credit[0]["artist"]["name"]
    credits = []
    seen = set()

    def add(kind, name, role, ident):
        if (ident, role) not in seen:
            seen.add((ident, role))
            credits.append({"id": ident, "kind": kind, "name": clean(name), "role": role})

    for index, part in enumerate(artist_credit):
        before = artist_credit[index - 1].get("joinphrase", "") if index else ""
        role = "feature" if FEATURE.search(before) else "artist"
        add("person", part["artist"]["name"], role, ids.person(part["artist"]))
    if raw["album"]:
        group = raw["album"]["release-group"]
        add("album", group["title"], "album", ids.album(group, lead))
    for role, people, limit in (
        ("producer", raw["producers"], MAX_PRODUCERS),
        ("writer", raw["writers"], MAX_WRITERS),
    ):
        ranked = sorted(people, key=lambda artist: -uses[ids.person(artist)])
        for artist in ranked[:limit]:
            add("person", artist["name"], role, ids.person(artist))
    return {
        "id": recording["id"],
        "title": clean(recording["title"]),
        "artist_name": clean(credited_as(artist_credit)),
        "year": raw["year"],
        "release_id": raw["release_id"],
        "credits": credits,
    }


def fix_shared_album_ids(songs):
    person_ids = {c["id"] for song in songs for c in song["credits"] if c["kind"] != "album"}
    fixed = set()
    for song in songs:
        lead = lead_artist(song)
        for credit in song["credits"]:
            if credit["kind"] == "album" and credit["id"] in person_ids:
                credit["id"] = str(uuid.uuid5(ALBUM_NAMESPACE, f"{key(credit['name'])}|{key(lead)}"))
                fixed.add(credit["name"])
    return sorted(fixed)


def credit_uses(songs):
    return Counter(ident for song in songs for ident in {c["id"] for c in song["credits"]})


def prune(songs, new_ids):
    dropped = []
    while True:
        uses = credit_uses(songs)
        drop = {
            song["id"]
            for song in songs
            if song["id"] in new_ids
            and (
                len({c["id"] for c in song["credits"]}) < 2
                or all(uses[c["id"]] < 2 for c in song["credits"])
            )
        }
        if not drop:
            return songs, dropped
        dropped += [song for song in songs if song["id"] in drop]
        songs = [song for song in songs if song["id"] not in drop]


def read_seeds(path):
    sections = [[]]
    with open(path, encoding="utf-8-sig") as file:
        for line in file:
            line = line.rstrip("\r\n")
            if line.lstrip().startswith("#"):
                if sections[-1]:
                    sections.append([])
                continue
            if not line.strip():
                continue
            parts = [part.strip() for part in line.split("|")]
            if len(parts) == 2 and all(parts):
                sections[-1].append((parts[0], parts[1]))
            else:
                print(f"skipping bad seed line: {line!r}")
    # One seed from each section in turn, so stopping early still gives a mix.
    longest = max(len(section) for section in sections)
    return [section[i] for i in range(longest) for section in sections if i < len(section)]


def write_job_summary(before, kept, dropped, missing, songs, credits, left):
    # GitHub Actions shows this on the run page. Outside Actions the variable is not set.
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if not path:
        return
    lines = [
        "### Song catalog",
        "",
        f"- songs before: {before}",
        f"- songs added: {kept} (dropped {dropped} that share no credit with any other song)",
        f"- songs now: {songs}, credits now: {credits}",
        f"- seeds not found on MusicBrainz: {len(missing)}",
        f"- seeds not looked up yet: {left}",
    ]
    if missing:
        lines += ["", "<details><summary>Not found</summary>", ""]
        lines += [f"- {title} | {artist}" for title, artist in missing]
        lines += ["", "</details>"]
    with open(path, "a", encoding="utf-8") as file:
        file.write("\n".join(lines) + "\n")


def main():
    parser = argparse.ArgumentParser(description="Add MusicBrainz songs to the bundled catalog.")
    parser.add_argument("--seeds", type=Path, default=SEEDS)
    parser.add_argument("--data", type=Path, default=DATA)
    parser.add_argument("--cache", type=Path, default=CACHE)
    parser.add_argument("--limit", type=int, default=0, help="only look up this many new seeds")
    parser.add_argument("--delay", type=float, default=1.1, help="seconds between requests")
    parser.add_argument("--minutes", type=float, default=0, help="stop looking up seeds after this long and save")
    parser.add_argument("--dry-run", action="store_true", help="print the result instead of saving it")
    args = parser.parse_args()

    with open(args.data, encoding="utf-8") as file:
        songs = json.load(file)
    fixed = fix_shared_album_ids(songs)
    have = {(key(song["title"]), key(lead_artist(song))) for song in songs}
    have |= {(key(song["title"]), key(song["artist_name"])) for song in songs}
    known_ids = {song["id"] for song in songs}

    seeds = [seed for seed in read_seeds(args.seeds) if (key(seed[0]), key(seed[1])) not in have]
    if args.limit:
        seeds = seeds[: args.limit]
    print(f"{len(seeds)} seeds to look up, about 3 seconds each unless cached. Ctrl+C stops and saves.")

    mb = MusicBrainz(args.cache, args.delay)
    raws = []
    missing = []
    failures = 0
    started = time.monotonic()
    looked_up = 0
    try:
        for number, (title, artist) in enumerate(seeds, 1):
            if args.minutes and time.monotonic() - started > args.minutes * 60:
                print(f"\n{args.minutes:g} minutes are up, saving what was found. Run it again to carry on.")
                break
            looked_up = number
            label = f"[{number}/{len(seeds)}] {title} - {artist}"
            try:
                chosen = search(mb, title, artist)
                raw = fetch(mb, chosen["id"]) if chosen else None
                failures = 0
            except Exception as err:
                print(f"{label}: skipped, {type(err).__name__}: {err}")
                missing.append((title, artist))
                failures += 1
                if failures >= 5:
                    print("5 lookups in a row failed, stopping. Check the network and try again.")
                    break
                continue
            if raw is None:
                print(f"{label}: not found")
                missing.append((title, artist))
            elif raw["recording"]["id"] in known_ids:
                print(f"{label}: already in the catalog")
            else:
                known_ids.add(raw["recording"]["id"])
                raws.append(raw)
                print(f"{label}: ok")
    except KeyboardInterrupt:
        print("\nstopped early, keeping the songs found so far")

    ids = CreditIds(songs)
    uses = credit_uses(songs)
    for raw in raws:
        everyone = raw["recording"]["artist-credit"]
        people = {ids.person(part["artist"]) for part in everyone}
        people |= {ids.person(artist) for artist in raw["producers"] + raw["writers"]}
        uses.update(people)
    added = []
    for raw in raws:
        try:
            added.append(assemble(raw, ids, uses))
        except (KeyError, TypeError, IndexError) as err:
            print(f"could not build {raw['recording'].get('title')}: {type(err).__name__}: {err}")
    result, dropped = prune(songs + added, {song["id"] for song in added})

    kept = len(added) - len(dropped)
    shared = credit_uses(result)
    print()
    print(f"requests made: {mb.requests}")
    if fixed:
        print(f"gave these albums their own id (they shared one with the artist): {', '.join(fixed)}")
    print(f"added {kept} songs, dropped {len(dropped)} that share no credit with any other song")
    print(f"not found: {len(missing)}")
    for title, artist in missing:
        print(f"  {title}\t{artist}")
    print(f"catalog now has {len(result)} songs and {len(shared)} credits")
    left = len(seeds) - looked_up
    if left:
        print(f"{left} seeds were not looked up yet")
    write_job_summary(len(songs), kept, len(dropped), missing, len(result), len(shared), left)

    if args.dry_run:
        print(json.dumps(added[:3], indent=2, ensure_ascii=False))
        return
    with open(args.data, "w", encoding="utf-8", newline="\n") as file:
        file.write(json.dumps(result, indent=2, ensure_ascii=True))
    print(f"saved {args.data}")


if __name__ == "__main__":
    sys.exit(main())
