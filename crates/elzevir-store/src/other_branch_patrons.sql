-- SPDX-License-Identifier: GPL-3.0-or-later
-- The permission to see the patrons of other branches (evolution roadmap item R-02;
-- docs/specs/operations/staff-profiles.md, item 42b). It goes to every account and profile
-- that has any work with patrons, so that an account limited to some branches keeps seeing
-- everyone it saw. Running the step again gives nothing twice.
INSERT OR IGNORE INTO staff_permissions (staff_id, permission)
    SELECT staff_id, 'see_other_branch_patrons' FROM staff_permissions
    WHERE permission IN (
        'see_patrons', 'edit_patrons', 'merge_patrons', 'anonymize_patrons', 'patron_privacy',
        'issue_discharges', 'reverse_discharges', 'operate_desk', 'manage_restrictions',
        'circulation_back_office', 'desk_exception', 'choose_due_date', 'holds',
        'reorder_holds', 'receive_payments', 'write_off', 'manual_charges', 'discount',
        'refund', 'purchase_suggestions', 'gifts', 'routing_lists', 'labels_and_cards');
INSERT OR IGNORE INTO staff_profile_permissions (profile_id, permission)
    SELECT profile_id, 'see_other_branch_patrons' FROM staff_profile_permissions
    WHERE permission IN (
        'see_patrons', 'edit_patrons', 'merge_patrons', 'anonymize_patrons', 'patron_privacy',
        'issue_discharges', 'reverse_discharges', 'operate_desk', 'manage_restrictions',
        'circulation_back_office', 'desk_exception', 'choose_due_date', 'holds',
        'reorder_holds', 'receive_payments', 'write_off', 'manual_charges', 'discount',
        'refund', 'purchase_suggestions', 'gifts', 'routing_lists', 'labels_and_cards');
