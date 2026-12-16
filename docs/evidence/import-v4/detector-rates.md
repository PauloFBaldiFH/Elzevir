# Identifier detector false positives (step 4i)

Measured by `crates/elzevir-app/tests/import_detector_rates.rs` with
detector definition `identifiers-2` and evidence version 4. The generator
is seeded, so every run prints the same counts:

```sh
cargo test --locked -p elzevir-app --test import_detector_rates -- --nocapture
```

Each line is 1,000 synthetic columns of one kind, with the heading shown
in the test (`telefone`, `matricula`, `tombo`, `codigo`, or a misleading
`isbn` or `issn`). "Proposed" counts columns whose values add an identifier
candidate beyond the heading; "Likely" counts columns assessed `likely`.
No value is real: phone, enrolment and accession numbers are random digits
in the shapes libraries use, and the barcodes are retail EAN-13 codes with a
valid check digit behind the 789 prefix.

| Column | Rows | Proposed per 1000 | Likely per 1000 |
|---|---|---|---|
| mobile phone, 11 digits | 1 | 0 | 0 |
| mobile phone, 11 digits | 2 | 0 | 0 |
| mobile phone, 11 digits | 3 | 0 | 0 |
| mobile phone, 11 digits | 5 | 0 | 0 |
| mobile phone, 11 digits | 20 | 0 | 0 |
| landline phone, 10 digits | 1 | 80 | 0 |
| landline phone, 10 digits | 2 | 162 | 0 |
| landline phone, 10 digits | 3 | 238 | 0 |
| landline phone, 10 digits | 5 | 386 | 0 |
| landline phone, 10 digits | 20 | 865 | 0 |
| phone, 8 digits with hyphen | 1 | 85 | 0 |
| phone, 8 digits with hyphen | 2 | 183 | 0 |
| phone, 8 digits with hyphen | 3 | 270 | 0 |
| phone, 8 digits with hyphen | 5 | 391 | 0 |
| phone, 8 digits with hyphen | 20 | 861 | 0 |
| enrolment, year and 4 digits | 1 | 0 | 0 |
| enrolment, year and 4 digits | 2 | 0 | 0 |
| enrolment, year and 4 digits | 3 | 0 | 0 |
| enrolment, year and 4 digits | 5 | 0 | 0 |
| enrolment, year and 4 digits | 20 | 0 | 0 |
| enrolment, year and 6 digits | 1 | 102 | 0 |
| enrolment, year and 6 digits | 2 | 161 | 0 |
| enrolment, year and 6 digits | 3 | 250 | 0 |
| enrolment, year and 6 digits | 5 | 407 | 0 |
| enrolment, year and 6 digits | 20 | 863 | 0 |
| accession, 8 digits in sequence | 1 | 0 | 0 |
| accession, 8 digits in sequence | 2 | 0 | 0 |
| accession, 8 digits in sequence | 3 | 0 | 0 |
| accession, 8 digits in sequence | 5 | 0 | 0 |
| accession, 8 digits in sequence | 20 | 0 | 0 |
| accession, 10 digits in sequence | 1 | 101 | 0 |
| accession, 10 digits in sequence | 2 | 196 | 0 |
| accession, 10 digits in sequence | 3 | 263 | 0 |
| accession, 10 digits in sequence | 5 | 426 | 0 |
| accession, 10 digits in sequence | 20 | 957 | 0 |
| retail barcode, EAN-13 789 | 1 | 0 | 0 |
| retail barcode, EAN-13 789 | 2 | 0 | 0 |
| retail barcode, EAN-13 789 | 3 | 0 | 0 |
| retail barcode, EAN-13 789 | 5 | 0 | 0 |
| retail barcode, EAN-13 789 | 20 | 0 | 0 |
| mislabelled: isbn over 10 random digits | 1 | 0 | 0 |
| mislabelled: isbn over 10 random digits | 2 | 0 | 0 |
| mislabelled: isbn over 10 random digits | 3 | 0 | 1 |
| mislabelled: isbn over 10 random digits | 5 | 0 | 0 |
| mislabelled: isbn over 10 random digits | 20 | 0 | 0 |
| mislabelled: issn over 8 random digits | 1 | 0 | 0 |
| mislabelled: issn over 8 random digits | 2 | 0 | 0 |
| mislabelled: issn over 8 random digits | 3 | 0 | 0 |
| mislabelled: issn over 8 random digits | 5 | 0 | 0 |
| mislabelled: issn over 8 random digits | 20 | 0 | 0 |
| mislabelled: issn over 8 digits with hyphen | 1 | 0 | 0 |
| mislabelled: issn over 8 digits with hyphen | 2 | 0 | 7 |
| mislabelled: issn over 8 digits with hyphen | 3 | 0 | 0 |
| mislabelled: issn over 8 digits with hyphen | 5 | 0 | 0 |
| mislabelled: issn over 8 digits with hyphen | 20 | 0 | 0 |
