# CN-02b
Goal: read-only XLSX comparison in Catalog settings.
Done: confirmed CN-02a on main 5b8baf52c, checked overlaps.
Next: test, share archive guards, integrate sheet choice, check both locales.
Decision: one-based sheet position avoids names in request URLs.
Dead ends: none.
Check: cargo test -p elzevir-app --test import_containers
