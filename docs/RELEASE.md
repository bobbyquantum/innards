# A release, step by step

Everybody gets a version in four places: the page, the apps for Mac and Windows, and
the source on GitHub. In this order, so that nothing is announced that isn't there yet.

## 1. Get it ready

1. In `CHANGES.md`, at the top: `## 1.2.3`, a line with the date, and one point for
   each thing a musician would notice, `- **A few words.** A sentence or two.` The
   program shows this file, on the start page once and under “What's new” always.
2. The same number in `Cargo.toml`, under `[workspace.package]`. A test fails if the
   two differ.
3. `cargo test --release` and `cargo clippy --release`. Look at the start page as
   after an update, wide and on a phone:

       ./target/release/innards shot home new.png --news
       ./target/release/innards shot home phone.png --news --touch --size 412x915

4. If songs or packs have something in them that the version before didn't write, keep
   some for the tests, as [FORMAT.md](FORMAT.md) says.
5. Commit. Both builds name the commit in the settings, with a plus after it if files
   had been changed since, so build what is committed.

## 2. The Mac app

    cargo mac

makes `out/mac/innards.app` and `out/mac/innards-1.2.3.dmg`, and says at the end what
they are good for. It needs Apple's command line tools and nothing else. It stops if
the home folder is named anywhere in the app, or if the program needs a later macOS
than the app claims.

**For which Macs?** For those with the same processor as this one. With
`rustup target add x86_64-apple-darwin aarch64-apple-darwin` it is for all.

**Signed by whom?** By nobody, unless told otherwise. Then everybody has to allow it
once in the system settings (see the README), and again for each new version, and macOS
asks again for the microphone. With a paid account at Apple that goes away:

    export INNARDS_SIGN="Developer ID Application: Your Name (TEAMID)"
    export INNARDS_NOTARY=innards
    cargo mac

* `INNARDS_SIGN` is the name of the certificate, as `security find-identity -v -p
  codesigning` shows it.
* `INNARDS_NOTARY` is what the login at Apple was called when it was put in the
  keychain, once: `xcrun notarytool store-credentials innards`, which asks for the rest.
  Apple then looks at the image, which takes some minutes, and its answer is stapled
  to it.

**Try it** as a stranger would: download the image with a browser, because only then
does macOS look at it closely; drag the app to Applications; double-click a song;
drop one on the icon in the Dock; record a few seconds.

## 3. Windows

    git push origin HEAD:windows

has GitHub build and test it on Windows. When all is well, take the files home:

    gh run download RUN -n innards-windows -D out/windows
    gh run download RUN -n innards-plugin -D out/plugin

That is `innards.exe`, with the plugin in it, and the zip file with only the plugin.
`cargo mac plugin` makes the same zip file for Macs. The commit has to be the one that
the Mac app is built from: *What's new* in the settings names it.

## 4. The page

    cargo web
    cargo web serve only 8140

Look at <http://localhost:8140>, and once more after the server has been stopped: it
has to start without it. Then, as in [WEB.md](WEB.md#online):

    cd crates/web/online && cf deploy ../../../dist

Whoever has the page open reads within the hour that a new version is ready. Whoever
opens it gets it at once.

**If something is wrong with it**, publish the version before it again: whatever
browsers have put aside, they ask the server first. If the service worker itself is to
blame, set `OFF = true` in `crates/web/page/offline.js` and publish that; every
browser that comes back throws away what it kept. Songs stay where they are.

## 5. GitHub

    git tag v1.2.3
    git push origin main v1.2.3
    gh release create v1.2.3 out/mac/innards-1.2.3.dmg out/windows/innards.exe \
      out/plugin/innards-plugin-1.2.3-mac.zip out/plugin/innards-plugin-1.2.3-windows.zip \
      out/windows/licences.txt --title "innards 1.2.3" --notes-file notes.md

*Check for updates* in the Mac app asks where `releases/latest` on GitHub leads to, and
compares the number in the tag. So the tag is always `v1.2.3`, and a version that not
everybody should get is marked as a pre-release.

`notes.md` is the new part of `CHANGES.md`. If `cargo mac` said that the app is only
for Apple silicon, the notes have to say so, too: “For Macs with Apple silicon (M1 or
later)”, or people with an Intel Mac download something that doesn't start. If the image isn't signed by Apple's rules,
add how to open it (from the README; the image has it as a text file, too), or people will think it is broken. Change the
name of the image in the README.
