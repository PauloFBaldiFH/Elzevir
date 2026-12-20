# Handoff: claude/project-thread-zu8l7x (lane 7, OPAC: W1-12 then W1-13)

## Goal

W1-12 (evolution roadmap, doc 03): the public record shows the electronic location and
treats online access as availability; the "Available now" filter finds a title that exists
only online. Done when the Pass 2 probe `p2_opac_electronic_locator`, inverted, passes
(`crates/elzevir/tests/opac_online_access.rs`) and every check passes. W1-13 follows in its
own PR after W1-12 merges (branch restarted from main).

## Done

- Spec: `docs/specs/opac/search-and-record.md` items 4 and 22 to 25, Koha origin;
  `docs/specs/catalog/advanced-search.md` item 32.
- `elzevir_app::description::{ElectronicLocation, LocationKind, electronic_locations,
  has_online_access, is_link_address}`; `InstanceView::electronic_locations`;
  `CatalogReader::online_access` (one query per results page); search document
  `available` includes online access; index field renamed `available_now`.
- Web: record body rows "Online access" and "Related resources", results "Available
  online" + "Open online", copies pill "Available online".

## Next

1. Run every check of CLAUDE.md, delete this file, open the PR (ready, not draft).

## Decisions

- A related resource (`856` second indicator `2`) is never online access.
- The index field rename forces the rebuild of old indexes through the existing
  schema-mismatch rule (no migration in this lane).

## Dead ends

- Two of the three probe records are related resources, so the filter proof uses the
  first one (`pergamumweb`).

## How to check

`cargo nextest run -p elzevir --test opac_online_access`, `cargo nextest run -p
elzevir-web --test opac`, then the full list in CLAUDE.md.
