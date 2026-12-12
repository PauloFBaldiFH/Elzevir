INSERT INTO operators (name) VALUES ('PrivateOperator');
INSERT INTO loans_archive (event, reader, copy, state, checkout, due, checkin, renewals, renewed, on_site, private_note) VALUES
    ('l-1', '001', '0007', 'lent', '2002-02-03T12:00Z[UTC]', '2002-03-03T12:00Z[UTC]', NULL, '1', '2002-02-17T12:00Z[UTC]', 'false', 'private-desk-note');
INSERT INTO loans_archive (state, checkout, due, checkin, renewals, renewed, on_site, private_note, event, reader, copy) VALUES
    ('back', '2001-01-02T12:00Z[UTC]', '2001-02-01T12:00Z[UTC]', '2001-01-30T12:00Z[UTC]', '2', '2001-01-20T12:00Z[UTC]', 'true', X'FF', 'l-2', '002', '0008'),
    ('back', '2001-03-02T12:00Z[UTC]', '2001-04-01T12:00Z[UTC]', '2001-03-30T12:00Z[UTC]', '0', NULL, 'false', 'private-desk-note', 'l-3', '001', '0008');
