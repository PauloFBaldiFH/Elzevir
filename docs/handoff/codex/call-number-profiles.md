# Call number profiles
Goal: configurable suggestions in the item grid without changing saved numbers.
Done: reviewed v0 and the roadmap, base 360878d2b.
Next: specify, test and implement profiles, connect the grid, check legacy behavior.
Use the existing library table and BIBFRAME data. No bundled tables.
Dead ends: none. Check with cargo test -p elzevir-app --lib call_number and cargo xtask ci.
Spec and interaction contract updated. Named profiles will use the catalog settings writer.
Profile preparation passes the app test (four matching tests). Added a store restart and an HTTP test. Next: persist profiles and connect previews.
Writer, migration and UI connected. Restart/conflict test and HTTP grid preview tests passed. Added admin example and keyboard controls. Next: verify latest assets, clippy and schema.
Integrated main f3f9b42fe, moved the migration to 218. Browser preview, keyboard and blank-cell flows passed with corrected staff script. Rechecking after merge.
