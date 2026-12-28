# Handoff: fix the crab drawing meant for the 404 page

- **Goal:** the searching crab (`caranguejo_bibliotecario_busca.rs`) has a proportional head and three legs on each side. Done when Paulo likes the drawing and it is on `main`.
- **Done:** the drawing is corrected in the generator, in the commit that adds this file.
- **Next:** wait for Paulo's answer on the drawing. Then delete this file and open the pull request, ready for review. The not-found pages do not show the drawing today; adding it to them needs his answer too.
- **Decisions:** the head is the shell of `elzevir-welcome-crab.svg`, the color and teeth reference. The question mark is a path, so it does not depend on an installed font. Icon files stay untouched, because another branch is changing them.
- **Dead ends:** none.
- **How to check:** in `assets/assets/elzevir_assets_rust`, run `cargo run --locked -- --only caranguejo_bibliotecario_busca --out <temporary folder>` and look at the result.
