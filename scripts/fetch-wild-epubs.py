import argparse
import csv
import gzip
import hashlib
import io
import json
import re
import sys
import tarfile
import time
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path

USER_AGENT = "epub-corpus-fetch/1.0"
MAX_BOOKS = 400
MAX_TOTAL = 3 << 30
MAX_FILE = 100 << 20
REQUEST_INTERVAL = 1.0
CAPS = {
    "standardebooks": 12,
    "epub3-samples": 45,
    "epub-tests": 50,
    "epubcheck": 60,
    "gutenberg": 100,
    "archive": 140,
}
GUTENBERG_MIRROR = "https://gutenberg.pglaf.org/cache/epub"
ARCHIVE_QUERY = (
    'mediatype:texts AND format:EPUB AND -format:"Single Page Processed JP2 ZIP" '
    "AND -collection:gutenberg AND licenseurl:*creativecommons* AND -licenseurl:*mark*"
)

last_request = 0.0


class TooBig(Exception):
    pass


def request(url, limit=MAX_FILE):
    global last_request
    wait = last_request + REQUEST_INTERVAL - time.monotonic()
    if wait > 0:
        time.sleep(wait)
    last_request = time.monotonic()
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    with urllib.request.urlopen(req, timeout=120) as response:
        if int(response.headers.get("Content-Length") or 0) > limit:
            raise TooBig(url)
        body = bytearray()
        while chunk := response.read(1 << 20):
            body += chunk
            if len(body) > limit:
                raise TooBig(url)
        return bytes(body)


