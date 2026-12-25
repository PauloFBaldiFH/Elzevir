# A record in MARCXML and in BIBFRAME

`book.xml` is a fictional book. `book.rdf` is what the Library of Congress converter
[marc2bibframe2](https://github.com/lcnetdev/marc2bibframe2) (release 3.2.0, CC0) makes of it,
with the base address `http://example.org/` and the time of the conversion set to a fixed one.
The tests of `rdf::foreign` read both and compare what the model holds.
