<!--
This description is for review; it does not go into the history. The pull request's title
becomes the commit's subject line, and each of your commits should follow the commit standard
in CONTRIBUTING.md, with your Signed-off-by line (git commit -s).
-->

**What changed**
<!-- In plain words, as someone running a service would see it. -->

**Why**
<!-- The issue this closes ("Closes #12"), or the reason. -->

**Checked**
<!-- The commands you ran, and what you tried by hand (which Mac, which screens). -->

**Not checked**
<!-- Anything you couldn't try, so nobody assumes it works. -->

**Screenshots**
<!-- For anything that looks different. SoftPresenter only, please. -->

- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and
      `SOFTPRESENTER_QUIET=1 cargo test --workspace` pass; or, for a change to `remote-page/`
      alone, `python3 remote-page/bundle.py --check` and `python3 remote-page/checks.py --all`
- [ ] docs/features.md (and docs/roadmap.md, if a planned feature is now built) updated if what
      works changed
- [ ] Nothing from another presentation product: no names, wording, screenshots or looks
- [ ] No song lyrics or Bible text that isn't public domain
- [ ] Every commit is signed off (`git commit -s`)
- [ ] If AI helped, I've said how, and I've read and run what it wrote
