CREATE TABLE people (card text, family text, private_data blob, key_id text);
INSERT INTO people VALUES ('9001','PrivateSurname',X'FF','001');
INSERT INTO copies (cid,edition,label,owner,location,kind) VALUES
    ('01','0007','copy1','B','B','BK'),
    ('02','0007','copy2','B','B','BK');
INSERT INTO headings (payload) VALUES ('<record xmlns="http://www.loc.gov/MARC21/slim">
    <leader>00000nz  a2200000n  4500</leader>
    <controlfield tag="001">A1</controlfield><controlfield tag="003">example</controlfield>
    <datafield tag="100" ind1="1" ind2=" "><subfield code="a">Nome de teste</subfield><subfield code="d">1900-1950</subfield></datafield>
    <datafield tag="400" ind1="1" ind2=" "><subfield code="a">Variante de teste</subfield></datafield>
    <datafield tag="500" ind1="1" ind2=" "><subfield code="a">Nome de teste</subfield><subfield code="0">(example)A2</subfield></datafield>
    <datafield tag="670" ind1=" " ind2=" "><subfield code="a">Fonte sintética</subfield></datafield>
  </record>');
INSERT INTO editions (eid,payload) VALUES ('0007','<record xmlns="http://www.loc.gov/MARC21/slim">
  <leader>00000nam a2200000 a 4500</leader>
  <controlfield tag="001">0007</controlfield>
  <controlfield tag="003">branch-A</controlfield>
  <datafield tag="100" ind1="1" ind2=" "><subfield code="a">Source form</subfield><subfield code="0">(example)A1</subfield></datafield>
  <datafield tag="245" ind1="1" ind2="0"><subfield code="a">Synthetic record</subfield></datafield>
  <datafield tag="650" ind1=" " ind2="0"><subfield code="a">Unresolved topic</subfield><subfield code="0">(example)T9</subfield></datafield>
</record>');
INSERT INTO headings (payload) VALUES ('<record xmlns="http://www.loc.gov/MARC21/slim">
    <leader>00000nz  a2200000n  4500</leader>
    <controlfield tag="001">A2</controlfield><controlfield tag="003">example</controlfield>
    <datafield tag="100" ind1="1" ind2=" "><subfield code="a">Nome de teste</subfield><subfield code="d">1960-</subfield><subfield code="1">https://example.invalid/agent/A2</subfield></datafield>
    <datafield tag="500" ind1="1" ind2=" "><subfield code="a">Nome de teste</subfield><subfield code="0">(example)A1</subfield></datafield>
  </record>');
INSERT INTO operators (code,card,name,secret) VALUES ('001','9002','PrivateOperator','discard-me');
