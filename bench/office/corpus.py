"""Downloads the office corpus listed in manifest.tsv, or pins new documents into it.

  python3 -I corpus.py fetch <new or empty dir> [id ...]
  python3 -I corpus.py pin <candidate urls file> [--per-format 25]

The documents are untrusted input. They are downloaded and hashed, never opened or run here:
the only parsing is a zip directory listing (and the few bytes of an OpenDocument `mimetype` entry), or
the first bytes of an RTF file, to check that a file is the format its name claims.
`pin` keeps nothing on disk and appends the documents it accepts to manifest.tsv.
"""

import argparse
import concurrent.futures
import hashlib
import io
import sys
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path

MANIFEST = Path(__file__).with_name("manifest.tsv")
FORMATS = ("docx", "xlsx", "pptx", "odt", "ods", "odp", "rtf")
ROOTS = {"docx": "word/document.xml", "xlsx": "xl/workbook.xml", "pptx": "ppt/presentation.xml"}
MIMETYPES = {
    "odt": b"application/vnd.oasis.opendocument.text",
    "ods": b"application/vnd.oasis.opendocument.spreadsheet",
    "odp": b"application/vnd.oasis.opendocument.presentation",
}
MAX_BYTES = 25 * 1024 * 1024
HEADERS = {"User-Agent": "office-corpus-fetch/1.0"}


def download(url):
    if urllib.parse.urlsplit(url).scheme != "https":
        raise ValueError("only https is fetched")
    with urllib.request.urlopen(urllib.request.Request(url, headers=HEADERS), timeout=90) as response:
        body = response.read(MAX_BYTES + 1)
    if len(body) > MAX_BYTES:
        raise ValueError(f"larger than {MAX_BYTES} bytes")
    return body


def is_format(body, fmt):
    if fmt == "rtf":
        return body.startswith(b"{\\rtf")
    try:
        package = zipfile.ZipFile(io.BytesIO(body))
        if fmt in MIMETYPES:
            entry = package.getinfo("mimetype")
            return entry.file_size == len(MIMETYPES[fmt]) and package.read(entry) == MIMETYPES[fmt]
        return ROOTS[fmt] in package.namelist()
    except (zipfile.BadZipFile, KeyError):
        return False


def read_manifest():
    rows = [line.split("\t") for line in MANIFEST.read_text().splitlines() if line and not line.startswith("#")]
    return [dict(zip(("id", "format", "sha256", "bytes", "url"), row)) for row in rows]


def empty_dir(path):
    path = Path(path)
    path.mkdir(parents=True, exist_ok=True)
    if any(path.iterdir()):
        sys.exit(f"{path} is not empty: downloads go in a new directory")
    return path


def fetch(args):
    rows = [row for row in read_manifest() if not args.ids or row["id"] in args.ids]
    out = empty_dir(args.dir)

    def one(row):
        try:
            body = download(row["url"])
        except Exception as error:
            return row["id"], f"{error}"
        if hashlib.sha256(body).hexdigest() != row["sha256"]:
            return row["id"], "sha256 differs from the manifest"
        (out / f"{row['id']}.{row['format']}").write_bytes(body)
        return row["id"], None

    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        failures = [(name, reason) for name, reason in pool.map(one, rows) if reason]
    for name, reason in failures:
        print(f"{name}: {reason}", file=sys.stderr)
    print(f"{len(rows) - len(failures)} of {len(rows)} documents in {out}")
    sys.exit(bool(failures))


def pin(args):
    urls = [line.strip() for line in Path(args.candidates).read_text().splitlines() if line.strip()]
    known = {row["url"] for row in read_manifest()} if MANIFEST.exists() else set()
    urls = [url for url in dict.fromkeys(urls) if url not in known]

    def one(url):
        fmt = urllib.parse.urlsplit(url).path.rsplit(".", 1)[-1].lower()
        try:
            body = download(url)
        except Exception as error:
            return url, fmt, None, f"{error}"
        if fmt not in FORMATS or not is_format(body, fmt):
            return url, fmt, None, f"not a {fmt} package"
        return url, fmt, body, None

    kept = {fmt: [] for fmt in FORMATS}
    seen = {row["sha256"] for row in read_manifest()} if MANIFEST.exists() else set()
    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        for url, fmt, body, reason in pool.map(one, urls):
            if reason:
                print(f"skip {url}: {reason}", file=sys.stderr)
                continue
            digest = hashlib.sha256(body).hexdigest()
            if digest in seen or len(kept[fmt]) >= args.per_format:
                continue
            seen.add(digest)
            kept[fmt].append((digest, len(body), url))

    existing = read_manifest() if MANIFEST.exists() else []
    lines = []
    for fmt in FORMATS:
        number = sum(row["format"] == fmt for row in existing)
        for digest, size, url in kept[fmt]:
            number += 1
            lines.append(f"{fmt}-{number:03d}\t{fmt}\t{digest}\t{size}\t{url}")
    header = [] if existing else ["# id\tformat\tsha256\tbytes\turl"]
    with MANIFEST.open("a") as file:
        file.write("\n".join(header + lines) + "\n")
    print({fmt: len(kept[fmt]) for fmt in FORMATS}, "added to", MANIFEST)


def main():
    parser = argparse.ArgumentParser()
    commands = parser.add_subparsers(required=True)
    fetch_parser = commands.add_parser("fetch")
    fetch_parser.add_argument("dir")
    fetch_parser.add_argument("ids", nargs="*")
    fetch_parser.set_defaults(run=fetch)
    pin_parser = commands.add_parser("pin")
    pin_parser.add_argument("candidates")
    pin_parser.add_argument("--per-format", type=int, default=25)
    pin_parser.set_defaults(run=pin)
    args = parser.parse_args()
    args.run(args)


main()
