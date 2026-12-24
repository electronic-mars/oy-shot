# How to release a version

Releases are built on GitHub, not on a developer's machine: pushing a version tag is the whole act of publishing.

1. Pick the number by [Semantic Versioning](https://semver.org/): a fix raises the last number, a feature the middle one, a break the first.
2. Set it in `Cargo.toml` and build once, so that `Cargo.lock` follows. The exe, the installer and the build read it from there; the build refuses a tag that says otherwise.
3. In `CHANGELOG.md`, move what is under «Unreleased» into a new section `## [X.Y.Z] - date`. That section becomes the text of the release page.
4. Run the checks, all three without anything on the screen. The last two share one hidden desktop, so run them one after the other:
   - `OYShot.exe --selftest out/self`: drawing, tools, files, reading text;
   - `python tools/apart.py target/release/OYShot.exe`: the whole program with its windows, on a desktop of its own;
   - `python tools/update_trial.py`: an installed copy updates itself, with a release page on this computer.
5. Commit `Release X.Y.Z`, tag and push: `git tag -a vX.Y.Z -m "OY Shot X.Y.Z"`, then `git push origin main --follow-tags`.

The tag starts `.github/workflows/release.yml` on a clean Windows machine. It builds the program and the installer, runs the self-test, signs the installer and publishes the release with two files: `OYShot-X.Y.Z-setup.exe` and `latest.json`. Every push to a branch runs the same build without publishing, so a broken build shows up before a tag does.

Installed copies ask for `latest.json` once a day, tell of a newer version once, and install it with Update in the settings or in the tray's menu.

## The release key

The program installs only an installer signed by the release key (`src/update.rs`, checked by Windows' own CNG). The public half is `PUBLIC_KEY` in that file; the private half lives only in the repository secret `UPDATE_SIGNING_KEY` (Settings › Secrets and variables › Actions). A tag build without the secret stops before publishing, and the build asks the program itself whether it accepts the signature before it publishes.

`tools/make_update_key.py` makes a new pair. Losing the private half is not fatal: a new pair goes out with the next release, and everyone updates once by hand. Leaking it is: whoever holds it can make an installed copy run anything.
