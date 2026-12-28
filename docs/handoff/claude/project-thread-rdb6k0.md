# Handoff: fix the crab drawing meant for the 404 page

- **Goal:** the searching crab (`caranguejo_bibliotecario_busca.rs`) has a proportional head and three legs on each side. Done when Paulo likes the drawing and it is on `main`.
- **Done:** the drawing is now the picture Paulo sent on 2026-12-28, traced into an SVG of curves with a transparent background. The two not-found pages show it, and an OPAC address nothing answers has its own page (`opac_no_address.html`, from `refusal::explain`).
- **Next:** wait for Paulo to say he likes the drawing. Then merge `origin/main`, run every check, delete this file and open the pull request, ready for review.
- **Decisions:** one copy of the SVG, in `crates/elzevir-web/assets/`, which the generator includes. The question mark has a white edge so it shows on the dark theme. Icon files stay untouched, because another branch is changing them.
- **Dead ends:** two hand-drawn versions, which Paulo turned down.
- **How to check:** in `assets/assets/elzevir_assets_rust`, run `cargo run --locked -- --only caranguejo_bibliotecario_busca --out <temporary folder>` and look at the result.
