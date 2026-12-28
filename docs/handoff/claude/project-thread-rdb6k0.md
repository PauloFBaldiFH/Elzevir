# Handoff: fix the crab drawing meant for the 404 page

- **Goal:** the searching crab (`caranguejo_bibliotecario_busca.rs`) has a proportional head and three legs on each side. Done when Paulo likes the drawing and it is on `main`.
- **Done:** the whole drawing is redrawn (blazer, turned face, bookcase and books in one perspective, one outline width), the two not-found pages show it, and an OPAC address nothing answers has its own page (`opac_no_address.html`, from `refusal::explain`).
- **Next:** wait for Paulo to say he likes the drawing. Then merge `origin/main`, run every check, delete this file and open the pull request, ready for review.
- **Decisions:** the head is the shell of `elzevir-welcome-crab.svg`, the color and teeth reference. The question mark is a path, so it does not depend on an installed font. Icon files stay untouched, because another branch is changing them.
- **Dead ends:** none.
- **How to check:** in `assets/assets/elzevir_assets_rust`, run `cargo run --locked -- --only caranguejo_bibliotecario_busca --out <temporary folder>` and look at the result.