def pick(items, count):
    step = max(1, len(items) // count) if count else 1
    return items[::step][:count]


def safe_name(text):
    name = re.sub(r"[^A-Za-z0-9._-]+", "_", text).strip("._")[:120]
    return name if name.lower().endswith(".epub") else name + ".epub"


class Corpus:
    def __init__(self, out):
        self.out = out
        self.manifest = out / "manifest.tsv"
        self.rows = {}
        if self.manifest.exists():
            with self.manifest.open(newline="", encoding="utf-8") as f:
                for row in csv.DictReader(f, delimiter="\t"):
                    if (out / row["file"]).exists():
                        self.rows[row["file"]] = row

    def count(self, source=None):
        return sum(1 for row in self.rows.values() if source in (None, row["source"]))

    def total(self):
        return sum(int(row["bytes"]) for row in self.rows.values())

    def full(self, source):
        return (
            self.count() >= MAX_BOOKS
            or self.total() >= MAX_TOTAL
            or self.count(source) >= CAPS[source]
        )

    def has(self, source, name):
        return f"{source}/{safe_name(name)}" in self.rows

    def add(self, source, name, url, body):
        if len(body) > MAX_FILE:
            raise TooBig(url)
        file = f"{source}/{safe_name(name)}"
        path = self.out / file
        path.parent.mkdir(parents=True, exist_ok=True)
        part = path.with_suffix(".part")
        part.write_bytes(body)
        part.replace(path)
        self.rows[file] = {
            "source": source,
            "url": url,
            "sha256": hashlib.sha256(body).hexdigest(),
            "bytes": str(len(body)),
            "file": file,
        }
        self.save()
        print(f"  {file} {len(body)} bytes", flush=True)

    def download(self, source, name, url):
        if self.has(source, name) or self.full(source):
            return
        try:
            self.add(source, name, url, request(url))
        except (OSError, TooBig) as error:
            print(f"  skip {url}: {error}", flush=True)

    def save(self):
        fields = ["source", "url", "sha256", "bytes", "file"]
        part = self.manifest.with_suffix(".part")
        with part.open("w", newline="", encoding="utf-8") as f:
            writer = csv.DictWriter(f, fields, delimiter="\t", lineterminator="\n")
            writer.writeheader()
            writer.writerows(sorted(self.rows.values(), key=lambda row: row["file"]))
        part.replace(self.manifest)


def fetch_json(url):
    return json.loads(request(url, 64 << 20))


def standardebooks(corpus):
    feed = request("https://standardebooks.org/feeds/atom/new-releases").decode("utf-8")
    links = re.findall(r'href="(https://standardebooks\.org/[^"]+\.epub)\?source=feed"', feed)
    for url in pick(links, CAPS["standardebooks"]):
        corpus.download("standardebooks", url.rsplit("/", 1)[1], url + "?source=download")


def epub3_samples(corpus):
    release = fetch_json("https://api.github.com/repos/IDPF/epub3-samples/releases/latest")
    for asset in release["assets"]:
        if asset["name"].endswith(".epub"):
            corpus.download("epub3-samples", asset["name"], asset["browser_download_url"])


def zipped_tests(corpus, source, repo, branch):
    tree = f"https://github.com/{repo}/tree/{branch}/"
    tarball = request(f"https://codeload.github.com/{repo}/tar.gz/refs/heads/{branch}", 512 << 20)
    members = {}
    with tarfile.open(fileobj=io.BytesIO(tarball), mode="r:gz") as tar:
        for member in tar:
            if member.isfile():
                members[member.name.split("/", 1)[1]] = tar.extractfile(member).read()
    books = [(name, None) for name in members if name.endswith(".epub")]
    books += [
        (name[: -len("/mimetype")], members[name])
        for name in members
        if name.endswith("/mimetype") and name[: -len("mimetype")] + "META-INF/container.xml" in members
    ]
    for name, mimetype in pick(sorted(books), CAPS[source]):
        if corpus.has(source, name) or corpus.full(source):
            continue
        body = members[name] if mimetype is None else zipped(members, name, mimetype)
        try:
            corpus.add(source, name, tree + name, body)
        except TooBig as error:
            print(f"  skip {tree + name}: {error}", flush=True)


def zipped(members, name, mimetype):
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as book:
        book.writestr("mimetype", mimetype, zipfile.ZIP_STORED)
        for member in sorted(members):
            if member.startswith(name + "/") and member != name + "/mimetype":
                book.writestr(member[len(name) + 1 :], members[member], zipfile.ZIP_DEFLATED)
    return buffer.getvalue()


def epub_tests(corpus):
    zipped_tests(corpus, "epub-tests", "w3c/epub-tests", "main")


def epubcheck(corpus):
    zipped_tests(corpus, "epubcheck", "w3c/epubcheck", "main")


def gutenberg(corpus):
    catalog = gzip.decompress(request(f"{GUTENBERG_MIRROR}/feeds/pg_catalog.csv.gz", 64 << 20))
    rows = csv.DictReader(io.StringIO(catalog.decode("utf-8")))
    numbers = sorted(int(row["Text#"]) for row in rows if row["Type"] == "Text")
    for at, number in enumerate(pick(numbers, CAPS["gutenberg"])):
        file = f"pg{number}-images.epub" if at % 3 == 2 else f"pg{number}.epub"
        corpus.download("gutenberg", file, f"{GUTENBERG_MIRROR}/{number}/{file}")


def archive(corpus):
    query = urllib.parse.urlencode(
        {"q": ARCHIVE_QUERY, "fl[]": "identifier", "rows": 2000, "page": 1, "output": "json"}
    )
    docs = fetch_json(f"https://archive.org/advancedsearch.php?{query}")["response"]["docs"]
    for doc in pick(sorted(doc["identifier"] for doc in docs), CAPS["archive"] * 2):
        if corpus.full("archive"):
            return
        if any(row["source"] == "archive" and row["file"].startswith(f"archive/{safe_name(doc)[:-5]}__") for row in corpus.rows.values()):
            continue
        try:
            files = fetch_json(f"https://archive.org/metadata/{urllib.parse.quote(doc)}/files")["result"]
        except (OSError, TooBig, ValueError, KeyError) as error:
            print(f"  skip {doc}: {error}", flush=True)
            continue
        epubs = [
            f
            for f in files
            if f["name"].lower().endswith(".epub")
            and f.get("source") == "original"
            and int(f.get("size") or 0) <= MAX_FILE
        ]
        if epubs:
            name = epubs[0]["name"]
            url = f"https://archive.org/download/{urllib.parse.quote(doc)}/{urllib.parse.quote(name)}"
            corpus.download("archive", f"{doc}__{Path(name).name}", url)


SOURCES = {
    "standardebooks": standardebooks,
    "epub3-samples": epub3_samples,
    "epub-tests": epub_tests,
    "epubcheck": epubcheck,
    "gutenberg": gutenberg,
    "archive": archive,
}


def main():
    parser = argparse.ArgumentParser(
        description=(
            "Download a varied corpus of real EPUBs for crates/core/examples/wild_scan.rs. "
            "Sources, in order: standardebooks, epub3-samples, epub-tests, epubcheck, "
            "gutenberg, archive. Files land in <out>/<source>/ and every file is listed in "
            "<out>/manifest.tsv (source, url, sha256, bytes, file). Rerunning skips files "
            "already on disk. One request per second at most, a generic User-Agent, 400 "
            "books and 3 GB in all, and no file over 100 MB. epub-tests and epubcheck keep "
            "their test books as unpacked folders, so those are zipped from the repository "
            "tarball. Gutenberg comes from the gutenberg.pglaf.org mirror and its catalog, "
            "not from www pages. Archive items must carry a Creative Commons licence or "
            "CC0; Public Domain Mark items are left out because uploaders often misapply it."
        )
    )
    parser.add_argument("--out", default=str(Path(__file__).resolve().parent.parent / "fixtures" / "wild"))
    parser.add_argument("--only", default=",".join(SOURCES))
    args = parser.parse_args()
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    corpus = Corpus(out)
    for source in args.only.split(","):
        print(f"{source}: {corpus.count(source)} on disk", flush=True)
        if corpus.full(source):
            continue
        try:
            SOURCES[source](corpus)
        except (OSError, TooBig, ValueError, KeyError) as error:
            print(f"  {source} stopped: {error}", flush=True)
    corpus.save()
    for source in SOURCES:
        size = sum(int(row["bytes"]) for row in corpus.rows.values() if row["source"] == source)
        print(f"{source}\t{corpus.count(source)} books\t{size} bytes")
    print(f"total\t{corpus.count()} books\t{corpus.total()} bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
