COPY headings (payload, sequence) FROM stdin;
<record xmlns="http://www.loc.gov/MARC21/slim">\n    <leader>00000nz  a2200000n  4500</leader>\n    <controlfield tag="001">A1</controlfield><controlfield tag="003">example</controlfield>\n    <datafield tag="100" ind1="1" ind2=" "><subfield code="a">Nome de teste</subfield><subfield code="d">1900-1950</subfield></datafield>\n    <datafield tag="400" ind1="1" ind2=" "><subfield code="a">Variante de teste</subfield></datafield>\n    <datafield tag="500" ind1="1" ind2=" "><subfield code="a">Nome de teste</subfield><subfield code="0">(example)A2</subfield></datafield>\n    <datafield tag="670" ind1=" " ind2=" "><subfield code="a">Fonte sintética</subfield></datafield>\n  </record>	1
\.
COPY registrations (id, card, name) FROM stdin;
001	9001	PrivateSurname
\.
COPY copies (location,cid,label,owner,edition,kind,extra) FROM stdin;
B	02	copy2	B	0007	BK	private
\.
COPY copies (location,cid,label,owner,edition,kind,extra) FROM stdin;
B	01	copy1	B	0007	BK	private
\.
COPY editions (payload,eid) FROM stdin;
<record xmlns="http://www.loc.gov/MARC21/slim">\n  <leader>00000nam a2200000 a 4500</leader>\n  <controlfield tag="001">0007</controlfield>\n  <controlfield tag="003">branch-A</controlfield>\n  <datafield tag="100" ind1="1" ind2=" "><subfield code="a">Source form</subfield><subfield code="0">(example)A1</subfield></datafield>\n  <datafield tag="245" ind1="1" ind2="0"><subfield code="a">Synthetic record</subfield></datafield>\n  <datafield tag="650" ind1=" " ind2="0"><subfield code="a">Unresolved topic</subfield><subfield code="0">(example)T9</subfield></datafield>\n</record>	0007
\.
COPY headings (payload, sequence) FROM stdin;
<record xmlns="http://www.loc.gov/MARC21/slim">\n    <leader>00000nz  a2200000n  4500</leader>\n    <controlfield tag="001">A2</controlfield><controlfield tag="003">example</controlfield>\n    <datafield tag="100" ind1="1" ind2=" "><subfield code="a">Nome de teste</subfield><subfield code="d">1960-</subfield><subfield code="1">https://example.invalid/agent/A2</subfield></datafield>\n    <datafield tag="500" ind1="1" ind2=" "><subfield code="a">Nome de teste</subfield><subfield code="0">(example)A1</subfield></datafield>\n  </record>	2
\.
COPY unrelated (opaque) FROM stdin;
omitted-private-value
\.
COPY loans_archive (event, reader, copy, state, checkout, due, checkin, renewals, renewed, on_site, private_note) FROM stdin;
l-1	001	01	lent	2002-02-03T12:00Z[UTC]	2002-03-03T12:00Z[UTC]	\N	1	2002-02-17T12:00Z[UTC]	false	private-desk-note
\.
