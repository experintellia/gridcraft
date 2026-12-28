@AGENTS.md

## This fork (experintellia/gridcraft)
This checkout is the fork `experintellia/gridcraft`, not upstream `storytold/gridcraft`. Its default branch is `webxdc` (GridCraft as a webxdc app with shared editing; `packaging/webxdc/package.sh`). **Open pull requests (against `webxdc`) and issues on the fork. Never open, comment on or push to anything in `storytold/gridcraft`.** Upstream issue numbers elsewhere in these docs (`#175`) refer to `storytold/gridcraft`. Where `AGENTS.md` says `main`, this fork means `webxdc`, and its claims, issues and RFCs in `storytold/*` are upstream's process, not this fork's.

**Never request push or write access to a repository the user doesn't own or isn't a member of** (`storytold/*` included: the sibling craft apps, `craftrules`, `craft-contrib`). Reading public repositories (clone, fetch, release pages and downloads) needs no extra access, so ask for nothing more; if a task seems to need more, stop and tell the user.

Pull upstream in by merging `storytold/gridcraft` `main` into `webxdc`. Every fork change has a regression test listed in [`packaging/webxdc/fork-tests.txt`](packaging/webxdc/fork-tests.txt) and described in [`docs/fork-patches.md`](docs/fork-patches.md): run them after every merge, and add a row and a test for every new fork fix.
