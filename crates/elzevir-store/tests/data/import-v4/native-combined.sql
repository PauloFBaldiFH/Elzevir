-- SPDX-License-Identifier: GPL-3.0-or-later
-- Fictional executable companion to mixed.sql with the same keys and relationships.
COPY operators (id,card,name) FROM stdin;
01	000009	PrivateOperator
02	000010	PrivateOperator
\.
COPY registrations (id,card,name) FROM stdin;
01	000007	PrivateSurname
02	000008	PrivateReader
\.
COPY copies (cid,edition,label,owner,location,kind) FROM stdin;
01	01	000010	B	B	BK
02	01	000011	B	B	BK
03	02	000012	B	B	BK
\.
COPY editions (payload,eid) FROM stdin;
<record xmlns="http://www.loc.gov/MARC21/slim"><leader>00000nam a2200000 a 4500</leader><controlfield tag="001">01</controlfield><controlfield tag="003">branch-A</controlfield><datafield tag="100" ind1="1" ind2=" "><subfield code="a">Nome de teste</subfield><subfield code="0">(example)A1</subfield><subfield code="4">aut</subfield></datafield><datafield tag="245" ind1="1" ind2="0"><subfield code="a">Volume sintético</subfield></datafield></record>	01
<record xmlns="http://www.loc.gov/MARC21/slim"><leader>00000nam a2200000 a 4500</leader><controlfield tag="001">02</controlfield><controlfield tag="003">branch-A</controlfield><datafield tag="700" ind1="1" ind2=" "><subfield code="a">Nome de teste</subfield><subfield code="0">(example)A9</subfield><subfield code="4">ill</subfield></datafield><datafield tag="245" ind1="1" ind2="0"><subfield code="a">Outra edição</subfield></datafield></record>	02
\.
COPY headings (payload,sequence) FROM stdin;
<record xmlns="http://www.loc.gov/MARC21/slim">\n    <leader>00000nz  a2200000n  4500</leader>\n    <controlfield tag="001">A1</controlfield><controlfield tag="003">example</controlfield>\n    <datafield tag="100" ind1="1" ind2=" "><subfield code="a">Nome de teste</subfield><subfield code="d">1900-1950</subfield></datafield>\n    <datafield tag="400" ind1="1" ind2=" "><subfield code="a">Variante de teste</subfield></datafield>\n    <datafield tag="500" ind1="1" ind2=" "><subfield code="a">Nome de teste</subfield><subfield code="0">(example)A2</subfield></datafield>\n    <datafield tag="670" ind1=" " ind2=" "><subfield code="a">Fonte sintética</subfield></datafield>\n  </record>	1
<record xmlns="http://www.loc.gov/MARC21/slim">\n    <leader>00000nz  a2200000n  4500</leader>\n    <controlfield tag="001">A2</controlfield><controlfield tag="003">example</controlfield>\n    <datafield tag="100" ind1="1" ind2=" "><subfield code="a">Nome de teste</subfield><subfield code="d">1960-</subfield><subfield code="1">https://example.invalid/agent/A2</subfield></datafield>\n    <datafield tag="500" ind1="1" ind2=" "><subfield code="a">Nome de teste</subfield><subfield code="0">(example)A1</subfield></datafield>\n  </record>	2
\.
COPY loans_archive (event, reader, copy, state, checkout, due, checkin, renewals, renewed, on_site, private_note) FROM stdin;
M1	01	02	lent	2002-02-03T12:00Z[UTC]	2002-03-03T12:00Z[UTC]	\N	0	\N	false	private-desk-note
M2	02	01	back	2001-01-02T12:00Z[UTC]	2001-02-01T12:00Z[UTC]	2001-01-04T12:00Z[UTC]	0	\N	false	private-desk-note
M3	99	03	lent	2002-03-02T12:00Z[UTC]	2002-04-01T12:00Z[UTC]	\N	0	\N	false	private-desk-note
\.
