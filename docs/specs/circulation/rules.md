# Circulation rules

> Status: task 3.2, parts a (resolution, command, and persistence) and b (screen). Based on Koha 26.05.05 and [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 3 table, row 3.2; §3.4, "a resolution function that explains where each value came from").

## 1. Behavior

1. A rule is a value of one **kind** (the 57 kinds in `$RULE_KINDS`, already generated in `elzevir-data`) in a **scope** with three dimensions: branch, patron category, and circulation policy. Each dimension is a registry entry or "any." The policy takes the place of Koha's item type, which Elzevir does not have.
2. There is at most one rule per kind and scope. The value is text up to 32 characters, and **empty text is a value**. A more specific empty rule hides a number from a less specific rule.
3. **Resolution.** The effective rule for a branch, category, and policy is selected from rules with a scope that covers the request. A rule dimension covers the request when it is "any" or equals the requested value. If the request says "any," only rules with "any" in that dimension qualify. Among covering rules, a specific branch takes precedence, then a specific category, then a specific policy. Thus a branch rule for any patron and any policy takes precedence over an all-branches rule for the exact category and policy.
4. Resolution returns the rule itself with its scope, indicating where the value came from. It is a pure domain function (`effective_rule`) and the only one that resolves rules.
5. **Writes** use `circ.set_rules` with administration permission (Koha: `manage_circ_rules`). The command accepts one scope and several kinds with their values, and writes all or nothing:
   - a value replaces the previous one;
   - no value deletes the rule;
   - an empty value deletes the rule when the kind cannot be blank (`can_be_blank` false);
   - unknown or duplicate kinds are rejected;
   - a scope with a dimension the kind does not use is rejected (for example, `max_holds` by policy);
   - a monetary value outside digits with optional decimal part (`^\d+(\.\d+)?$`) is rejected, as is a value longer than 32 characters;
   - an unknown branch, category, or policy in the scope is rejected.
6. A branch, patron category, or policy in use by a rule cannot be deleted.
7. Rules are excluded from the import summary (they are outside catalog content).

### Screen (`/equipe/admin/regras`)

8. The screen requires administration permission, as does the command. Without it, return 403.
9. **Overview.** One row per scope with rules, ordered by branch, category, and policy ("any" first), with registry names, five main kinds (loan period, simultaneous checkouts, renewals, fines, holds), and the number of rules in the scope. Each row opens its scope.
10. **Scope.** Three lists select branch, patron category, and policy, each with "any." For the selected scope, each kind appears in a row in the groups checkout, renewal, fines and suspension, holds, check-in, recalls, bookings, and article requests, with:
    - the stored value for this scope, which can be edited;
    - the effective value, resolved by `effective_rule`, and its origin: "this scope," the scope of another rule with registry names, or "no rule."
11. A kind the scope does not permit (for example, `max_holds` with a policy selected) has no input. It shows only the effective value and the dimension the kind does not use.
12. **Save** sends just the kinds changed from stored values in one `circ.set_rules`. An empty field deletes the rule. To store empty text on purpose (hiding a less specific rule), check "blank" beside the field. The checkbox is hidden for kinds that cannot be blank.
13. A rejection shows the reason and redisplays the screen with the entered values, with no writes. The name of each kind and each rejection comes from Fluent.

### Explaining precedence (IA12a)

14. When two or more stored rules of the same kind cover the requested scope, the effective cell offers **Why this rule?**. Opening the disclosure explains the first dimension that separates the effective rule from the next matching rule in resolution order. Show the next rule's value and scope with registry names. A saved blank still takes precedence and appears as empty. A tie in values does not erase a difference in scope.
15. Use the same stored snapshot as the effective column, including on a rejected form. Typed changes have no effect until saved. With no alternative, omit the disclosure. Do not infer a loan decision or a due date. This explanation needs no reader record, additional lookup, provider or write.

## 2. Origin in Koha

- `Koha::CirculationRules::get_effective_rule`: search with `branchcode`, `categorycode`, and `itemtype` equal to the request or `NULL`, sort by the three columns descending and take the first row. MySQL puts `NULL` last in descending order.
- `Koha::CirculationRules::set_rule`: required scope by kind, empty value becoming removal, decimal value validation.
- `circulation_rules.rule_value` is `varchar(32)`.

## 3. Parity

`exigida` for resolution. Evidence:

- `scenarios/circulacao/regras-efetivas.koha.json`: oracle rules and the effective rules returned by Koha (`GET /api/v1/circulation_rules?effective=true`) for 24 combinations (branch or any, two categories or any, three item types or any). `crates/elzevir-scenarios/tests/rules.rs` resolves the same rules in Elzevir. All 24 × 57 = 1,368 responses match. Koha codes become generic IDs inside the test and do not reach the domain.
- The recorder is `tools/circ-rules-recorder/record.py`. The oracle has few actual rules, so it adds six temporary sets (branch versus category, category versus type, empty value hiding a number, general rule), records, removes them, and checks that the original rules were restored.
- Resolution and value unit tests. `crates/elzevir-store/tests/circulation_rules.rs`: save, replace, delete, preserve empty values, empty values that delete, rejections without writes, and policy in use.
- `crates/elzevir/tests/circulation_rules.rs` against the actual server: permissions, save only changes through the screen, checked blank, value origin, and rejection that preserves entered values.

For item 14, compare the explanation with normal resolution for every recorded scope and kind. Removing the winning scope in a test copy must yield the displayed alternative. The disclosure is a local view with no execution path into checkout, fines, holds or due dates. The normal circulation parity suites apply unchanged, independently of provider availability.

## 4. Edge cases

1. An empty branch rule (empty `finedays` at MAIN) takes precedence over `finedays = 2` for any branch with the exact category and type. The result is empty.
2. A request with branch "any" ignores all branch-specific rules.
3. A new policy with no rules of its own receives rules applicable to any policy.

## 5. Deviations

None in resolution. Koha stores item type in the scope, and Elzevir stores circulation policy, the same dimension under another name (ADR 0003).
