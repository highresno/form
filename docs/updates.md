# How the app and its collection stay new

Decided by Magnus 2026-12-29: built on his PC and not on GitHub, a public project like Create, the collection not inside
the app but fetched by it, and new things in it come by themselves.

## The app
- `setup.ps1` puts the program in `%LOCALAPPDATA%\Programs\Form`, with the project beside it in `build\src`.
- The app asks `git ls-remote` every 15 seconds for the branch `experimental`. The round button lights. *Update and
  restart* builds only what changed (`pc/build.ps1`), while he goes on working.
- A copy of the old program does the change while the app is closed: copies his work, puts the new one in, starts it, and
  goes back to the old one with that work if the new one does not come up in 45 seconds.
- What is open is put aside as `restart.form` first, saved or not, and is open again afterwards.
- Settings lie in `%APPDATA%\Form\<channel>`. A channel that runs for the first time takes them over from the other.
- Stable is the branch `main`. It gets the finished program from the release `build-stable`. `pc/publish.ps1` makes
  that on his PC, once in a while. There are no GitHub Actions.

## The collection
- The branch `collection` holds `catalog.json` and one packed file for each material, decal and so on. Nothing else uses
  that branch, and it shares no history with the code.
- The app keeps it in `%LOCALAPPDATA%\Form\library`, the same for all channels. It fetches what it does not have when it
  starts and every half hour, four packs at a time, those marked `start` first, and each is of use as soon as it has come.
- A pack is known by its sum. Something changed is a new file. What has left the list is taken away; files of his own in
  that folder are never touched.
- Something new: put it in the master collection, run its `publish.py`, commit the packs to the branch, the list last. No
  new version of the app is needed.
- `FORM_LIBRARY` uses another folder and fetches nothing. `FORM_COLLECTION` fetches from another address.
