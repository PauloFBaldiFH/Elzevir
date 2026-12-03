# SPDX-License-Identifier: GPL-3.0-or-later
"""Koha's page of holds to pull read by the recorder (docs/specs/circulation/holds-to-pull.md)."""
import importlib.util
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("pull", ROOT / "tools/holds-recorder/pull.py")
pull = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(pull)


def row(biblionumber, numbers, borrowernumber, reserve_id):
    cells = [f"<td><p><strong>{numbers[0]}</strong></p></td>", f"<td>{numbers[1]}</td>", f"<td>{numbers[2]}</td>",
             f'<td><a href="/cgi-bin/koha/members/moremember.pl?borrowernumber={borrowernumber}">X, Y</a></td>',
             f'<td><p><a href="/cgi-bin/koha/catalogue/detail.pl?biblionumber={biblionumber}">T</a></p></td>']
    cells += ["<td><ul><li>Central</li></ul></td>"] + ["<td></td>"] * 7
    cells += ['<td data-order="2026-12-03"> 03/12/2026 in Central </td>', "<td></td>", "<td> Central\n </td>",
              f'<td><form><input type="hidden" name="op" value="cud-cancel_reserve" />'
              f'<input type="hidden" name="reserve_id" value="{reserve_id}" /></form></td>']
    return "<tr>" + "".join(cells) + "</tr>"


class PageTests(unittest.TestCase):
    def test_each_row_keeps_numbers_and_keys_in_record_order(self):
        page = ('<table id="holdst"><thead><tr><th>Pull</th></tr></thead><tbody>'
                + row(22, (2, 2, 3), 5034, 23) + row(16, (1, 2, 1), 5301, 22) + "</tbody></table>")
        rows = pull.rows(page)
        self.assertEqual([r["biblionumber"] for r in rows], [16, 22])
        self.assertEqual(rows[1], {"biblionumber": 22, "pull": 2, "available": 2, "patrons": 3,
                                   "borrowernumber": 5034, "reserve_id": 23, "placed_on": "2026-12-03",
                                   "pickup": "Central"})

    def test_an_empty_page_has_no_rows_and_a_changed_table_is_refused(self):
        self.assertEqual(pull.rows("<strong>No items found.</strong>"), [])
        with self.assertRaises(ValueError):
            pull.rows('<table id="holdst"><tbody><tr><td>1</td></tr></tbody></table>')


if __name__ == "__main__":
    unittest.main()
