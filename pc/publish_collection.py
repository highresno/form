"""Puts the collection on its branch: publish_collection.py <folder with catalog.json and the packs>
Only what is not there already is sent, some at a time, and the list last: it must never point at something that is missing."""
import json, pathlib, shutil, subprocess, sys, tempfile

SOURCE = "https://github.com/highresno/form"
MOST = 60_000_000


def git(at, *words):
    subprocess.run(["git", "-C", str(at), *words], check=True)


def main():
    folder = pathlib.Path(sys.argv[1])
    packs = json.loads((folder / "catalog.json").read_text("utf-8"))["packs"]
    with tempfile.TemporaryDirectory() as temp:
        to = pathlib.Path(temp) / "collection"
        # Only the names: what is there already is not fetched.
        filter_ = ["--depth", "1", "--filter=blob:none", "--no-checkout", "--single-branch"]
        subprocess.run(["git", "clone", "--quiet", *filter_, "-b", "collection", SOURCE, str(to)], check=True)
        names = subprocess.run(["git", "-C", str(to), "ls-tree", "--name-only", "HEAD"], capture_output=True, text=True, check=True)
        there = set(names.stdout.split())
        git(to, "reset", "--quiet")
        batch, size = [], 0

        def send(files, words):
            for name in files:
                shutil.copy(folder / name, to / name)
            git(to, "add", "--sparse", "--", *files)
            git(to, "commit", "--quiet", "-m", words)
            git(to, "push", "--quiet", "origin", "collection")
            print(words, len(files), flush=True)

        for pack in packs:
            if pack["file"] in there:
                continue
            if batch and size + pack["bytes"] > MOST:
                send(batch, "New packs for the collection")
                batch, size = [], 0
            batch.append(pack["file"])
            size += pack["bytes"]
        if batch:
            send(batch, "New packs for the collection")
        shutil.copy(folder / "catalog.json", to / "catalog.json")
        if subprocess.run(["git", "-C", str(to), "hash-object", "catalog.json"], capture_output=True, text=True).stdout != \
                subprocess.run(["git", "-C", str(to), "rev-parse", "HEAD:catalog.json"], capture_output=True, text=True).stdout:
            send(["catalog.json"], "The list of the collection")
        else:
            print("Nothing new")


main()
