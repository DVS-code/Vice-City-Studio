# Releasing a version

Release only when the user asks. The repo is `DVS-code/Vice-City-Studio` (public); `main` is the release branch.
Releases so far: 0.2.0, 0.3.0, 0.4.0, 0.4.1 (hotfix), 0.5.0, 0.5.1 (hotfix), 0.6.0, 0.6.1, 0.6.2 (a draft again, its tag
kept), 0.6.3 (2026-12-21, with 0.6.2's changes).

## 1. Version and changelog

- `app/GTA6TechStudio/GTA6TechStudio.csproj`: `<Version>x.y.z</Version>`. The app's update check compares it with
  the latest GitHub release's tag (`Services/Updates.cs`).
- `CHANGELOG.md`: a `## x.y.z - YYYY-MM-DD` section at the top, in plain words for players. Use bold group
  names (**New editors**, **Mods**, ...), lines like "Fixed: ...", and links to `docs/`.
- Update `README.md` and `docs/` for anything users see. The app shows `docs/` in its Docs page.
- New Rust crates: run `python tools/rust_licenses.py` to refresh `packaging/licenses/rust-crates.txt`, and
  update `THIRD_PARTY_NOTICES.md` and `packaging/licenses/` for new third-party code.

## 2. Build and check

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File "<repo>\packaging\build.ps1"
```

- Check that `dist/Vice City Studio Setup.exe` exists and that the tools in `packaging/out/<newest>/app/tools`
  are this build's. For example, grep the exes for a string that only the new code has.
- Run the unit tests (TESTING.md). Run in-game tests for what changed, if the user wants them.
- `sha256sum "dist/Vice City Studio Setup.exe"`.

## 3. Commit and push

```bash
git status --short                      # look at every file; nothing from dist/, packaging/out, references/
git diff | grep -i -E "<user name>|<email>|C:/Users/|C:\\\\Users"   # nothing private may go public
git add -A
git commit -F msg.txt                   # "Vice City Studio x.y.z: <what's new>", then a list of changes
git push origin main
```

- Commit as the repo's identity (`git config user.name` = `DVS-code`, its no-reply email). Check before
  committing.
- **No `Co-Authored-By` lines and no "Generated with" lines**: the user doesn't want them anywhere.
- Never push the local branch `backup-before-email-fix`.
- Git warns "LF will be replaced by CRLF": that's harmless. Keep LF in files you write. If a tool rewrote a file
  with CRLF, convert it back before committing.

## 4. GitHub release

```bash
cp "dist/Vice City Studio Setup.exe" <scratch>/Vice.City.Studio.Setup.exe   # the asset name players know
gh release create vX.Y.Z <scratch>/Vice.City.Studio.Setup.exe --target main --title "Vice City Studio X.Y.Z" --notes-file notes.md
gh release view vX.Y.Z --json assets      # check the asset and its size
```

The app's updater takes the first asset whose name ends in `Setup.exe`. The notes are for players and testers,
and follow the same shape every time (see the v0.4.1 and v0.5.0 releases):

1. One line on what the release is, and who must have it.
2. `**Download Vice.City.Studio.Setup.exe below and run it**, or press **Check for updates** on the Home page. Your mods and settings stay.`
3. What's new and fixed, in plain words, with what the user must do (for example "save the car again").
4. `### Good to know`: what is new and not yet seen working in game (say so plainly), the unsigned
   installer (**More info**, then **Run anyway**), "For story mode only. Don't take mods online.", and a
   link to report issues.
5. Always: `The Save Editor is based on Save Garage by NotHGM (https://github.com/NotHGM/save-garage). It is a modified version, not the official one.`
6. The installer's SHA-256 in a code block.

To fix notes after publishing: `gh release edit vX.Y.Z --notes-file notes.md`.

Don't claim in the notes that something works in the game unless a run showed it.
