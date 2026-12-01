# Releasing TuezClean

How to build a DMG and share it through GitHub Releases or Google Drive. Run every command from the project folder.

TuezClean is not signed by Apple (no Apple Developer account), so people who download it must allow it once in System Settings. The install steps are in the release notes and the README.

---

## 1. Prepare the version

1. Pick the version, for example `0.2.0`.
2. Set it in both files:
   - `package.json` → `"version"`
   - `src-tauri/tauri.conf.json` → `"version"`
3. Copy `docs/release-notes/v0.1.0.md` to `docs/release-notes/v<version>.md` and update the "What's new" list.
4. Run the gates. All must pass:
   ```sh
   pnpm gates
   ```
5. Commit:
   ```sh
   git add -A
   git commit -m "Release <version>"
   ```

## 2. Build the DMG

`VERSION` is read from `package.json`, so it always matches the app. (Don't put a `#` comment on the same line as a command: zsh doesn't treat it as a comment by default.)

```sh
VERSION=$(node -p "require('./package.json').version")
echo "Version: $VERSION"

pnpm app:build

hdiutil create -volname TuezClean \
  -srcfolder src-tauri/target/release/bundle/macos/TuezClean.app \
  -ov -format UDZO ~/Desktop/TuezClean-$VERSION-arm64.dmg

shasum -a 256 ~/Desktop/TuezClean-$VERSION-arm64.dmg
```

Check it: open the DMG, drag TuezClean to Applications, open it, then eject the DMG.

The build is **Apple silicon only** (`arm64`). Intel Macs are not supported.

## 3a. Share on GitHub Releases

### One time

The repo already exists: https://github.com/Explore13/TuezClean (it holds only the `LICENSE` commit made on GitHub).

```sh
brew install gh
gh auth login                                   # GitHub.com → HTTPS → browser login

git remote add origin https://github.com/Explore13/TuezClean.git
git fetch origin
git merge origin/main --allow-unrelated-histories -m "Merge GitHub repo"   # joins the LICENSE commit; same file, no conflict
git push -u origin main
```

Before the first push, check that `PLAN.md` and `CLAUDE.md` hold nothing you want to keep private.

### Each release

```sh
VERSION=$(node -p "require('./package.json').version")

git push
gh release create v$VERSION ~/Desktop/TuezClean-$VERSION-arm64.dmg \
  --title "TuezClean $VERSION" \
  --notes-file docs/release-notes/v$VERSION.md
```

The release page is `https://github.com/<your-username>/TuezClean/releases`. The install steps from the notes file show on that page.

To fix the notes later:
```sh
gh release edit v$VERSION --notes-file docs/release-notes/v$VERSION.md
```

## 3b. Share on Google Drive

1. Go to drive.google.com → **New → File upload** → pick the DMG.
2. Right-click the file → **Share → Share**.
3. Under **General access**, choose **Anyone with the link** (Viewer).
4. **Copy link**, and send it together with the install steps from `docs/release-notes/v<version>.md`.

Google may say it can't scan the file for viruses. People click **Download anyway**.

## 4. Install steps (for the people you share with)

1. Needs an Apple silicon Mac (M1 or newer) with macOS 26 or later.
2. Open the DMG and drag **TuezClean** into **Applications**.
3. Open TuezClean. macOS will block it because the app isn't signed by Apple.
4. Go to **System Settings → Privacy & Security**, scroll down, and click **Open Anyway**. Confirm.
   If that doesn't work, run this in Terminal: `xattr -dr com.apple.quarantine /Applications/TuezClean.app`
5. In TuezClean, click **Open System Settings** and turn on **Full Disk Access** for TuezClean.
6. TuezClean lives in the menu bar (top right). Closing the window keeps it running.

## Later: no warnings for downloaders

With the Apple Developer Program ($99/year) the app can be signed with a Developer ID certificate and notarized by Apple. Then it opens with a double-click and steps 3–4 go away.
