# Brief: Story pictures public site (brunodslilly.github.io/story-pictures/)

## Goal
A small public site for the Story pictures app, served by GitHub Pages from the story-pictures repo at https://brunodslilly.github.io/story-pictures/, showing what the app does with two real example books, and linked from Bruno's main site.

## Facts (from your read-only audit, Dec 17)
- main at 6ff6e5e, 46 commits; only fix-pictures has unmerged commits and it is not published.
- All 46 commits use the work email. No keys found.
- Repo AGENTS.md: "API keys, book text, sheets and pictures never go in git, except the made-up ones in examples/. books/ is ignored."
- Example booklets: Oz chapter 1, 27 pictures (the screen booklet in a copy of the library); A Chair for the Dragon, 26 pictures (chair-for-the-dragon-2.html). Pictures drawn by Google Gemini.

## Done when
1. Work in a fresh clone of main only in a separate clone (never other branches or tags). Rewrite every author, committer and Co-authored-by email to the GitHub noreply address used in the brunodslilly.github.io repo (its git config user.email), with git filter-repo and a mailmap (brew install git-filter-repo if missing), and set that email in the clone's git config.
2. In the clone, update the AGENTS.md rule: examples/ may also hold the two published example books (text plus shrunken pictures). books/ stays ignored.
3. Example data in examples/oz-chapter-1/ and examples/chair-for-the-dragon/: text split per picture in reading order, each picture a JPEG at most 1200 px wide and about 150 KB, all metadata stripped (no EXIF, prompts or paths). Under 10 MB total. Extract from the base64 images and text in those two booklet files with a one-off script under xtask/ or scripts/, never in the core. A Chair for the Dragon is Bruno's original story; Oz chapter 1 is the public-domain 1900 text.
4. The app builds the site, following the repo's ports and adapters layout: a driving use case and a command like story site --out dist/ (match the existing CLI style), rendering with Maud or the existing HTML adapter: a home page (content from the main site's Story pictures project page: what it does, the never-copy-a-copy sheets rule, cost per book, what broke, link to the code), one page per example book (pictures with their words in order), links back to https://brunodslilly.github.io, and the credit "Pictures drawn by Google Gemini from approved reference sheets." Every internal link and image path relative so it works under /story-pictures/. No JavaScript. Phone-friendly, light and dark.
5. cargo test --workspace passes, with tests that the site builds from examples/, every page and image exists, and every href and src in dist/ is relative and resolves to a file.
5b. STOP before any push: leak check over full history and every file of the clone (git log --all -p plus working tree) for the work email, personal details, local paths and API keys (AIza, sk-, xai-, ghp_). Report results and the commands to preview the site locally, so Bruno can look at every picture (including that no Oz picture borrows the 1939 film look, like ruby slippers). Push only after Bruno's yes.
6. .github/workflows/pages.yml builds and deploys dist/ to Pages.
7. After Bruno's yes: create public repo BrunodsLilly/story-pictures from the clone, push main, then gh api -X POST repos/BrunodsLilly/story-pictures/pages -f build_type=workflow. Confirm https://brunodslilly.github.io/story-pictures/ and all its pages load.
8. Then in the brunodslilly.github.io repo: link content/projects/story-pictures.md to the new site and the code; cargo test --workspace and cargo run -p cli -- check pass; commit and push main.

## Rules
- No personal details beyond career.
- No work email in commits. No keys or local paths.
- No Hobbit or other copyrighted material.
- Rust Cargo workspace, DDD, ports and adapters; the site generator is an adapter, not core logic.

## Report back
Commit hashes, test results, leak-check results, preview command, anything guessed. Append one line to the owner's log when you stop at 5b.
